//! Review and publish a bounded pack of new, self-contained static models.

use std::collections::HashMap;
use std::io::ErrorKind;

use engine_core::project::validate_static_glb_import_settings;
use serde::{Deserialize, Serialize};

use super::{
	AssetCatalog, AssetId, AssetKind, MAX_SOURCE, Path, PathBuf, PersistentAsset,
	PreparedAssetRevisions, asset_path, fingerprint, fs, mesh_source::embedded_glb_signatures,
	read_bounded,
};

pub const MAX_STATIC_GLB_PACK_FILES: usize = 16;
const MAX_PACK_BYTES: usize = 128 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StaticGlbPackPreset {
	pub destination_folder: String,
	pub name_prefix: String,
}

#[derive(Serialize)]
pub struct StaticGlbPackRow {
	pub source_name: String,
	pub destination_path: String,
	pub bytes: Option<u64>,
	pub mesh_count: Option<usize>,
	pub error: Option<String>,
}

pub struct StaticGlbPackReview {
	pub files: Vec<StaticGlbPackRow>,
	pub plan: Option<ReviewedStaticGlbPack>,
}

struct ReviewedModel {
	source: PathBuf,
	asset: PersistentAsset,
}

/// A review retains identities and fingerprints, with no staged payload or file writes.
pub struct ReviewedStaticGlbPack {
	root: PathBuf,
	catalog_fingerprint: Option<String>,
	models: Vec<ReviewedModel>,
}

impl ReviewedStaticGlbPack {
	/// Capture exact reviewed source bytes before holding the workspace lock.
	pub fn prepare(self) -> Result<PreparedAssetRevisions, String> {
		let mut prepared = PreparedAssetRevisions::new(&self.root)?;
		if prepared.root() != self.root.as_path()
			|| prepared.catalog_fingerprint() != self.catalog_fingerprint
		{
			return Err("The asset catalog changed after review. Review the pack again.".into());
		}
		let mut remaining = MAX_PACK_BYTES;
		for ReviewedModel { source, asset } in self.models {
			let bytes = (|| {
				check_destination(&self.root, prepared.catalog(), &asset.path)?;
				let bytes = read_source(&source, remaining)?;
				if bytes.len() as u64 != asset.bytes || fingerprint(&bytes) != asset.fingerprint {
					return Err("The source changed after review. Review the pack again.".into());
				}
				Ok(bytes)
			})()
			.map_err(|error: String| format!("{}: {error}", asset.path))?;
			remaining -= bytes.len();
			prepared.push(asset, bytes);
		}
		Ok(prepared)
	}
}

pub fn review_static_glb_pack(
	asset_root: &Path,
	sources: &[PathBuf],
	preset: &StaticGlbPackPreset,
) -> Result<StaticGlbPackReview, String> {
	if !(1..=MAX_STATIC_GLB_PACK_FILES).contains(&sources.len()) {
		return Err(format!(
			"Choose 1–{MAX_STATIC_GLB_PACK_FILES} static GLB files"
		));
	}
	validate_static_glb_import_settings(&preset.destination_folder, &preset.name_prefix)?;
	let initial = PreparedAssetRevisions::new(asset_root)?;
	let root = initial.root();
	let mut catalog = initial.catalog().clone();
	let mut destination_counts = HashMap::new();
	let mut files: Vec<_> = sources
		.iter()
		.map(|source| {
			let name = source
				.file_name()
				.and_then(|name| name.to_str())
				.unwrap_or_default();
			let destination = preset.destination(name);
			*destination_counts
				.entry(destination.to_lowercase())
				.or_insert(0) += 1;
			StaticGlbPackRow {
				source_name: name.into(),
				destination_path: destination,
				bytes: None,
				mesh_count: None,
				error: None,
			}
		})
		.collect();
	let mut models = Vec::with_capacity(sources.len());
	let mut remaining = MAX_PACK_BYTES;
	for (source, row) in sources.iter().zip(files.iter_mut()) {
		let result: Result<PersistentAsset, String> = (|| {
			if !source
				.extension()
				.is_some_and(|ext| ext.eq_ignore_ascii_case("glb"))
			{
				return Err("Choose a .glb source file".into());
			}
			if destination_counts[&row.destination_path.to_lowercase()] > 1 {
				return Err("More than one selected file uses this destination".into());
			}
			check_destination(root, &catalog, &row.destination_path)?;
			let bytes = read_source(source, remaining)?;
			row.bytes = Some(bytes.len() as u64);
			remaining -= bytes.len();
			let meshes = embedded_glb_signatures(&bytes, true)?;
			row.mesh_count = Some(meshes.len());
			let asset = PersistentAsset {
				id: AssetId::generate(),
				path: row.destination_path.clone(),
				kind: AssetKind::Model,
				dependencies: Vec::new(),
				aliases: Vec::new(),
				meshes,
				source_path: source.to_str().map(str::to_owned),
				revision: 1,
				fingerprint: fingerprint(&bytes),
				bytes: bytes.len() as u64,
			};
			asset.validate()?;
			Ok(asset)
		})();
		match result {
			Ok(asset) => {
				catalog.assets.push(asset.clone());
				models.push(ReviewedModel {
					source: source.clone(),
					asset,
				});
			}
			Err(error) => row.error = Some(error),
		}
	}
	let plan = if models.len() == files.len() {
		catalog.to_json()?;
		Some(ReviewedStaticGlbPack {
			root: root.to_owned(),
			catalog_fingerprint: initial.catalog_fingerprint(),
			models,
		})
	} else {
		None
	};
	Ok(StaticGlbPackReview { files, plan })
}

impl StaticGlbPackPreset {
	fn destination(&self, name: &str) -> String {
		if self.destination_folder.is_empty() {
			format!("{}{name}", self.name_prefix)
		} else {
			format!("{}/{}{name}", self.destination_folder, self.name_prefix)
		}
	}
}

pub(super) fn read_source(source: &Path, remaining: usize) -> Result<Vec<u8>, String> {
	// Keep the picker-supplied parent as the authority. Resolving it again would
	// silently grant access to a different directory after a redirect.
	let Some(parent) = source.parent().filter(|path| path.is_absolute()) else {
		return Err("Choose an absolute GLB source path".into());
	};
	let name = source.file_name().ok_or("Choose a GLB file")?;
	let (actual, file) = crate::scene_io::paths::open_confined_scene(parent, Path::new(name))
		.map_err(|error| format!("Choose the GLB source again. {error}"))?;
	if actual != source {
		return Err("The selected source must remain at its original path".into());
	}
	let metadata = file.metadata().map_err(|error| error.to_string())?;
	if metadata.len() > MAX_SOURCE as u64 {
		return Err("This GLB exceeds 64 MiB".into());
	}
	if metadata.len() > remaining as u64 {
		return Err("The file pack exceeds the 128 MiB source budget".into());
	}
	read_bounded(file, MAX_SOURCE.min(remaining))
}

fn check_destination(root: &Path, catalog: &AssetCatalog, destination: &str) -> Result<(), String> {
	if catalog.by_path(destination).is_some() {
		return Err("Destination is reserved by an asset or historical alias".into());
	}
	let target = asset_path(root, destination, false)?;
	match fs::symlink_metadata(target) {
		Ok(_) => Err("Asset destination already exists".into()),
		Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
		Err(error) => Err(error.to_string()),
	}
}
