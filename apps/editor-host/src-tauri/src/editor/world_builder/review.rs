//! Render a detached copy through the existing orbit preview and GPU resource lifetime.
use super::*;
use crate::editor::prop_preview::{preview_document, visual_entity};
use runtime::scene_data::EntityData;

pub(super) fn visuals(
	entities: Vec<EntityData>,
	assets: &mut WorldAssets,
	warnings: &mut Vec<String>,
) -> Result<Vec<EntityData>, String> {
	let mut result = vec![];
	let mut warned = false;
	for entity in entities {
		let mut copy = visual_entity(&entity);
		copy.active = entity.active;
		copy.audio_source = None;
		copy.light = None;
		copy.terrain_tile = entity.terrain_tile;
		copy.water_surface = entity.water_surface;
		if let Some(water) = &copy.water_surface {
			assets.require(&water.settings.asset_id)?;
		}
		if copy.has_mesh_component() {
			let id = copy.asset_id.clone().or_else(|| {
				assets
					.catalog()
					.by_path(&copy.model_path)
					.map(|a| a.id.clone())
			});
			if let Some(id) = id {
				assets.require(&id)?;
				if let Some(weathering) = copy
					.material
					.as_ref()
					.and_then(|m| m.pbr.as_ref())
					.and_then(|p| p.weathering.as_ref())
				{
					assets.require(&weathering.mask_asset_id)?;
				}
			} else {
				copy.renderable = false;
				copy.model_path = runtime::components::NO_MESH_PATH.into();
				copy.mesh_index = None;
				copy.mesh_id = None;
				if !warned {
					warnings.push("3D preview omits uncatalogued scene models.".into());
					warned = true;
				}
			}
		}
		result.push(copy);
	}
	Ok(result)
}
impl EditorWorkspace {
	pub(super) fn show_world_view(&mut self, p: &Prepared) -> Result<(), String> {
		p.assets.check()?;
		let document = preview_document(p.view.clone())?;
		let dir = tempfile::Builder::new()
			.prefix("world-preview-")
			.tempdir()
			.map_err(|e| e.to_string())?;
		p.assets.preview_files(dir.path())?;
		bridge::terrain_asset::prepare_scene(dir.path(), &document)?;
		bridge::water_asset::prepare_scene(dir.path(), &document)?;
		self.open_world_view(document, dir)
	}
}
