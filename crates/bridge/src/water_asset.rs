//! Resolve immutable water recipes and their bounded surface patterns.

use std::{
	collections::{HashMap, hash_map::Entry},
	path::Path,
	sync::Arc,
};

use engine_core::{
	Bounds3, EntityKey, SceneData,
	asset_catalog::{AssetCatalog, AssetId, AssetKind, PersistentAsset},
	water::{MAX_WATER_RECIPE_BYTES, WaterGeometry, WaterRecipe},
};
use glam::{Mat4, Vec3};

use crate::{
	asset_io::{is_bounded_png_texture, verified_bytes},
	input_actions::{canonical_root, read_catalog},
	particle_sprite::{self, MAX_SPRITE_BYTES, SpriteImage},
};

const MAX_SCENE_SURFACES: usize = 2048;
const MAX_SCENE_RECIPE_BYTES: u64 = 24 * 1024 * 1024;
const MAX_SCENE_GEOMETRY_WORK: u64 = 64_000_000;
const MAX_SCENE_TRIANGLES: usize = 524_288;
const MAX_SCENE_POSITION: f32 = 100_000.0;

#[derive(Debug)]
pub struct PreparedWaterSurface {
	pub entity_key: EntityKey,
	pub asset: PersistentAsset,
	pub recipe: Arc<WaterRecipe>,
	pub geometry: Arc<WaterGeometry>,
	pub position: [f32; 3],
	pub world_bounds: Bounds3,
}

/// Read and decode the exact bytes selected by a catalog revision.
pub fn read(root: &Path, asset: &PersistentAsset) -> Result<(Vec<u8>, WaterRecipe), String> {
	read_entry(&canonical_root(root)?, asset)
}

/// Resolve one water recipe against a confined catalog.
pub fn load_project(root: &Path, id: &AssetId) -> Result<(PersistentAsset, WaterRecipe), String> {
	let root = canonical_root(root)?;
	let catalog = read_catalog(&root)?;
	let asset = water_recipe(&catalog, id)?;
	let (_, recipe) = read_entry(&root, asset)?;
	validate_pattern_asset(&catalog, asset, &recipe)?;
	Ok((asset.clone(), recipe))
}

/// Resolve all authored water references against one catalog snapshot.
pub fn prepare_scene(root: &Path, scene: &SceneData) -> Result<Vec<PreparedWaterSurface>, String> {
	prepare_scene_cancellable(root, scene, || false).map(|surfaces| surfaces.unwrap_or_default())
}

/// Return `None` for a superseded GPU scene job before it publishes surfaces.
pub fn prepare_scene_cancellable(
	root: &Path,
	scene: &SceneData,
	mut cancelled: impl FnMut() -> bool,
) -> Result<Option<Vec<PreparedWaterSurface>>, String> {
	if cancelled() {
		return Ok(None);
	}
	if !scene
		.entities
		.iter()
		.any(|entity| entity.water_surface.is_some())
	{
		return Ok(Some(Vec::new()));
	}
	let root = canonical_root(root)?;
	let catalog = read_catalog(&root)?;
	prepare_catalog_scene(&root, scene, &catalog, |_, _, _| Ok(()), cancelled)
}

/// Validate the selected revisions before staging a prospective scene.
pub fn prepare_scene_with(
	scene: &SceneData,
	mut resolve: impl FnMut(&AssetId) -> Result<(PersistentAsset, WaterRecipe), String>,
) -> Result<Vec<PreparedWaterSurface>, String> {
	prepare_surfaces(
		scene,
		|id| resolve(id).map(|(asset, recipe)| (asset, recipe, ())),
		|_, ()| Ok(()),
		|| false,
	)
	.map(|surfaces| surfaces.unwrap_or_default())
}

/// Freeze validated recipe bytes from the compiler's existing catalog snapshot.
pub fn prepare_scene_from_catalog(
	root: &Path,
	scene: &SceneData,
	catalog: &AssetCatalog,
	capture: impl FnMut(&PersistentAsset, &[u8], Option<&PersistentAsset>) -> Result<(), String>,
) -> Result<Vec<PreparedWaterSurface>, String> {
	let root = canonical_root(root)?;
	prepare_catalog_scene(&root, scene, catalog, capture, || false)
		.map(|surfaces| surfaces.unwrap_or_default())
}

