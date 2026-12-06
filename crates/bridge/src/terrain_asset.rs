//! Read immutable terrain tile revisions from a confined project asset directory.

use std::{
	collections::{HashMap, HashSet},
	path::Path,
	sync::Arc,
};

use crate::{
	asset_io::{is_bounded_png_texture, verified_bytes},
	input_actions::{canonical_root, read_catalog},
	particle_sprite::{self, MAX_SPRITE_BYTES, SpriteImage},
};
use engine_core::{
	EntityKey, SceneData,
	asset_catalog::{AssetCatalog, AssetId, AssetKind, PersistentAsset},
	components::TerrainTileSettings,
	terrain::{MAX_TERRAIN_TILE_BYTES, TerrainTile, validate_terrain_tiles},
	world::PreparedTerrainColliders,
};

// Scene preparation retains canonical samples while rendering and collision share
// them. Bound their source bytes before they can exhaust the process.
pub const MAX_SCENE_TILE_BYTES: u64 = 128 * 1024 * 1024;

#[derive(Debug)]
pub struct PreparedTerrainTile {
	pub entity_key: EntityKey,
	pub asset: PersistentAsset,
	pub tile: Arc<TerrainTile>,
	pub position: [f32; 3],
	collision: Option<TerrainTileSettings>,
}

/// Read the exact bytes and decoded tile for the given catalog revision.
pub fn read(root: &Path, asset: &PersistentAsset) -> Result<(Vec<u8>, TerrainTile), String> {
	read_entry(&canonical_root(root)?, asset)
}

/// Resolve one tile by identity and verify its declared texture layer references.
pub fn load_project(root: &Path, id: &AssetId) -> Result<(PersistentAsset, TerrainTile), String> {
	let root = canonical_root(root)?;
	let catalog = read_catalog(&root)?;
	load_in_catalog(&root, &catalog, id)
}

/// Resolve all authored tile references in one scene using one catalog snapshot.
pub fn prepare_scene(root: &Path, scene: &SceneData) -> Result<Vec<PreparedTerrainTile>, String> {
	if !scene
		.entities
		.iter()
		.any(|entity| entity.terrain_tile.is_some())
	{
		return Ok(Vec::new());
	}
	let root = canonical_root(root)?;
	let catalog = read_catalog(&root)?;
	prepare_scene_in_catalog(&root, scene, &catalog)
}

/// Prepare a scene from the same catalog snapshot used by the caller's operation.
pub fn prepare_scene_from_catalog(
	root: &Path,
	scene: &SceneData,
	catalog: &AssetCatalog,
) -> Result<Vec<PreparedTerrainTile>, String> {
	prepare_scene_in_catalog(&canonical_root(root)?, scene, catalog)
}

fn prepare_scene_in_catalog(
	root: &Path,
	scene: &SceneData,
	catalog: &AssetCatalog,
) -> Result<Vec<PreparedTerrainTile>, String> {
	prepare_scene_with(scene, |id| load_in_catalog(root, catalog, id))
}

/// Resolve the exact height samples used by the scene's active terrain.
pub fn prepare_colliders(
	root: &Path,
	scene: &SceneData,
) -> Result<PreparedTerrainColliders, String> {
	colliders_from_tiles(&prepare_scene(root, scene)?)
}

/// Build the collision batch directly from verified tile records.
pub fn colliders_from_tiles(
	tiles: &[PreparedTerrainTile],
) -> Result<PreparedTerrainColliders, String> {
	let colliders = tiles
		.iter()
		.filter_map(|record| {
			let settings = record.collision.as_ref()?;
			Some(
				record
					.tile
					.heightfield(settings.max_walkable_slope_degrees, settings.interaction)
					.map(|field| (record.entity_key.clone(), record.asset.id.clone(), field)),
			)
		})
		.collect::<Result<Vec<_>, _>>()?;
	PreparedTerrainColliders::new(colliders)
}

