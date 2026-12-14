//! Shared CPU-only prefab loading for authoring, Play and export.

use engine_core::{
	asset_catalog::{AssetCatalog, AssetId, AssetKind, CATALOG_FILE, MAX_CATALOG_BYTES},
	editor::PrefabData,
	linked_prefab::{PrefabDocument, PrefabVariant, VariantApplyError},
	scene_data::validate_model_path,
};
use sha2::{Digest, Sha256};
use std::{collections::HashSet, fs, path::Path};

use crate::asset_io::{contained_file, is_link, read_bounded, verified_bytes};

const MAX_VARIANT_DEPTH: usize = 16;
const MAX_LINEAGE_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug)]
pub struct ResolvedPrefabSource {
	pub source_id: Option<AssetId>,
	pub path: String,
	pub prefab: PrefabData,
	pub file_fingerprint: String,
	pub fingerprint: String,
	pub variant: Option<ResolvedPrefabVariant>,
}

#[derive(Debug, Clone)]
pub struct ResolvedPrefabVariant {
	pub document: PrefabVariant,
	pub base_path: String,
	pub base_fingerprint: String,
	pub inherited: PrefabData,
}

pub fn variant_fingerprint(file_fingerprint: &str, base_fingerprint: &str) -> String {
	let mut hash = Sha256::new();
	hash.update(b"game-engine.prefab-variant-v1\0");
	hash.update(file_fingerprint.as_bytes());
	hash.update(base_fingerprint.as_bytes());
	format!("{:x}", hash.finalize())
}

pub fn load(root: &Path, relative: &str) -> Result<(PrefabData, String), String> {
	let source = load_source(root, relative)?;
	Ok((source.prefab, source.fingerprint))
}

pub fn load_source(root: &Path, relative: &str) -> Result<ResolvedPrefabSource, String> {
	load_source_mode(root, relative, false)
}

/// Open a Prop draft even when the selected variant has a recoverable edit.
/// Only this authoring entry point may return its inherited preview instead.
pub fn load_source_for_authoring(
	root: &Path,
	relative: &str,
) -> Result<ResolvedPrefabSource, String> {
	load_source_mode(root, relative, true)
}

fn load_source_mode(
	root: &Path,
	relative: &str,
	recover_target: bool,
) -> Result<ResolvedPrefabSource, String> {
	validate_prefab_path(relative)?;
	let metadata = fs::symlink_metadata(root).map_err(|error| error.to_string())?;
	if !metadata.is_dir() || is_link(&metadata) {
		return Err("Runtime asset root must be a directory without symbolic links".into());
	}
	let root = root.canonicalize().map_err(|error| error.to_string())?;
	let catalog = match fs::symlink_metadata(root.join(CATALOG_FILE)) {
		Ok(_) => {
			let path = contained_file(&root, CATALOG_FILE)?;
			let bytes = read_bounded(&path, MAX_CATALOG_BYTES)?;
			AssetCatalog::from_json(
				std::str::from_utf8(&bytes).map_err(|error| error.to_string())?,
			)?
		}
		Err(error) if error.kind() == std::io::ErrorKind::NotFound => AssetCatalog::default(),
		Err(error) => return Err(error.to_string()),
	};
	let (path, id) = match catalog.by_path(relative) {
		Some(asset) if asset.kind == AssetKind::Prefab => {
			(asset.path.as_str(), Some(asset.id.clone()))
		}
		Some(_) => return Err("Runtime prefab reference resolves to a non-prefab asset".into()),
		None => (relative, None),
	};
	validate_prefab_path(path)?;
	let bytes = read_bounded(&contained_file(&root, path)?, PrefabData::MAX_JSON_BYTES)?;
	resolve_source_mode(id, path, &bytes, recover_target, |base| {
		read_base(&root, &catalog, base)
	})
}

/// Base assets are addressed by identity, and must match the captured catalog.
pub fn read_base(
	root: &Path,
	catalog: &AssetCatalog,
	id: &AssetId,
) -> Result<(String, Vec<u8>), String> {
	let asset = catalog
		.by_id(id)
		.filter(|asset| asset.kind == AssetKind::Prefab)
		.ok_or_else(|| {
			format!(
				"Prefab variant base {} is missing or is not a Prop",
				id.as_str()
			)
		})?;
	validate_prefab_path(&asset.path)?;
	let bytes = verified_bytes(
		root,
		asset,
		PrefabData::MAX_JSON_BYTES,
		"Prefab variant base",
	)?;
	Ok((asset.path.clone(), bytes))
}

