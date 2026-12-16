use super::*;
use runtime::material::definition::MaterialDefinition;
use runtime::{
	asset_catalog::{AssetId, AssetKind, PersistentAsset},
	assets::project_assets,
};

#[derive(Serialize)]
pub struct MaterialEntry {
	id: AssetId,
	path: String,
	fingerprint: String,
}

impl From<PersistentAsset> for MaterialEntry {
	fn from(asset: PersistentAsset) -> Self {
		Self {
			id: asset.id,
			path: asset.path,
			fingerprint: asset.fingerprint,
		}
	}
}

#[derive(Serialize)]
pub struct MaterialDto {
	#[serde(flatten)]
	entry: MaterialEntry,
	definition: MaterialDefinition,
}

fn check(current: &EditorWorkspace, generation: u64, revision: u64) -> Result<(), String> {
	if current.generation != generation {
		return Err("Material editor belongs to a closed project".into());
	}
	current.check_revision(revision)
}

#[tauri::command]
pub fn editor_migrate_shader_graph(
	window: WebviewWindow,
	graph: runtime::material_graph::MaterialGraph,
) -> Result<runtime::material::shader_graph::ShaderGraph, String> {
	trusted_window(&window)?;
	runtime::material::shader_graph::ShaderGraph::migrate(&graph)
}

/// Pure, bounded preview. Failed edits never touch the asset catalog or current scene.
#[tauri::command]
pub fn editor_preview_material_effect(
	window: WebviewWindow,
	source: String,
	seconds: f32,
) -> Result<runtime::material::effect::Preview, String> {
	trusted_window(&window)?;
	let definition = MaterialDefinition::from_json(source)?;
	definition.compile_effect(&definition.parameters)?
		.ok_or("Add an effect to preview")?
		.preview(seconds)
}

#[tauri::command]
pub async fn editor_list_materials(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	expected_generation: u64,
	expected_revision: u64,
) -> Result<Vec<MaterialEntry>, String> {
	trusted_window(&window)?;
	workspace(state, false, None, move |current| {
		check(current, expected_generation, expected_revision)?;
		Ok(project_assets::load_catalog(&current.asset_root)?
			.assets
			.into_iter()
			.filter(|asset| asset.kind == AssetKind::Material)
			.map(Into::into)
			.collect())
	})
	.await
}

#[tauri::command]
pub async fn editor_load_material(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	asset_id: AssetId,
	expected_generation: u64,
	expected_revision: u64,
) -> Result<MaterialDto, String> {
	trusted_window(&window)?;
	workspace(state, false, None, move |current| {
		check(current, expected_generation, expected_revision)?;
		let (asset, definition) = bridge::material_asset::load_project(&current.asset_root, &asset_id)?;
		Ok(MaterialDto {
			entry: asset.into(),
			definition,
		})
	})
	.await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)] // Tauri exposes the asset edit fields in its public request.
pub async fn editor_save_material(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	asset_id: Option<AssetId>,
	expected_fingerprint: Option<String>,
	path: Option<String>,
	definition: MaterialDefinition,
	expected_generation: u64,
	expected_revision: u64,
) -> Result<MaterialDto, String> {
	trusted_window(&window)?;
	workspace(state, true, Some("save_material"), move |current| {
		check(current, expected_generation, expected_revision)?;
		if current.backend.session().is_playing() || current.backend.session().has_transaction() {
			return Err("Stop Play and finish the scene edit before saving materials".into());
		}
		current.backend.validate_asset_invalidation().map_err(|error| error.to_string())?;
		let (destination, previous) =
			match (asset_id.as_ref(), expected_fingerprint.as_deref(), path) {
				(Some(id), Some(fingerprint), None) => {
					let catalog = project_assets::load_catalog(&current.asset_root)?;
					let asset = catalog
						.by_id(id)
						.ok_or("Material definition identity is unavailable")?;
					(asset.path.clone(), Some((id, fingerprint)))
				}
				(None, None, Some(path)) => (path, None),
				_ => {
					return Err(
						"Create requires a path. Save requires an asset ID and fingerprint.".into(),
					);
				}
			};
		current.validate_asset_destination(&destination)?;
		if let Some((id, _)) = previous {
			let catalog = project_assets::load_catalog(&current.asset_root)?;
			current.backend.session().try_for_each_retained_document(|document| {
				bridge::material_asset::validate_replacement(
					&current.asset_root, &catalog, &document.entities, id, &definition,
				)
			})?;
			current.backend.session().try_for_each_retained_entity(|entity| {
				if let Some(binding) = entity.material.as_ref().and_then(|m| m.binding.as_ref())
					.filter(|binding| &binding.asset_id == id)
				{
					definition.resolve(binding)
						.map_err(|error| format!("Material on {:?}: {error}", entity.key.as_str()))?;
				}
				Ok(())
			})?;
		}
		let asset = project_assets::prepare_material(
			&current.asset_root,
			&destination,
			previous,
			&definition,
		)?
		.publish()?;
		current.asset_published()?;
		Ok(MaterialDto {
			entry: asset.into(),
			definition,
		})
	})
	.await
}