/// Prepare the same scene layout using a resolver that can also freeze package bytes.
pub fn prepare_scene_with(
	scene: &SceneData,
	mut resolve: impl FnMut(&AssetId) -> Result<(PersistentAsset, TerrainTile), String>,
) -> Result<Vec<PreparedTerrainTile>, String> {
	let mut prepared = Vec::new();
	let mut seen = HashSet::new();
	let mut bytes = 0u64;
	for entity in &scene.entities {
		let Some(component) = &entity.terrain_tile else {
			continue;
		};
		let entity_error = |error: String| format!("Object {:?}: {error}", entity.key.as_str());
		entity.validate_components().map_err(&entity_error)?;
		let id = &component.settings.asset_id;
		if !seen.insert(id) {
			return Err(format!(
				"Terrain Tile revision {} is placed more than once",
				id.as_str()
			));
		}
		let (asset, tile) = resolve(id).map_err(entity_error)?;
		if &asset.id != id || asset.kind != AssetKind::TerrainTile {
			return Err(format!(
				"Resolver returned a different Terrain Tile asset for {}",
				id.as_str()
			));
		}
		bytes = bytes.saturating_add(asset.bytes);
		if bytes > MAX_SCENE_TILE_BYTES {
			return Err("Scene terrain preparation exceeds 128 MiB of tile data".into());
		}
		prepared.push(PreparedTerrainTile {
			entity_key: entity.key.clone(),
			asset,
			tile: Arc::new(tile),
			position: entity.transform.position,
			collision: (entity.active && component.enabled).then(|| component.settings.clone()),
		});
	}
	validate_terrain_tiles(prepared.iter().map(|record| record.tile.as_ref()))?;
	validate_placements(&prepared)?;
	Ok(prepared)
}

/// Read a catalogued layer with the existing bounded PNG decoder.
pub fn read_layer(root: &Path, id: &AssetId) -> Result<(PersistentAsset, SpriteImage), String> {
	let root = canonical_root(root)?;
	let catalog = read_catalog(&root)?;
	let asset = texture_layer(&catalog, id)?;
	let (_, image) = read_layer_entry(&root, asset)?;
	Ok((asset.clone(), image))
}

/// Read and decode the exact PNG bytes for a layer from a captured catalog.
pub fn read_layer_revision(
	root: &Path,
	asset: &PersistentAsset,
) -> Result<(Vec<u8>, SpriteImage), String> {
	asset.validate()?;
	if !is_layer(asset) {
		return Err(layer_type_error(&asset.id));
	}
	read_layer_entry(&canonical_root(root)?, asset)
}

fn read_layer_entry(
	root: &Path,
	asset: &PersistentAsset,
) -> Result<(Vec<u8>, SpriteImage), String> {
	let bytes = verified_bytes(root, asset, MAX_SPRITE_BYTES, "Terrain layer")?;
	let image = particle_sprite::decode(&bytes)
		.map_err(|error| format!("Terrain layer {:?}: {error}", asset.path))?;
	Ok((bytes, image))
}

fn load_in_catalog(
	root: &Path,
	catalog: &AssetCatalog,
	id: &AssetId,
) -> Result<(PersistentAsset, TerrainTile), String> {
	let asset = catalog
		.by_id(id)
		.filter(|asset| asset.kind == AssetKind::TerrainTile)
		.ok_or_else(|| format!("Missing Terrain Tile asset {}", id.as_str()))?;
	let (_, tile) = read_entry(root, asset)?;
	validate_layer_assets(catalog, asset, &tile)?;
	Ok((asset.clone(), tile))
}

/// Verify that catalog dependencies describe exactly the textures in the tile layers.
pub fn validate_layer_assets(
	catalog: &AssetCatalog,
	asset: &PersistentAsset,
	tile: &TerrainTile,
) -> Result<(), String> {
	let dependencies = &asset.dependencies;
	if dependencies.len() != tile.layers.len()
		|| dependencies.iter().any(|id| !tile.layers.contains(id))
		|| tile.layers.iter().any(|id| !dependencies.contains(id))
	{
		return Err(format!(
			"Terrain Tile {:?} layer references differ from its catalog dependencies",
			asset.path
		));
	}
	for id in &tile.layers {
		texture_layer(catalog, id)
			.map_err(|error| format!("Terrain Tile {:?}: {error}", asset.path))?;
	}
	Ok(())
}