/// Resolve one captured source and its live ancestors. Callers own ancestor
/// reads so the compiler can freeze the same files in its export transaction.
pub fn resolve_source_bytes(
	source_id: Option<AssetId>,
	path: &str,
	bytes: &[u8],
	load_base: impl FnMut(&AssetId) -> Result<(String, Vec<u8>), String>,
) -> Result<ResolvedPrefabSource, String> {
	resolve_source_mode(source_id, path, bytes, false, load_base)
}

fn resolve_source_mode(
	source_id: Option<AssetId>,
	path: &str,
	bytes: &[u8],
	recover_target: bool,
	mut load_base: impl FnMut(&AssetId) -> Result<(String, Vec<u8>), String>,
) -> Result<ResolvedPrefabSource, String> {
	struct Layer {
		owner: Option<AssetId>,
		path: String,
		document: PrefabVariant,
		base_path: String,
		fingerprint: String,
	}
	let mut seen: HashSet<_> = source_id.iter().cloned().collect();
	let mut layers = Vec::new();
	let mut remaining = MAX_LINEAGE_BYTES;
	let mut owner = source_id.clone();
	let mut current_path = path.to_owned();
	let file_fingerprint = digest(bytes);
	let mut fingerprint = file_fingerprint.clone();
	let mut document = parse(bytes, &mut remaining)?;
	let mut prefab = loop {
		let variant = match document {
			PrefabDocument::Prefab(prefab) => break prefab,
			PrefabDocument::Variant(variant) => variant,
		};
		if layers.len() == MAX_VARIANT_DEPTH {
			return Err("Prefab variant inheritance exceeds 16 levels".into());
		}
		if !seen.insert(variant.base_asset_id.clone()) {
			return Err(format!(
				"Cyclic prefab variant inheritance at {}",
				variant.base_asset_id.as_str()
			));
		}
		let (base_path, bytes) = load_base(&variant.base_asset_id)?;
		validate_prefab_path(&base_path)?;
		let next_owner = variant.base_asset_id.clone();
		layers.push(Layer {
			owner,
			path: current_path,
			document: variant,
			base_path: base_path.clone(),
			fingerprint,
		});
		owner = Some(next_owner);
		current_path = base_path;
		fingerprint = digest(&bytes);
		document = parse(&bytes, &mut remaining)?;
	};
	let mut variant = None;
	while let Some(layer) = layers.pop() {
		let resolved = match layer.document.apply_with_diagnostics(&prefab) {
			Ok(resolved) => resolved,
			Err(VariantApplyError::Conflict { .. }) if recover_target && layers.is_empty() => {
				prefab.clone()
			}
			Err(error @ VariantApplyError::Conflict { .. }) if recover_target => {
				return Err(format!(
					"Repair base variant {} before opening {path}: {}",
					layer.path,
					error.into_message()
				));
			}
			Err(error) => {
				return Err(format!(
					"Prefab variant based on {}: {}",
					layer.base_path,
					error.into_message()
				));
			}
		};
		if !resolved.composition.is_empty() {
			resolved.composition.validate(
				layer.owner.as_ref(),
				&resolved.entities,
				&resolved.reference_slots,
			)?;
		}
		let combined = variant_fingerprint(&layer.fingerprint, &fingerprint);
		if layers.is_empty() {
			variant = Some(ResolvedPrefabVariant {
				document: layer.document,
				base_path: layer.base_path,
				base_fingerprint: fingerprint,
				inherited: prefab,
			});
		}
		fingerprint = combined;
		prefab = resolved;
	}
	Ok(ResolvedPrefabSource {
		source_id,
		path: path.into(),
		prefab,
		file_fingerprint,
		fingerprint,
		variant,
	})
}

fn parse(bytes: &[u8], remaining: &mut usize) -> Result<PrefabDocument, String> {
	*remaining = remaining
		.checked_sub(bytes.len())
		.ok_or("Prefab variant sources exceed their 64 MiB aggregate budget")?;
	PrefabDocument::from_json(std::str::from_utf8(bytes).map_err(|error| error.to_string())?)
}

fn digest(bytes: &[u8]) -> String {
	format!("{:x}", Sha256::digest(bytes))
}

fn validate_prefab_path(relative: &str) -> Result<(), String> {
	validate_model_path(relative)?;
	if !relative.to_ascii_lowercase().ends_with(".json") {
		return Err("Runtime prefab paths must use .json".into());
	}
	Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/runtime_prefab.rs"]
mod tests;
