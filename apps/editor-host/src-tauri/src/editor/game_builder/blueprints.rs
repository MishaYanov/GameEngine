//! A blueprint contains a portable recipe and references, never executable code or absolute paths.
use super::super::documents::resolve_existing;
use super::{store, EditorWorkspace, GameBuilderDraft};
use runtime::{
	asset_catalog::{AssetCatalog, AssetId, AssetKind, PersistentAsset},
	assets::project_assets::{load_catalog, load_input_actions},
	editor::game_builder::BUILDER_CUBE_PATH as CUBE,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::Path};

const KIND: &str = "blueprints";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Blueprint {
	schema_version: u32,
	name: String,
	#[serde(default)]
	description: String,
	#[serde(default)]
	tags: Vec<String>,
	draft: GameBuilderDraft,
	#[serde(default)]
	dependencies: Vec<Dependency>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Dependency {
	id: Option<AssetId>,
	kind: AssetKind,
	path: String,
	#[serde(default)]
	missing: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Save {
	id: Option<String>,
	expected_hash: Option<String>,
	name: String,
	#[serde(default)]
	description: String,
	#[serde(default)]
	tags: Vec<String>,
	draft: GameBuilderDraft,
}

fn decode(text: &str) -> Result<Blueprint, String> {
	if text.len() as u64 > store::BLUEPRINT_LIMIT {
		return Err("Blueprint exceeds 2 MiB".into());
	}
	let recipe: Blueprint =
		serde_json::from_str(text).map_err(|e| format!("Invalid blueprint. {e}"))?;
	if recipe.schema_version != 1 {
		return Err("Unsupported blueprint version".into());
	}
	if recipe.name.trim().is_empty()
		|| recipe.name.len() > 128
		|| recipe.name.chars().any(char::is_control)
		|| recipe.description.len() > 2048
		|| recipe.tags.len() > 16
		|| recipe.tags.iter().any(|t| t.len() > 48)
		|| recipe.dependencies.len() > 1024
	{
		return Err("Invalid blueprint name, tags, description or dependency count".into());
	}
	for item in &recipe.dependencies {
		if !matches!(item.kind, AssetKind::Model | AssetKind::InputActions)
			|| item.path.len() > 1024
			|| item.path.contains([':', '\\'])
			|| item.path.split('/').any(|s| matches!(s, "" | "." | ".."))
		{
			return Err("Invalid blueprint dependency".into());
		}
	}
	recipe.draft.validate()?;
	Ok(recipe)
}

fn dependency(asset: &PersistentAsset) -> Dependency {
	Dependency {
		id: Some(asset.id.clone()),
		kind: asset.kind,
		path: asset.path.clone(),
		missing: false,
	}
}

// Resolve identities before paths. Rebind numeric mesh slots only when the user explicitly
// selected a new asset or the originating catalog has different IDs.
fn resolve(
	root: &Path,
	catalog: &AssetCatalog,
	draft: &mut GameBuilderDraft,
	original: &[Dependency],
	strict: bool,
) -> Result<Vec<Dependency>, String> {
	let mut deps = BTreeMap::new();
	if !draft.includes("input") {
		draft.input_asset = None;
	}
	if !draft.includes("map") || draft.preset != "selection" {
		draft.objects.clear();
	}
	if let Some(id) = &draft.input_asset {
		let original_path = original
			.iter()
			.find(|d| d.id.as_ref() == Some(id) && d.kind == AssetKind::InputActions)
			.map(|d| d.path.as_str())
			.unwrap_or("");
		if let Some(asset) = catalog
			.by_id(id)
			.or_else(|| catalog.by_path(original_path))
			.filter(|a| a.kind == AssetKind::InputActions)
		{
			let mut item = dependency(asset);
			if let Err(error) = load_input_actions(root, asset) {
				if strict {
					return Err(error);
				}
				item.missing = true;
			}
			deps.insert(asset.path.clone(), item);
			draft.input_asset = Some(asset.id.clone());
		} else if strict {
			return Err("Reconnect the Input Actions asset or use project input bindings.".into());
		} else {
			deps.insert(
				original_path.to_owned(),
				Dependency {
					id: Some(id.clone()),
					kind: AssetKind::InputActions,
					path: original_path.into(),
					missing: true,
				},
			);
		}
	}
	for object in &mut draft.objects {
		if matches!(object.model_path.as_str(), CUBE | "__no_mesh__") {
			object.asset_id = None;
			object.mesh_id = None;
			continue;
		}
		let Some(asset) = object
			.asset_id
			.as_ref()
			.and_then(|id| catalog.by_id(id))
			.or_else(|| catalog.by_path(&object.model_path))
			.filter(|a| a.kind == AssetKind::Model)
		else {
			if strict {
				return Err(format!(
					"Reconnect the model '{}' before applying.",
					object.model_path
				));
			}
			deps.insert(
				object.model_path.clone(),
				Dependency {
					path: object.model_path.clone(),
					id: object.asset_id.clone(),
					kind: AssetKind::Model,
					missing: true,
				},
			);
			continue;
		};
		let item = deps.entry(asset.path.clone()).or_insert_with(|| {
			let mut item = dependency(asset);
			item.missing = resolve_existing(root, &asset.path).is_err();
			item
		});
		if item.missing && strict {
			return Err(format!("Reconnect the model '{}'.", asset.path));
		}
		let same = object.asset_id.as_ref() == Some(&asset.id);
		if let Some(index) = object.mesh_index {
			let mesh = if let Some(id) = object.mesh_id.as_ref().filter(|_| same) {
				asset
					.meshes
					.iter()
					.find(|m| m.identity.as_ref().is_some_and(|i| &i.id == id))
			} else {
				asset.meshes.iter().find(|m| m.index == index)
			};
			if let Some(mesh) = mesh {
				object.mesh_index = Some(mesh.index);
				object.mesh_id = mesh.identity.as_ref().map(|i| i.id.clone());
			} else if strict {
				return Err(format!("Review the mesh assignment for '{}'.", asset.path));
			} else {
				item.missing = true;
			}
		}
		object.model_path = asset.path.clone();
		object.asset_id = Some(asset.id.clone());
	}
	Ok(deps.into_values().collect())
}

/// World Builder stamps only static map content. A template's player, controls,
/// input map and objective are never activated in the destination world.
pub(crate) fn load_layout(root: &Path, id: &str) -> Result<GameBuilderDraft, String> {
	decode_layout(root, &load_catalog(root)?, &store::read(root, KIND, id)?)
}

pub(crate) fn decode_layout(
	root: &Path,
	catalog: &AssetCatalog,
	text: &str,
) -> Result<GameBuilderDraft, String> {
	let mut source = decode(text)?;
	if !source.draft.includes("map") {
		return Err("Choose a Game Builder blueprint that includes a map.".into());
	}
	source.draft.steps = vec!["map".into()];
	source.draft.player_key = None;
	source.draft.replace_map = false;
	resolve(root, catalog, &mut source.draft, &source.dependencies, true)?;
	source.draft.validate()?;
	Ok(source.draft)
}

impl EditorWorkspace {
	pub(super) fn prepare_builder_draft(
		&self,
		draft: &mut GameBuilderDraft,
	) -> Result<String, String> {
		draft.validate()?;
		let catalog = load_catalog(&self.asset_root)?;
		let deps = resolve(&self.asset_root, &catalog, draft, &[], true)?;
		let mut state = String::new();
		for dep in deps {
			let asset = catalog
				.by_path(&dep.path)
				.ok_or("Missing blueprint dependency")?;
			let path = resolve_existing(&self.asset_root, &asset.path)?;
			let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
			if asset.bytes != meta.len() {
				return Err(format!("Reimport '{}' before use.", dep.path));
			}
			state.push_str(&format!(
				"{}:{}:{:?}",
				asset.id.as_str(),
				asset.fingerprint,
				meta.modified().ok()
			));
		}
		if draft.needs_cube() {
			if let Some(asset) = catalog.by_path(CUBE) {
				state.push_str(&asset.fingerprint);
				state.push_str(asset.id.as_str());
			}
		}
		Ok(store::hash(&state))
	}

	pub(crate) fn builder_library(&self) -> Result<Value, String> {
		let mut result = Vec::new();
		let mut bytes = 0;
		for id in store::list(&self.asset_root, KIND)? {
			let text = store::read(&self.asset_root, KIND, &id)?;
			bytes += text.len();
			if bytes > 32 * 1024 * 1024 {
				return Err("Blueprint library exceeds 32 MiB. Archive unused blueprints.".into());
			}
			let recipe = decode(&text).map_err(|e| format!("{id}: {e}"))?;
			result.push(json!({"id":id,"hash":store::hash(&text),"name":recipe.name,"description":recipe.description,"tags":recipe.tags,"preset":recipe.draft.preset,"steps":recipe.draft.steps,"grid":recipe.draft.grid}));
		}
		Ok(Value::Array(result))
	}

	pub(crate) fn builder_blueprint(&self, id: &str) -> Result<Value, String> {
		let text = store::read(&self.asset_root, KIND, id)?;
		self.parse_blueprint(id, &text)
	}

	pub(crate) fn parse_blueprint(&self, id: &str, text: &str) -> Result<Value, String> {
		let mut recipe = decode(text)?;
		let catalog = load_catalog(&self.asset_root)?;
		if id.is_empty() {
			recipe.draft.player_key = None;
			recipe.draft.animation_target = None;
			recipe.draft.replace_map = false;
		}
		recipe.dependencies = resolve(
			&self.asset_root,
			&catalog,
			&mut recipe.draft,
			&recipe.dependencies,
			false,
		)?;
		let mut result = serde_json::to_value(recipe).map_err(|e| e.to_string())?;
		result["id"] = json!(id);
		result["hash"] = json!(store::hash(text));
		Ok(result)
	}

	pub(crate) fn blueprint_export(&self, id: &str) -> Result<String, String> {
		let mut recipe = decode(&store::read(&self.asset_root, KIND, id)?)?;
		recipe.draft.player_key = None;
		recipe.draft.animation_target = None;
		serde_json::to_string_pretty(&recipe).map_err(|e| e.to_string())
	}

	pub(super) fn save_blueprint(&self, data: Value) -> Result<Value, String> {
		let mut save: Save = serde_json::from_value(data).map_err(|e| e.to_string())?;
		let id = save
			.id
			.unwrap_or_else(|| AssetId::generate().as_str().to_owned());
		let catalog = load_catalog(&self.asset_root)?;
		save.draft.validate()?;
		let deps = resolve(&self.asset_root, &catalog, &mut save.draft, &[], true)?;
		let recipe = Blueprint {
			schema_version: 1,
			name: save.name.trim().into(),
			tags: save.tags,
			description: save.description,
			draft: save.draft,
			dependencies: deps,
		};
		let text = serde_json::to_string_pretty(&recipe).map_err(|e| e.to_string())?;
		let result = self.parse_blueprint(&id, &text)?;
		store::write(
			&self.asset_root,
			KIND,
			&id,
			&text,
			save.expected_hash.as_deref(),
		)?;
		Ok(result)
	}
}
