//! Stage immutable terrain tiles and their derived drainage data.

use bridge::{
	drainage_asset::validate_source_assets,
	terrain_asset::{MAX_SCENE_TILE_BYTES, read_layer_revision, validate_layer_assets},
};
use engine_core::{
	asset_catalog::{MAX_CATALOG_ASSETS, PersistentAsset},
	terrain::{DrainageAsset, TerrainTile},
};

use super::{AssetKind, HashSet, Path, PreparedAssetRevisions};

pub type PreparedTerrainRevisions = PreparedAssetRevisions;

impl PreparedAssetRevisions {
	/// Stage derived data against the combined existing and pending tile revisions.
	pub fn append_drainage(&mut self, drainage: &DrainageAsset) -> Result<PersistentAsset, String> {
		let bytes = drainage.to_bytes()?;
		let dependencies = drainage
			.sources
			.iter()
			.map(|source| source.asset_id.clone())
			.collect();
		let entry = self.record(AssetKind::TerrainDrainage, dependencies, &bytes)?;
		validate_source_assets(self.catalog(), &entry, drainage)?;
		self.push_validated(entry.clone(), bytes)?;
		Ok(entry)
	}
}

/// Freeze tile bytes and allocate identities without changing the project on disk.
pub fn prepare_terrain_revisions(
	asset_root: &Path,
	tiles: &[TerrainTile],
) -> Result<PreparedTerrainRevisions, String> {
	let mut prepared = PreparedAssetRevisions::new(asset_root)?;
	if tiles.is_empty() || tiles.len() > MAX_CATALOG_ASSETS - prepared.catalog().assets.len() {
		return Err("Terrain revision batch must contain tiles that fit in the catalog".into());
	}
	let mut layer_ids = HashSet::new();
	let mut scene_bytes = 0u64;
	for tile in tiles {
		let bytes = tile.to_bytes()?;
		scene_bytes += bytes.len() as u64;
		if scene_bytes > MAX_SCENE_TILE_BYTES {
			return Err("Terrain revision batch exceeds 128 MiB".into());
		}
		let entry = prepared.record(AssetKind::TerrainTile, tile.layers.clone(), &bytes)?;
		validate_layer_assets(prepared.catalog(), &entry, tile)?;
		layer_ids.extend(tile.layers.iter());
		prepared.push(entry, bytes);
	}
	for id in layer_ids {
		let asset = prepared
			.catalog()
			.by_id(id)
			.ok_or("Terrain layer identity is unavailable")?;
		read_layer_revision(prepared.root(), asset)?;
	}
	prepared.catalog().to_json()?;
	Ok(prepared)
}

/// Freeze a drainage revision when its tiles have no pending changes.
pub fn prepare_drainage_revision(
	asset_root: &Path,
	drainage: &DrainageAsset,
) -> Result<PreparedAssetRevisions, String> {
	let mut prepared = PreparedAssetRevisions::new(asset_root)?;
	prepared.append_drainage(drainage)?;
	Ok(prepared)
}

#[cfg(test)]
#[path = "../../../tests/unit/assets/terrain_revisions.rs"]
mod tests;
