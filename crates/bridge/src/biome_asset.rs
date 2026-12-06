//! Resolve immutable biome rules, palette meshes, and current drainage inputs.

use std::{
	collections::{HashMap, HashSet},
	fs,
	io::Read,
	path::Path,
	sync::Arc,
};

use engine_core::{
	asset_catalog::{AssetCatalog, AssetId, AssetKind, MeshSubassetId, PersistentAsset},
	asset_registry::AssetRef,
	biome::{BiomeAssignment, BiomeMoisture, BiomeRule, MAX_BIOME_RULE_BYTES},
	terrain::{DrainageAsset, DrainageSource},
};
use sha2::{Digest, Sha256};

use crate::{
	asset_io::{contained_file, is_link, verified_bytes},
	drainage_asset,
	input_actions::{canonical_root, read_catalog},
	terrain_asset::PreparedTerrainTile,
};

const MAX_MODEL_SOURCE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_MODEL_JSON_BYTES: u32 = 4 * 1024 * 1024;

#[derive(serde::Deserialize)]
struct ModelSources {
	#[serde(default)]
	buffers: Vec<ModelSource>,
	#[serde(default)]
	images: Vec<ModelSource>,
}

#[derive(serde::Deserialize)]
struct ModelSource {
	uri: Option<String>,
}

/// An exact model receipt in the rule's original palette order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BiomePaletteBinding {
	pub model_id: AssetId,
	pub mesh_id: MeshSubassetId,
	pub path: String,
	pub mesh_index: usize,
	pub revision: u64,
	pub fingerprint: String,
	pub geometry_fingerprint: String,
	pub bytes: u64,
}

impl BiomePaletteBinding {
	pub fn reference(&self) -> AssetRef {
		AssetRef {
			path: self.path.clone(),
			asset_id: Some(self.model_id.clone()),
			mesh_index: Some(self.mesh_index),
			mesh_id: Some(self.mesh_id.clone()),
		}
	}
}

#[derive(Debug, Clone, PartialEq)]
pub struct PreparedBiomeRule {
	pub asset: PersistentAsset,
	pub rule: BiomeRule,
	pub palette: Vec<BiomePaletteBinding>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PreparedBiomeDrainage {
	pub asset: PersistentAsset,
	pub drainage: Arc<DrainageAsset>,
	pub sources: Vec<DrainageSource>,
	pub origin_xz: [f32; 2],
}

impl PreparedBiomeDrainage {
	pub fn moisture(&self) -> Result<BiomeMoisture<'_>, String> {
		BiomeMoisture::new(
			&self.drainage,
			&self.drainage.layout,
			&self.sources,
			self.origin_xz,
		)
	}
}

#[derive(Debug, Clone, PartialEq)]
pub struct PreparedBiomeAssignment {
	pub rule: PreparedBiomeRule,
	pub drainage: Option<PreparedBiomeDrainage>,
}

/// Capture a bounded biome rule with the exact bytes selected by its ledger entry.
pub fn read(root: &Path, asset: &PersistentAsset) -> Result<(Vec<u8>, BiomeRule), String> {
	read_entry(&canonical_root(root)?, asset)
}

/// Resolve the immutable rule and verify every unique palette model source.
pub fn load_project(root: &Path, id: &AssetId) -> Result<PreparedBiomeRule, String> {
	let root = canonical_root(root)?;
	let catalog = read_catalog(&root)?;
	load_canonical(&root, &catalog, id)
}

/// Verify the rule and palette against the same snapshot used by placement.
pub fn load_from_catalog(
	root: &Path,
	catalog: &AssetCatalog,
	id: &AssetId,
) -> Result<PreparedBiomeRule, String> {
	load_canonical(&canonical_root(root)?, catalog, id)
}

fn load_canonical(
	root: &Path,
	catalog: &AssetCatalog,
	id: &AssetId,
) -> Result<PreparedBiomeRule, String> {
	let asset = catalog
		.by_id(id)
		.filter(|asset| asset.kind == AssetKind::BiomeRule)
		.ok_or_else(|| format!("Missing Biome Rule revision {}", id.as_str()))?;
	let (_, rule) = read_entry(root, asset)?;
	let palette = validate_palette_assets(catalog, asset, &rule)?;
	verify_palette_files_in_root(root, &palette)?;
	Ok(PreparedBiomeRule {
		asset: asset.clone(),
		rule,
		palette,
	})
}

/// Model dependencies are unique and sorted independently of weighted palette order.
pub fn palette_dependencies(rule: &BiomeRule) -> Vec<AssetId> {
	let mut dependencies: Vec<_> = rule.palette.iter().map(|item| item.model.clone()).collect();
	dependencies.sort_unstable();
	dependencies.dedup();
	dependencies
}

