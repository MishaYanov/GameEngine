//! Game Builder has one preview/commit boundary. External clients can enqueue a
//! single review, but only the trusted desktop command can accept it.
#[path = "game_builder/blueprints.rs"]
pub(super) mod blueprints;
#[path = "game_builder/store.rs"]
pub(crate) mod store;
#[cfg(test)]
#[path = "game_builder/tests.rs"]
mod tests;
use super::{EditorWorkspace, WorkspaceKind};
use runtime::{
	asset_catalog::AssetId,
	assets::project_assets::{prepare_primitive, PreparedPrimitive},
	editor::game_builder::GameBuilderDraft,
	PrimitiveKind,
};
use serde::Deserialize;
use serde_json::{json, Value};

pub(crate) type GrantCheck = Box<dyn Fn() -> bool + Send + Sync>;
#[derive(Default)]
pub(crate) struct Proposals {
	pub(super) allowed: bool,
	pub(super) pending: Option<Pending>,
	pub(super) world_preview: Option<std::sync::Arc<super::world_builder::mcp::AgentPreview>>,
}
pub(super) struct Pending {
	pub(super) value: Value,
	revision: u64,
	pub(super) review: Option<String>,
	valid: GrantCheck,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuilderRequest {
	pub expected_generation: u64,
	pub expected_revision: u64,
	pub action: String,
	pub data: Value,
}

pub(crate) fn string<'a>(data: &'a Value, key: &str) -> Result<&'a str, String> {
	data[key].as_str().ok_or_else(|| format!("Missing {key}"))
}

impl EditorWorkspace {
	pub(crate) fn check_builder(&self, generation: u64, revision: u64) -> Result<(), String> {
		if generation != self.generation || revision != self.backend.session().revision() {
			return Err("The project changed. Refresh Game Builder and review again.".into());
		}
		if self.backend.session().is_playing() || self.backend.session().has_transaction() {
			return Err("Stop Play and finish the active edit to use Game Builder.".into());
		}
		if !matches!(self.workspace_kind, WorkspaceKind::ManifestBacked) {
			return Err("Open a project manifest to use Game Builder.".into());
		}
		Ok(())
	}

