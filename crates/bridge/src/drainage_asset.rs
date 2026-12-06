//! Read a bounded derived drainage field and verify its exact source revisions.

use std::{collections::HashMap, path::Path};

use engine_core::{
	asset_catalog::{AssetCatalog, AssetId, AssetKind, PersistentAsset},
	terrain::{DrainageAsset, DrainageSource, MAX_DRAINAGE_ASSET_BYTES},
};

use crate::{
	asset_io::verified_bytes,
	input_actions::{canonical_root, read_catalog},
};

/// Read the exact artifact named by a captured catalog record.
pub fn read(root: &Path, asset: &PersistentAsset) -> Result<(Vec<u8>, DrainageAsset), String> {
	read_entry(&canonical_root(root)?, asset)
}

/// Load derived data for inspection. Call `DrainageAsset::matches_source` with
/// the current tile layout and fingerprints before consuming it as moisture.
pub fn load_project(root: &Path, id: &AssetId) -> Result<(PersistentAsset, DrainageAsset), String> {
	let root = canonical_root(root)?;
	let catalog = read_catalog(&root)?;
	load_in_catalog(&root, &catalog, id)
}

pub(crate) fn load_in_catalog(
	root: &Path,
	catalog: &AssetCatalog,
	id: &AssetId,
) -> Result<(PersistentAsset, DrainageAsset), String> {
	let asset = catalog
		.by_id(id)
		.filter(|asset| asset.kind == AssetKind::TerrainDrainage)
		.ok_or_else(|| format!("Missing derived drainage asset {}", id.as_str()))?;
	let (_, drainage) = read_entry(root, asset)?;
	validate_source_assets(catalog, asset, &drainage)?;
	Ok((asset.clone(), drainage))
}

/// Match the ordered source IDs in the binary record and their ledger digests.
pub fn validate_source_assets(
	catalog: &AssetCatalog,
	asset: &PersistentAsset,
	drainage: &DrainageAsset,
) -> Result<(), String> {
	if asset.kind != AssetKind::TerrainDrainage
		|| asset.dependencies.len() != drainage.sources.len()
		|| asset
			.dependencies
			.iter()
			.zip(&drainage.sources)
			.any(|(id, source)| id != &source.asset_id)
	{
		return Err("Derived drainage sources differ from its catalog dependencies".into());
	}
	let entries: HashMap<_, _> = catalog
		.assets
		.iter()
		.map(|record| (&record.id, record))
		.collect();
	for source in &drainage.sources {
		let record = entries
			.get(&source.asset_id)
			.filter(|record| record.kind == AssetKind::TerrainTile)
			.ok_or("Derived drainage requires registered Terrain Tile revisions")?;
		if DrainageSource::new(record.id.clone(), &record.fingerprint)? != *source {
			return Err(format!(
				"Derived drainage fingerprint differs for Terrain Tile {}",
				record.id.as_str()
			));
		}
	}
	Ok(())
}

fn read_entry(root: &Path, asset: &PersistentAsset) -> Result<(Vec<u8>, DrainageAsset), String> {
	asset.validate()?;
	if asset.kind != AssetKind::TerrainDrainage {
		return Err("Expected a derived drainage asset".into());
	}
	let bytes = verified_bytes(root, asset, MAX_DRAINAGE_ASSET_BYTES, "Derived drainage")?;
	let drainage =
		DrainageAsset::from_bytes(&bytes).map_err(|error| format!("{}: {error}", asset.path))?;
	Ok((bytes, drainage))
}
