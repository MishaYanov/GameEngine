//! Prepare water for the common Editor and Player GPU scene factory.

use std::{
	collections::{HashMap, HashSet},
	sync::Arc,
};

use bridge::water_asset::{prepare_scene_cancellable, read_pattern};
use renderer::WindowRenderer;

use super::terrain::SurfaceTextureCache;
use crate::{
	EntityKey, SceneData,
	assets::{AssetManager, Model},
};

pub(super) fn prepare_models(
	data: &SceneData,
	assets: &mut AssetManager,
	renderer: &WindowRenderer,
	cancelled: &mut impl FnMut() -> bool,
) -> Result<Option<HashMap<EntityKey, Arc<Model>>>, String> {
	let root = assets.root().to_owned();
	let Some(surfaces) = prepare_scene_cancellable(&root, data, &mut *cancelled)? else {
		return Ok(None);
	};
	if surfaces.is_empty() {
		return Ok(Some(HashMap::new()));
	}
	let enabled: HashSet<_> = data
		.entities
		.iter()
		.filter_map(|entity| {
			entity
				.water_surface
				.as_ref()
				.filter(|water| water.enabled)
				.map(|_| &entity.key)
		})
		.collect();
	let mut patterns = SurfaceTextureCache::default();
	let mut models = HashMap::new();
	for surface in surfaces {
		if cancelled() {
			return Ok(None);
		}
		if !enabled.contains(&surface.entity_key) {
			continue;
		}
		let pattern = surface
			.recipe
			.surface_pattern
			.as_ref()
			.map(|id| patterns.load(&root, id, read_pattern))
			.transpose()?;
		let key = format!(
			"water:{}:{}",
			surface.asset.fingerprint,
			pattern
				.as_ref()
				.map_or("", |(fingerprint, _)| fingerprint.as_str())
		);
		let model = assets.load_water_model(
			renderer,
			key,
			&surface.recipe,
			&surface.geometry,
			pattern.map(|(_, image)| image),
		)?;
		models.insert(surface.entity_key, model);
	}
	Ok(Some(models))
}