fn texture_layer<'a>(
	catalog: &'a AssetCatalog,
	id: &AssetId,
) -> Result<&'a PersistentAsset, String> {
	catalog
		.by_id(id)
		.filter(|asset| is_layer(asset))
		.ok_or_else(|| layer_type_error(id))
}

fn is_layer(asset: &PersistentAsset) -> bool {
	is_bounded_png_texture(asset, MAX_SPRITE_BYTES)
}

fn layer_type_error(id: &AssetId) -> String {
	format!(
		"Terrain layer requires a Texture asset {} that is a self-contained PNG within 4 MiB",
		id.as_str()
	)
}

fn read_entry(root: &Path, asset: &PersistentAsset) -> Result<(Vec<u8>, TerrainTile), String> {
	asset.validate()?;
	if asset.kind != AssetKind::TerrainTile {
		return Err("Expected a Terrain Tile asset".into());
	}
	let bytes = verified_bytes(root, asset, MAX_TERRAIN_TILE_BYTES, "Terrain asset")?;
	let tile =
		TerrainTile::from_bytes(&bytes).map_err(|error| format!("{}: {error}", asset.path))?;
	Ok((bytes, tile))
}

fn validate_placements(prepared: &[PreparedTerrainTile]) -> Result<(), String> {
	let positions: HashMap<_, _> = prepared
		.iter()
		.map(|record| ((&record.tile.terrain_id, record.tile.grid), record.position))
		.collect();
	let mut origins = HashMap::<&AssetId, (f32, [[f64; 2]; 2])>::new();
	for record in prepared {
		let tile = &record.tile;
		let extent = [
			(tile.columns - 1) as f32 * tile.cell_size[0],
			(tile.rows - 1) as f32 * tile.cell_size[1],
		];
		let [x, y, z] = record.position;
		let end = [x + extent[0], z + extent[1]];
		let error = || {
			format!(
				"Terrain Tile object {:?} is outside its shared grid origin or world precision",
				record.entity_key.as_str()
			)
		};
		if !record.position.iter().all(|value| value.is_finite())
			|| !end.iter().all(|value| value.is_finite())
			|| x + tile.cell_size[0] == x
			|| z + tile.cell_size[1] == z
			|| end[0] - tile.cell_size[0] == end[0]
			|| end[1] - tile.cell_size[1] == end[1]
			|| tile.heights.iter().any(|height| !(y + height).is_finite())
		{
			return Err(error());
		}
		let limits = [
			origin_interval(x, extent[0], tile.grid[0]),
			origin_interval(z, extent[1], tile.grid[1]),
		];
		let (base_y, prior) = origins.entry(&tile.terrain_id).or_insert((y, limits));
		if *base_y != y {
			return Err(error());
		}
		for (combined, limits) in prior.iter_mut().zip(limits) {
			combined[0] = combined[0].max(limits[0]);
			combined[1] = combined[1].min(limits[1]);
			if combined[0] > combined[1] {
				return Err(error());
			}
		}
		let neighbor = |dx, dz| {
			let [grid_x, grid_z] = tile.grid;
			positions
				.get(&(
					&tile.terrain_id,
					[grid_x.checked_add(dx)?, grid_z.checked_add(dz)?],
				))
				.copied()
		};
		let matches = neighbor(1, 0).is_none_or(|east| east == [end[0], y, z])
			&& neighbor(0, 1).is_none_or(|south| south == [x, y, end[1]])
			&& neighbor(1, 1).is_none_or(|corner| corner == [end[0], y, end[1]])
			&& neighbor(-1, 1).is_none_or(|corner| {
				[corner[0] + extent[0], corner[1], corner[2]] == [x, y, end[1]]
			});
		if !matches {
			return Err(format!(
				"Terrain Tile object {:?} has a gap at a shared world border",
				record.entity_key.as_str()
			));
		}
	}
	Ok(())
}

fn origin_interval(position: f32, extent: f32, grid: i32) -> [f64; 2] {
	// A valid common origin may round to a different f32 at each tile. Use
	// the rounding interval so placement validation is independent of order.
	let offset = f64::from(extent) * f64::from(grid);
	[
		(f64::from(position.next_down()) + f64::from(position)) * 0.5 - offset,
		(f64::from(position.next_up()) + f64::from(position)) * 0.5 - offset,
	]
}