/// Match the model dependency list and resolve each stable mesh subasset.
pub fn validate_palette_assets(
	catalog: &AssetCatalog,
	asset: &PersistentAsset,
	rule: &BiomeRule,
) -> Result<Vec<BiomePaletteBinding>, String> {
	if asset.kind != AssetKind::BiomeRule || asset.id == rule.rule_id {
		return Err(
			"A Biome Rule needs a revision identity distinct from its stable rule ID".into(),
		);
	}
	if asset.dependencies != palette_dependencies(rule) {
		return Err("Biome palette models differ from its catalog dependencies".into());
	}
	rule.palette
		.iter()
		.map(|item| {
			let model = catalog
				.by_id(&item.model)
				.filter(|asset| asset.kind == AssetKind::Model)
				.ok_or_else(|| {
					format!(
						"Biome palette requires a registered Model asset {}",
						item.model.as_str()
					)
				})?;
			let mesh = model.mesh_by_id(&item.mesh).ok_or_else(|| {
				format!(
					"Model {:?} has no biome mesh {}",
					model.path,
					item.mesh.as_str()
				)
			})?;
			let identity = mesh
				.identity
				.as_ref()
				.ok_or("A biome mesh needs stable source evidence")?;
			Ok(BiomePaletteBinding {
				model_id: model.id.clone(),
				mesh_id: item.mesh.clone(),
				path: model.path.clone(),
				mesh_index: mesh.index,
				revision: model.revision,
				fingerprint: model.fingerprint.clone(),
				geometry_fingerprint: identity.geometry_sha256.clone(),
				bytes: model.bytes,
			})
		})
		.collect()
}

/// Hash each top-level Model source once without retaining model payloads.
pub fn verify_palette_files(root: &Path, palette: &[BiomePaletteBinding]) -> Result<(), String> {
	verify_palette_files_in_root(&canonical_root(root)?, palette)
}

/// Bind pinned drainage to the currently authored tiles in its own rectangle.
pub fn prepare_current_drainage(
	root: &Path,
	id: &AssetId,
	tiles: &[PreparedTerrainTile],
) -> Result<PreparedBiomeDrainage, String> {
	let root = canonical_root(root)?;
	let catalog = read_catalog(&root)?;
	bind_drainage(drainage_asset::load_in_catalog(&root, &catalog, id)?, tiles)
}

/// Bind drainage and its ledger sources using the same authoring snapshot as its tiles.
pub fn prepare_drainage_from_catalog(
	root: &Path,
	catalog: &AssetCatalog,
	id: &AssetId,
	tiles: &[PreparedTerrainTile],
) -> Result<PreparedBiomeDrainage, String> {
	bind_drainage(
		drainage_asset::load_in_catalog(&canonical_root(root)?, catalog, id)?,
		tiles,
	)
}

fn bind_drainage(
	(asset, drainage): (PersistentAsset, DrainageAsset),
	tiles: &[PreparedTerrainTile],
) -> Result<PreparedBiomeDrainage, String> {
	let layout = &drainage.layout;
	let stale = || "Biome moisture requires drainage from the current terrain revisions".to_owned();
	let by_grid: HashMap<_, _> = tiles
		.iter()
		.filter(|tile| tile.tile.terrain_id == layout.terrain_id)
		.map(|tile| (tile.tile.grid, tile))
		.collect();
	let minimum = by_grid.get(&layout.minimum_tile_grid).ok_or_else(stale)?;
	let origin_xz = [minimum.position[0], minimum.position[2]];
	let width = layout.tile_counts[0] as usize;
	let mut sources = Vec::with_capacity(drainage.sources.len());
	for (index, expected) in drainage.sources.iter().enumerate() {
		let offset = [(index % width) as i32, (index / width) as i32];
		let grid = [
			layout.minimum_tile_grid[0]
				.checked_add(offset[0])
				.ok_or_else(stale)?,
			layout.minimum_tile_grid[1]
				.checked_add(offset[1])
				.ok_or_else(stale)?,
		];
		let record = by_grid.get(&grid).ok_or_else(stale)?;
		let tile = &record.tile;
		if [tile.columns, tile.rows] != layout.tile_samples || tile.cell_size != layout.cell_size {
			return Err(stale());
		}
		let source = DrainageSource::new(record.asset.id.clone(), &record.asset.fingerprint)?;
		if &source != expected {
			return Err(stale());
		}
		sources.push(source);
	}
	let prepared = PreparedBiomeDrainage {
		asset,
		drainage: Arc::new(drainage),
		sources,
		origin_xz,
	};
	prepared.moisture()?;
	Ok(prepared)
}

