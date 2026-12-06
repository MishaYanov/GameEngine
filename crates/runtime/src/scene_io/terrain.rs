//! Prepare renderable terrain through the same validated asset path as export.

use std::{
	collections::{HashMap, HashSet},
	path::PathBuf,
	sync::Arc,
};

use bridge::terrain_asset::{PreparedTerrainTile, prepare_scene, read_layer};
use engine_core::asset_catalog::AssetId;
use engine_core::world::TerrainColliderResolver;
use renderer::WindowRenderer;
use sha2::{Digest, Sha256};

use crate::{
	EntityKey, SceneData,
	assets::{AssetManager, ImageAsset, Model, TerrainRenderData},
};

const MAX_LAYER_CACHE_BYTES: usize = 64 * 1024 * 1024;
const MAX_BAKED_PIXELS_PER_LOAD: usize = 32 * 1024 * 1024;

/// Give Editor, Player, and headless the same confined terrain collision source.
pub fn terrain_collider_resolver(root: PathBuf) -> TerrainColliderResolver {
	Arc::new(move |_, document| bridge::terrain_asset::prepare_colliders(&root, document))
}

pub(super) fn prepare_models(
	data: &SceneData,
	assets: &mut AssetManager,
	renderer: &WindowRenderer,
	cancelled: &mut impl FnMut() -> bool,
) -> Result<Option<HashMap<EntityKey, Arc<Model>>>, String> {
	let tiles = prepare_scene(assets.root(), data)?;
	if tiles.is_empty() {
		return Ok(Some(HashMap::new()));
	}
	let enabled: HashSet<_> = data
		.entities
		.iter()
		.filter(|entity| {
			entity
				.terrain_tile
				.as_ref()
				.is_some_and(|component| component.enabled)
		})
		.map(|entity| &entity.key)
		.collect();
	let by_grid: HashMap<_, _> = tiles
		.iter()
		.filter(|item| enabled.contains(&item.entity_key))
		.map(|item| ((&item.tile.terrain_id, item.tile.grid), item))
		.collect();
	let root = assets.root().to_owned();
	let mut layers = SurfaceTextureCache::default();
	let mut baked_pixels = 0;
	let mut models = HashMap::new();
	for item in &tiles {
		if cancelled() {
			return Ok(None);
		}
		if !enabled.contains(&item.entity_key) {
			continue;
		}
		let neighbors = neighbors(item, &by_grid);
		let images = item
			.tile
			.layers
			.iter()
			.map(|id| layers.load(&root, id, read_layer))
			.collect::<Result<Vec<_>, _>>()?;
		let mut render_key = format!("terrain:{}", item.asset.fingerprint);
		for (side, neighbor) in neighbors.into_iter().enumerate() {
			render_key.push(':');
			if let Some(neighbor) = neighbor {
				render_key.push_str(&seam_fingerprint(&neighbor.tile, side));
			}
		}
		for (fingerprint, _) in &images {
			render_key.push(':');
			render_key.push_str(fingerprint);
		}
		let images: Vec<_> = images.into_iter().map(|(_, image)| image).collect();
		let model = assets.load_terrain_model(renderer, render_key, || {
			baked_pixels += TerrainRenderData::baked_pixel_count(&item.tile, &images);
			if baked_pixels > MAX_BAKED_PIXELS_PER_LOAD {
				return Err("Scene exceeds the terrain albedo bake budget".into());
			}
			TerrainRenderData::build(
				&item.tile,
				neighbors.map(|item| item.map(|item| item.tile.as_ref())),
				&images,
			)
		})?;
		models.insert(item.entity_key.clone(), model);
	}
	Ok(Some(models))
}

/// A neighbor affects normals only through one row or column of samples.
fn seam_fingerprint(tile: &engine_core::terrain::TerrainTile, side: usize) -> String {
	let mut hash = Sha256::new();
	let coordinates = match side {
		0 => (0, tile.rows, tile.columns - 2, 0),
		1 => (0, tile.rows, 1, 0),
		2 => (tile.columns, 0, 0, tile.rows - 2),
		_ => (tile.columns, 0, 0, 1),
	};
	let (column_count, row_count, x, z) = coordinates;
	for i in 0..column_count.max(row_count) {
		let column = if column_count > 0 { i } else { x };
		let row = if row_count > 0 { i } else { z };
		let height = tile.heights[(row * tile.columns + column) as usize];
		hash.update(height.to_le_bytes());
	}
	format!("{:x}", hash.finalize())
}

fn neighbors<'a>(
	item: &'a PreparedTerrainTile,
	by_grid: &HashMap<(&AssetId, [i32; 2]), &'a PreparedTerrainTile>,
) -> [Option<&'a PreparedTerrainTile>; 4] {
	[[-1, 0], [1, 0], [0, -1], [0, 1]].map(|[dx, dz]| {
		let [x, z] = item.tile.grid;
		by_grid
			.get(&(
				&item.tile.terrain_id,
				[x.checked_add(dx)?, z.checked_add(dz)?],
			))
			.copied()
	})
}

#[derive(Default)]
pub(super) struct SurfaceTextureCache {
	entries: HashMap<AssetId, (String, ImageAsset)>,
	bytes: usize,
}

impl SurfaceTextureCache {
	pub(super) fn load(
		&mut self,
		root: &std::path::Path,
		id: &AssetId,
		read: impl FnOnce(
			&std::path::Path,
			&AssetId,
		) -> Result<
			(
				engine_core::asset_catalog::PersistentAsset,
				bridge::particle_sprite::SpriteImage,
			),
			String,
		>,
	) -> Result<(String, ImageAsset), String> {
		if let Some(layer) = self.entries.get(id) {
			return Ok(layer.clone());
		}
		let (metadata, layer) = read(root, id)?;
		let bytes = layer.rgba8.len();
		let image = ImageAsset::from_rgba8(layer.width, layer.height, layer.rgba8)
			.map_err(|error| error.to_string())?;
		let entry = (metadata.fingerprint, image);
		if self.bytes + bytes > MAX_LAYER_CACHE_BYTES {
			self.entries.clear();
			self.bytes = 0;
		}
		self.bytes += bytes;
		self.entries.insert(id.clone(), entry.clone());
		Ok(entry)
	}
}
