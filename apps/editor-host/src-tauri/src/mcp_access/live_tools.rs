//! Application-service adapter for the existing typed, read-only Agent tools.

use super::scene_tools;
use crate::editor::{
	agent_context::{AgentContextRequest, AgentObjectSummary, InspectorAddress},
	EditorWorkspace,
};
use authoring_agent::{
	knowledge::EngineHelp, mcp_wire, SearchArgs, ToolError, ToolId, ToolScope, ToolService,
};
use runtime::{assets::project_assets::load_catalog, scene_catalog::SceneId, EntityKey};
use serde_json::{json, Value};
use std::{
	path::Path,
	sync::{Arc, Mutex},
};

const MAX_SELECTION_KEYS: usize = 16;

pub(super) type WorkspaceSlot = Arc<Mutex<Option<EditorWorkspace>>>;

struct CapturedSelection {
	scene: SceneId,
	primary: Option<AgentObjectSummary>,
	keys: Vec<EntityKey>,
	count: usize,
}

pub(super) struct LiveTools<'a> {
	shared: &'a WorkspaceSlot,
	generation: u64,
	authorizes: &'a dyn Fn() -> bool,
	help: Option<&'a EngineHelp>,
}

impl<'a> LiveTools<'a> {
	pub(super) fn new(
		shared: &'a WorkspaceSlot,
		generation: u64,
		authorizes: &'a dyn Fn() -> bool,
		help: Option<&'a EngineHelp>,
	) -> Self {
		Self {
			shared,
			generation,
			authorizes,
			help,
		}
	}

	pub(super) fn scope(&self) -> Option<ToolScope> {
		self.with_workspace(|workspace| Ok(self.scope_of(workspace)))
			.ok()
	}

	fn scope_of(&self, workspace: &EditorWorkspace) -> ToolScope {
		ToolScope::new(
			format!("workspace-{}", self.generation),
			self.generation,
			workspace.backend.session().revision(),
		)
	}

	fn with_workspace<T>(
		&self,
		read: impl FnOnce(&EditorWorkspace) -> Result<T, ToolError>,
	) -> Result<T, ToolError> {
		if !(self.authorizes)() {
			return Err(ToolError::StaleScope);
		}
		let slot = self.shared.lock().map_err(|_| ToolError::StaleScope)?;
		let workspace = slot
			.as_ref()
			.filter(|workspace| workspace.generation == self.generation)
			.ok_or(ToolError::StaleScope)?;
		read(workspace)
	}

	pub(super) fn read_scoped<T>(
		&self,
		scope: &ToolScope,
		read: impl FnOnce(&EditorWorkspace) -> Result<T, ToolError>,
	) -> Result<T, ToolError> {
		self.with_workspace(|workspace| {
			if self.scope_of(workspace) != *scope {
				return Err(ToolError::StaleScope);
			}
			let session = workspace.backend.session();
			if session.is_playing() || session.has_transaction() {
				return Err(ToolError::Service(
					"Stop Play and finish the current edit before inspecting the workspace".into(),
				));
			}
			read(workspace)
		})
	}

	fn selection(&self, scope: &ToolScope) -> Result<CapturedSelection, ToolError> {
		let (scene, captured, keys, count) = self.read_scoped(scope, |workspace| {
			let session = workspace.backend.session();
			let scene = session.active_scene_id().clone();
			let selected = session.selection();
			let captured = selected
				.first()
				.map(|key| {
					let failure =
						|| ToolError::Service("The selected object is unavailable".into());
					let linked = workspace
						.linked_prop_address(key.as_str(), workspace.generation, scope.revision())
						.map_err(|_| failure())?;
					let address = match linked {
						Some(linked) => InspectorAddress::Linked {
							scene: linked.scene_id,
							root: linked.root_key,
							address: linked.address,
						},
						None => InspectorAddress::Scene {
							scene: scene.clone(),
							object: key.clone(),
						},
					};
					workspace
						.capture_agent_context(AgentContextRequest {
							workspace_generation: workspace.generation,
							revision: scope.revision(),
							content_revision: session.scene_revision(),
							address,
							component_id: None,
						})
						.map_err(|_| failure())
				})
				.transpose()?;
			let keys = selected.iter().take(MAX_SELECTION_KEYS).cloned().collect();
			Ok((scene, captured, keys, selected.len()))
		})?;
		let primary = captured
			.map(|selection| selection.resolve())
			.transpose()
			.map_err(|_| ToolError::Service("The selected object is unavailable".into()))?;
		Ok(CapturedSelection {
			scene,
			primary,
			keys,
			count,
		})
	}
}