/// Validate stable rule ownership and resolve fresh moisture when the rule uses it.
pub fn prepare_assignment(
	root: &Path,
	assignment: &BiomeAssignment,
	tiles: &[PreparedTerrainTile],
) -> Result<PreparedBiomeAssignment, String> {
	assignment.validate()?;
	let rule = load_project(root, &assignment.rule_revision)?;
	if rule.rule.rule_id != assignment.rule_id {
		return Err("Biome assignment points to a revision of another rule".into());
	}
	if rule.rule.moisture.is_some() != assignment.drainage.is_some() {
		return Err(
			"Biome assignment drainage does not match its rule's moisture requirement".into(),
		);
	}
	let drainage = if rule.rule.moisture.is_some() {
		let id = assignment
			.drainage
			.as_ref()
			.ok_or("Biome moisture requires derived drainage")?;
		Some(prepare_current_drainage(root, id, tiles)?)
	} else {
		None
	};
	Ok(PreparedBiomeAssignment { rule, drainage })
}

fn read_entry(root: &Path, asset: &PersistentAsset) -> Result<(Vec<u8>, BiomeRule), String> {
	asset.validate()?;
	if asset.kind != AssetKind::BiomeRule {
		return Err("Expected a Biome Rule asset".into());
	}
	let bytes = verified_bytes(root, asset, MAX_BIOME_RULE_BYTES, "Biome Rule")?;
	let rule = BiomeRule::from_json(&bytes).map_err(|error| format!("{}: {error}", asset.path))?;
	Ok((bytes, rule))
}

fn verify_palette_files_in_root(
	root: &Path,
	palette: &[BiomePaletteBinding],
) -> Result<(), String> {
	let mut seen = HashSet::with_capacity(palette.len());
	let mut buffer = [0u8; 64 * 1024];
	for binding in palette {
		if !seen.insert(&binding.model_id) {
			continue;
		}
		if binding.bytes > MAX_MODEL_SOURCE_BYTES {
			return Err("Biome palette model exceeds 64 MiB".into());
		}
		let path = contained_file(root, &binding.path)?;
		let error = |error: std::io::Error| format!("Biome Model {:?}: {error}", binding.path);
		let before = fs::symlink_metadata(&path).map_err(error)?;
		if is_link(&before) || !before.is_file() || before.len() != binding.bytes {
			return Err(format!(
				"Biome Model {:?} changed outside its catalog revision",
				binding.path
			));
		}
		let file = fs::File::open(path).map_err(error)?;
		let metadata = file.metadata().map_err(error)?;
		if is_link(&metadata) || !metadata.is_file() || metadata.len() != binding.bytes {
			return Err(format!(
				"Biome Model {:?} changed outside its catalog revision",
				binding.path
			));
		}
		let mut source = file.take(binding.bytes + 1);
		let mut digest = Sha256::new();
		let mut header = [0; 20];
		source.read_exact(&mut header).map_err(error)?;
		let word = |offset| u32::from_le_bytes(std::array::from_fn(|index| header[offset + index]));
		let json_len = word(12);
		if &header[..4] != b"glTF"
			|| word(4) != 2
			|| u64::from(word(8)) != binding.bytes
			|| &header[16..20] != b"JSON"
			|| json_len > MAX_MODEL_JSON_BYTES
			|| u64::from(json_len) + 20 > binding.bytes
		{
			return Err(format!(
				"Biome Model {:?} requires a self-contained GLB with JSON up to 4 MiB",
				binding.path
			));
		}
		let mut json = vec![0; json_len as usize];
		source.read_exact(&mut json).map_err(error)?;
		let metadata: ModelSources = serde_json::from_slice(&json)
			.map_err(|error| format!("Biome Model {:?}: {error}", binding.path))?;
		if metadata
			.buffers
			.iter()
			.chain(&metadata.images)
			.any(|entry| {
				entry
					.uri
					.as_ref()
					.is_some_and(|uri| !uri.starts_with("data:"))
			}) {
			return Err(format!(
				"Biome Model {:?} must embed its buffers and images",
				binding.path
			));
		}
		digest.update(header);
		digest.update(json);
		loop {
			let bytes = source.read(&mut buffer).map_err(error)?;
			if bytes == 0 {
				break;
			}
			digest.update(&buffer[..bytes]);
		}
		if source.limit() != 1 || format!("{:x}", digest.finalize()) != binding.fingerprint {
			return Err(format!(
				"Biome Model {:?} changed outside its catalog revision",
				binding.path
			));
		}
	}
	Ok(())
}