fn prepare_catalog_scene(
	root: &Path,
	scene: &SceneData,
	catalog: &AssetCatalog,
	mut capture: impl FnMut(&PersistentAsset, &[u8], Option<&PersistentAsset>) -> Result<(), String>,
	cancelled: impl FnMut() -> bool,
) -> Result<Option<Vec<PreparedWaterSurface>>, String> {
	prepare_surfaces(
		scene,
		|id| {
			let asset = water_recipe(catalog, id)?;
			let bytes = recipe_bytes(root, asset)?;
			let recipe = WaterRecipe::decode_json(&bytes)
				.map_err(|error| format!("{}: {error}", asset.path))?;
			let pattern = validate_pattern_asset(catalog, asset, &recipe)?;
			Ok((asset.clone(), recipe, (bytes, pattern)))
		},
		|asset, (bytes, pattern)| capture(asset, &bytes, pattern),
		cancelled,
	)
}

fn prepare_surfaces<T>(
	scene: &SceneData,
	mut resolve: impl FnMut(&AssetId) -> Result<(PersistentAsset, WaterRecipe, T), String>,
	mut capture: impl FnMut(&PersistentAsset, T) -> Result<(), String>,
	mut cancelled: impl FnMut() -> bool,
) -> Result<Option<Vec<PreparedWaterSurface>>, String> {
	let mut surfaces = Vec::new();
	let mut revisions = HashMap::new();
	let mut unique_bytes = 0u64;
	let mut geometry_work = 0u64;
	let mut triangles = 0usize;
	for entity in &scene.entities {
		if cancelled() {
			return Ok(None);
		}
		let Some(component) = &entity.water_surface else {
			continue;
		};
		if surfaces.len() == MAX_SCENE_SURFACES {
			return Err("Scene supports at most 2048 authored Water Surfaces".into());
		}
		let entity_error = |error: String| format!("Object {:?}: {error}", entity.key.as_str());
		entity.validate_components().map_err(&entity_error)?;
		let id = &component.settings.asset_id;
		let position = entity.transform.position;
		let (asset, recipe, geometry) = match revisions.entry(id) {
			Entry::Occupied(entry) => entry.into_mut(),
			Entry::Vacant(entry) => {
				let (asset, recipe, source) = resolve(id).map_err(&entity_error)?;
				if &asset.id != id || asset.kind != AssetKind::WaterRecipe {
					return Err(entity_error(
						"Resolver returned a different Water Recipe".into(),
					));
				}
				asset.validate().map_err(&entity_error)?;
				unique_bytes = unique_bytes.saturating_add(asset.bytes);
				if unique_bytes > MAX_SCENE_RECIPE_BYTES {
					return Err("Scene exceeds 24 MiB of Water Recipes".into());
				}
				geometry_work += recipe.geometry_work().map_err(&entity_error)?;
				if geometry_work > MAX_SCENE_GEOMETRY_WORK {
					return Err("Scene exceeds the Water Recipe geometry work budget".into());
				}
				let Some(geometry) = recipe
					.geometry_cancellable(&mut cancelled)
					.map_err(&entity_error)?
				else {
					return Ok(None);
				};
				capture(&asset, source).map_err(&entity_error)?;
				entry.insert((asset, Arc::new(recipe), Arc::new(geometry)))
			}
		};
		triangles += geometry.indices.len() / 3;
		if triangles > MAX_SCENE_TRIANGLES {
			return Err("Scene exceeds the authored water triangle budget".into());
		}
		surfaces.push(PreparedWaterSurface {
			entity_key: entity.key.clone(),
			asset: asset.clone(),
			recipe: Arc::clone(recipe),
			geometry: Arc::clone(geometry),
			position,
			world_bounds: world_bounds(geometry.bounds, position).map_err(entity_error)?,
		});
	}
	Ok(Some(surfaces))
}