	pub(super) fn proposals(&self) -> Result<std::sync::MutexGuard<'_, Proposals>, String> {
		let mut proposals = self
			.builder_proposals
			.lock()
			.map_err(|_| "Proposal queue unavailable")?;
		if proposals
			.pending
			.as_ref()
			.is_some_and(|p| !(p.valid)() || p.revision != self.backend.session().revision())
		{
			proposals.pending = None;
		}
		Ok(proposals)
	}

	pub(crate) fn proposals_enabled(&self) -> bool {
		self.proposals().is_ok_and(|p| p.allowed)
	}

	pub(crate) fn submit_builder(
		&self,
		summary: &str,
		draft: Option<GameBuilderDraft>,
		design: Option<Value>,
		review: Option<String>,
		valid: GrantCheck,
	) -> Result<Value, String> {
		self.submit_review(
			summary,
			json!({"draft":draft,"design":design}),
			review,
			valid,
		)
	}

	pub(super) fn submit_review(
		&self,
		summary: &str,
		mut value: Value,
		review: Option<String>,
		valid: GrantCheck,
	) -> Result<Value, String> {
		let mut queue = self.proposals()?;
		if !queue.allowed || !valid() {
			return Err("Enable proposal submission in Game Builder for this project.".into());
		}
		if queue.pending.is_some() {
			return Err("The editor has a pending proposal. Review it first.".into());
		}
		if summary.trim().is_empty()
			|| summary.chars().count() > 240
			|| summary.chars().any(char::is_control)
		{
			return Err("Provide a short proposal summary.".into());
		}
		let id = AssetId::generate();
		value["id"] = json!(id);
		value["summary"] = json!(summary);
		queue.pending = Some(Pending {
			value,
			revision: self.backend.session().revision(),
			review,
			valid,
		});
		Ok(json!({"id":id,"state":"awaiting_editor_review"}))
	}

	pub(crate) fn builder_review(&self, draft: &mut GameBuilderDraft) -> Result<Value, String> {
		let assets = self.prepare_builder_draft(draft)?;
		let session = self.backend.session();
		let review = session.preview_game_builder(session.revision(), draft)?;
		let sources = self
			.shared_design_ids()?
			.into_iter()
			.map(|id| self.shared_design_hash(&id).map(|hash| (id, hash)))
			.collect::<Result<Vec<_>, _>>()?;
		let scope = json!([
			self.generation,
			session.revision(),
			session.active_scene_id(),
			draft,
			assets,
			sources,
			review
		]);
		let mut value = json!(review);
		value["preview_hash"] = json!(store::hash(&scope.to_string()));
		Ok(value)
	}

	pub(crate) fn builder_status(&self, local: bool) -> Result<Value, String> {
		let session = self.backend.session();
		let mut value = json!(session.game_builder_status());
		value["current"] = json!(session.game_builder_current());
		if local {
			let profiles = runtime::editor::game_builder::GAME_BUILDER_PROFILES
				.into_iter()
				.map(GameBuilderDraft::for_profile)
				.collect::<Result<Vec<_>, _>>()?;
			value["profiles"] = json!(profiles);
		}
		value["revision"] = json!(session.revision());
		value["scene"] = json!(session.active_scene_id());
		let queue = self.proposals()?;
		value["allow_proposals"] = json!(queue.allowed);
		if local {
			value["pending"] = json!(queue
				.pending
				.as_ref()
				.filter(|p| p.value["world"].is_null())
				.map(|p| &p.value));
		}
		Ok(value)
	}

	pub(crate) fn game_builder(&mut self, req: BuilderRequest) -> Result<Value, String> {
		self.check_builder(req.expected_generation, req.expected_revision)?;
		let data = req.data;
		match req.action.as_str() {
			"status" => self.builder_status(true),
			"capture" => Ok(json!(self
				.backend
				.session()
				.capture_game_builder_layout()?)),
			"blueprints" => self.builder_library(),
			"read_blueprint" => self.builder_blueprint(string(&data, "id")?),
			"save_blueprint" => self.save_blueprint(data),
			"design" => {
				if data["proposal"] == true && data["action"] == "save" {
					let queue = self.proposals()?;
					let pending = queue
						.pending
						.as_ref()
						.ok_or("The proposal expired. Request a new review.")?;
					let design = &pending.value["design"];
					if ["id", "markdown", "expected_hash"]
						.iter()
						.any(|k| design[*k] != data[*k])
					{
						return Err("The document proposal changed. Review it again.".into());
					}
				}
				self.builder_design(data, false)
			}
			"proposals" => {
				let mut queue = self.proposals()?;
				queue.allowed = data["allow"]
					.as_bool()
					.ok_or("Choose whether to allow proposals")?;
				if !queue.allowed {
					queue.world_preview = None;
					queue.pending = None
				}
				Ok(json!(queue.allowed))
			}
			"dismiss" => {
				let mut queue = self.proposals()?;
				if queue
					.pending
					.as_ref()
					.is_some_and(|p| p.value["id"] == data["id"])
				{
					queue.pending = None;
					return Ok(json!(true));
				}
				Ok(json!(false))
			}
			"preview" | "apply" => {
				let mut draft: GameBuilderDraft = serde_json::from_value(data["draft"].clone())
					.map_err(|e| format!("Invalid setup. {e}"))?;
				let review = self.builder_review(&mut draft)?;
				if let Some(id) = data["proposal_id"].as_str() {
					let queue = self.proposals()?;
					let pending = queue
						.pending
						.as_ref()
						.ok_or("The proposal expired. Request a new review.")?;
					if pending.value["id"] != id
						|| pending.review.as_deref() != review["preview_hash"].as_str()
					{
						return Err("The proposal or one of its dependencies changed. Request a new review.".into());
					}
				}
				if req.action == "preview" {
					return Ok(review);
				}
				if string(&data, "preview_hash")? != review["preview_hash"] {
					return Err("Setup changed. Review changes before applying.".into());
				}
				self.commit_builder(req.expected_revision, &draft)?;
				if data["proposal_id"].is_string() {
					self.proposals()?.pending = None;
				}
				self.scene_warming.invalidate_assets();
				self.cache_bounds();
				self.backend
					.snapshot()
					.map(|s| json!(s))
					.map_err(|e| e.to_string())
			}
			_ => Err("Unknown Game Builder action".into()),
		}
	}

	fn commit_builder(&mut self, revision: u64, draft: &GameBuilderDraft) -> Result<(), String> {
		if !draft.needs_cube() {
			return self
				.backend
				.apply_game_builder(revision, draft, None)
				.map(|_| ())
				.map_err(|e| e.to_string());
		}
		let cube = prepare_primitive(
			&self.asset_root,
			PrimitiveKind::Cube,
			include_bytes!("../../assets/primitives/cube.glb"),
		)?;
		let asset = match &cube {
			PreparedPrimitive::Existing(asset) => asset,
			PreparedPrimitive::New(change) => change.asset(),
		};
		self.validate_asset_destination(&asset.path)?;
		let mut apply = |asset: &runtime::asset_catalog::PersistentAsset| {
			self.backend
				.apply_game_builder(revision, draft, Some(asset.id.clone()))
				.map(|_| ())
				.map_err(|e| e.to_string())
		};
		match cube {
			PreparedPrimitive::Existing(asset) => apply(&asset),
			PreparedPrimitive::New(change) => change.publish_new_with(apply),
		}
	}
}