impl ToolService for LiveTools<'_> {
	fn supports(&self, scope: &ToolScope, tool: ToolId) -> bool {
		mcp_wire::external_read_tool(tool.name()) && self.scope().as_ref() == Some(scope)
	}

	fn inspect(&self, scope: &ToolScope) -> Result<Value, ToolError> {
		let selection = self.selection(scope)?;
		Ok(json!({
			"workspace_generation": scope.workspace_generation(),
			"revision": scope.revision(),
			"scene": selection.scene,
			"selection": selection.primary
		}))
	}

	fn query_assets(&self, scope: &ToolScope, args: &SearchArgs) -> Result<Value, ToolError> {
		let root = self.read_scoped(scope, |workspace| Ok(workspace.asset_root.clone()))?;
		verify_asset_root(&root)?;
		let catalog = load_catalog(&root)
			.map_err(|_| ToolError::Service("The project asset catalog is unavailable".into()))?;
		verify_asset_root(&root)?;
		let query = args.query().trim().to_lowercase();
		let assets: Vec<_> = catalog
			.assets
			.iter()
			.filter(|asset| {
				asset.id.as_str() == query || asset.path.to_lowercase().contains(&query)
			})
			.take(args.limit())
			.map(|asset| json!({"id":asset.id,"path":asset.path,"kind":asset.kind}))
			.collect();
		Ok(
			json!({"workspace_generation":scope.workspace_generation(),"revision":scope.revision(),"assets":assets}),
		)
	}

	fn search_knowledge(&self, scope: &ToolScope, args: &SearchArgs) -> Result<Value, ToolError> {
		let design = self.read_scoped(scope, |workspace| {
			workspace
				.builder_design(json!({"action":"search","query":args.query()}), true)
				.map_err(ToolError::Service)
		})?;
		let help = self.help.ok_or_else(|| {
			ToolError::Service(
				"Bundled Editor help is unavailable. Repair or reinstall the Editor.".into(),
			)
		})?;
		Ok(json!({
			"workspace_generation": scope.workspace_generation(),
			"revision": scope.revision(),
			"references": help.search(args.query(), args.limit()),
			"design": design,
		}))
	}

	fn context(&self, scope: &ToolScope, args: &SearchArgs) -> Result<Value, ToolError> {
		let selection = self.selection(scope)?;
		let (source, references) = match (&selection.primary, self.help) {
			(Some(_), _) => ("selection", Vec::new()),
			(None, Some(help)) => ("knowledge", help.search(args.query(), args.limit())),
			(None, None) => ("knowledge", Vec::new()),
		};
		let builder = if selection.primary.is_none() {
			self.read_scoped(scope, |workspace| {
				let design = workspace
					.builder_design(json!({"action":"search","query":args.query()}), true)
					.map_err(ToolError::Service)?;
				Ok(
					json!({"design":design,"setup":workspace.backend.session().game_builder_status()}),
				)
			})?
		} else {
			Value::Null
		};
		Ok(json!({
			"builder": builder,
			"workspace_generation": scope.workspace_generation(),
			"revision": scope.revision(),
			"scene": selection.scene,
			"source": source,
			"selection": selection.primary,
			"selection_keys": selection.keys,
			"selection_count": selection.count,
			"knowledge_available": self.help.is_some(),
			"references": references,
		}))
	}

	fn list_scenes(&self, scope: &ToolScope) -> Result<Value, ToolError> {
		self.read_scoped(scope, |workspace| {
			scene_tools::list_scenes(workspace, scope)
		})
	}

	fn find_scene_objects(&self, scope: &ToolScope, args: &SearchArgs) -> Result<Value, ToolError> {
		let (document, scene) = self.read_scoped(scope, |workspace| {
			let session = workspace.backend.session();
			Ok((
				session.authored_document(),
				session.active_scene_id().clone(),
			))
		})?;
		scene_tools::find_scene_objects(&document, &scene, scope, args)
	}
}

fn verify_asset_root(root: &Path) -> Result<(), ToolError> {
	if !root.canonicalize().is_ok_and(|canonical| canonical == root) {
		return Err(ToolError::Service(
			"The project asset root changed. Reopen the project before sharing asset metadata."
				.into(),
		));
	}
	Ok(())
}