/// Resolve translated bounds using the same coordinate range as Scene authoring.
pub fn world_bounds(local: Bounds3, position: [f32; 3]) -> Result<Bounds3, String> {
	if position
		.iter()
		.any(|value| !(-MAX_SCENE_POSITION..=MAX_SCENE_POSITION).contains(value))
	{
		return Err("Water origin exceeds the supported Scene coordinate range".into());
	}
	let bounds = local.transformed(Mat4::from_translation(Vec3::from_array(position)))?;
	if bounds
		.min()
		.into_iter()
		.chain(bounds.max())
		.any(|value| value.abs() > MAX_SCENE_POSITION)
	{
		return Err("Water extends beyond the supported Scene coordinate range".into());
	}
	Ok(bounds)
}

/// Check that the recipe and catalog identify exactly the same optional pattern.
pub fn validate_pattern_asset<'a>(
	catalog: &'a AssetCatalog,
	asset: &PersistentAsset,
	recipe: &WaterRecipe,
) -> Result<Option<&'a PersistentAsset>, String> {
	if asset.kind != AssetKind::WaterRecipe
		|| asset.dependencies.as_slice() != recipe.surface_pattern.as_slice()
	{
		return Err(format!(
			"Water Recipe {:?} pattern differs from its catalog dependencies",
			asset.path
		));
	}
	recipe
		.surface_pattern
		.as_ref()
		.map(|id| texture_pattern(catalog, id))
		.transpose()
}

/// Resolve and decode a typed pattern with the engine's bounded PNG reader.
pub fn read_pattern(root: &Path, id: &AssetId) -> Result<(PersistentAsset, SpriteImage), String> {
	let root = canonical_root(root)?;
	let catalog = read_catalog(&root)?;
	let asset = texture_pattern(&catalog, id)?;
	let (_, image) = read_pattern_entry(&root, asset)?;
	Ok((asset.clone(), image))
}

/// Capture the exact pattern bytes selected by an existing catalog snapshot.
pub fn read_pattern_revision(
	root: &Path,
	asset: &PersistentAsset,
) -> Result<(Vec<u8>, SpriteImage), String> {
	asset.validate()?;
	if !is_bounded_png_texture(asset, MAX_SPRITE_BYTES) {
		return Err(pattern_error(&asset.id));
	}
	read_pattern_entry(&canonical_root(root)?, asset)
}

fn water_recipe<'a>(
	catalog: &'a AssetCatalog,
	id: &AssetId,
) -> Result<&'a PersistentAsset, String> {
	catalog
		.by_id(id)
		.filter(|asset| asset.kind == AssetKind::WaterRecipe)
		.ok_or_else(|| format!("Missing Water Recipe asset {}", id.as_str()))
}

fn texture_pattern<'a>(
	catalog: &'a AssetCatalog,
	id: &AssetId,
) -> Result<&'a PersistentAsset, String> {
	catalog
		.by_id(id)
		.filter(|asset| is_bounded_png_texture(asset, MAX_SPRITE_BYTES))
		.ok_or_else(|| pattern_error(id))
}

fn pattern_error(id: &AssetId) -> String {
	format!(
		"Water pattern requires a Texture asset {} that is a self-contained PNG within 4 MiB",
		id.as_str()
	)
}

fn read_entry(root: &Path, asset: &PersistentAsset) -> Result<(Vec<u8>, WaterRecipe), String> {
	let bytes = recipe_bytes(root, asset)?;
	let recipe =
		WaterRecipe::from_json(&bytes).map_err(|error| format!("{}: {error}", asset.path))?;
	Ok((bytes, recipe))
}

fn recipe_bytes(root: &Path, asset: &PersistentAsset) -> Result<Vec<u8>, String> {
	asset.validate()?;
	if asset.kind != AssetKind::WaterRecipe {
		return Err("Expected a Water Recipe asset".into());
	}
	verified_bytes(root, asset, MAX_WATER_RECIPE_BYTES, "Water Recipe")
}

fn read_pattern_entry(
	root: &Path,
	asset: &PersistentAsset,
) -> Result<(Vec<u8>, SpriteImage), String> {
	let bytes = verified_bytes(root, asset, MAX_SPRITE_BYTES, "Water pattern")?;
	let image = particle_sprite::decode(&bytes)
		.map_err(|error| format!("Water pattern {:?}: {error}", asset.path))?;
	Ok((bytes, image))
}
