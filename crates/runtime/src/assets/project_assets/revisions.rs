//! Shared publication for append-only, fingerprinted asset revisions.

use engine_core::{
	biome::BIOME_RULE_SUFFIX,
	probe_grid::PROBE_GRID_SUFFIX,
	terrain::{DRAINAGE_ASSET_SUFFIX, TERRAIN_TILE_SUFFIX},
	water::WATER_RECIPE_SUFFIX,
};

use super::{
	AssetCatalog, AssetId, AssetKind, CATALOG_FILE, Path, PathBuf, PersistentAsset, asset_path,
	catalog_bytes, fingerprint, fs, install_new, root, unique, write_new,
};

struct PreparedRevision {
	asset: PersistentAsset,
	bytes: Vec<u8>,
}

pub struct PreparedAssetRevisions {
	root: PathBuf,
	original_catalog: Option<Vec<u8>>,
	catalog: AssetCatalog,
	revisions: Vec<PreparedRevision>,
}

impl PreparedAssetRevisions {
	pub(super) fn staged_files(&self) -> impl Iterator<Item=(&PersistentAsset, &[u8])> {
		self.revisions.iter().map(|r| (&r.asset,r.bytes.as_slice()))
	}

	/// Entries are in input order and may be used to validate the prospective scene.
	pub fn entries(&self) -> impl ExactSizeIterator<Item = &PersistentAsset> {
		self.revisions.iter().map(|revision| &revision.asset)
	}

	/// The editor holds its workspace lock across publication and the scene edit.
	pub fn publish(self) -> Result<Vec<PersistentAsset>, String> {
		self.publish_with(install_new, |source, destination| {
			fs::rename(source, destination).map_err(|error| error.to_string())
		})
	}

	pub(super) fn new(asset_root: &Path) -> Result<Self, String> {
		let root = root(asset_root)?;
		let original_catalog = catalog_bytes(&root)?;
		let catalog = match &original_catalog {
			Some(bytes) => AssetCatalog::from_json(
				std::str::from_utf8(bytes).map_err(|error| error.to_string())?,
			)?,
			None => AssetCatalog::default(),
		};
		Ok(Self {
			root,
			original_catalog,
			catalog,
			revisions: Vec::new(),
		})
	}

	pub(super) fn root(&self) -> &Path {
		&self.root
	}

	pub(super) fn catalog(&self) -> &AssetCatalog {
		&self.catalog
	}

	pub(super) fn catalog_fingerprint(&self) -> Option<String> {
		self.original_catalog.as_deref().map(fingerprint)
	}

	pub(super) fn record(
		&self,
		kind: AssetKind,
		dependencies: Vec<AssetId>,
		bytes: &[u8],
	) -> Result<PersistentAsset, String> {
		let (prefix, suffix) = match kind {
			AssetKind::BiomeRule => ("biome", BIOME_RULE_SUFFIX),
			AssetKind::ProbeGrid => ("probes", PROBE_GRID_SUFFIX),
			AssetKind::TerrainTile => ("terrain", TERRAIN_TILE_SUFFIX),
			AssetKind::TerrainDrainage => ("drainage", DRAINAGE_ASSET_SUFFIX),
			AssetKind::WaterRecipe => ("water", WATER_RECIPE_SUFFIX),
			_ => return Err("Expected an immutable revision asset kind".into()),
		};
		let id = AssetId::generate();
		let path = format!("{prefix}-{}{suffix}", id.as_str());
		if asset_path(&self.root, &path, false)?.exists() || self.catalog.by_path(&path).is_some() {
			return Err("Asset revision destination is already reserved".into());
		}
		Ok(PersistentAsset {
			id,
			path,
			kind,
			dependencies,
			aliases: Vec::new(),
			meshes: Vec::new(),
			source_path: None,
			revision: 1,
			fingerprint: fingerprint(bytes),
			bytes: bytes.len() as u64,
		})
	}

	pub(super) fn push(&mut self, asset: PersistentAsset, bytes: Vec<u8>) {
		self.catalog.assets.push(asset.clone());
		self.revisions.push(PreparedRevision { asset, bytes });
	}

	pub(super) fn push_validated(
		&mut self,
		asset: PersistentAsset,
		bytes: Vec<u8>,
	) -> Result<(), String> {
		self.catalog.replace(asset.clone())?;
		self.revisions.push(PreparedRevision { asset, bytes });
		Ok(())
	}

	pub(super) fn publish_with(
		self,
		mut install: impl FnMut(&Path, &Path) -> Result<(), String>,
		replace_catalog: impl FnOnce(&Path, &Path) -> Result<(), String>,
	) -> Result<Vec<PersistentAsset>, String> {
		let _publication = super::catalog_lock::lock_catalog(&self.root)?;
		self.check_current_catalog()?;
		let catalog = self.catalog.to_json()?;
		let catalog_path = self.root.join(CATALOG_FILE);
		let catalog_candidate = unique(&self.root, "revision-catalog.tmp");
		let mut installed = Vec::new();
		write_new(&catalog_candidate, catalog.as_bytes())?;
		let result = (|| {
			for revision in &self.revisions {
				let destination = asset_path(&self.root, &revision.asset.path, false)?;
				let candidate = unique(&self.root, "revision-candidate.tmp");
				write_new(&candidate, &revision.bytes)?;
				let result = install(&candidate, &destination);
				let _ = fs::remove_file(&candidate);
				result?;
				installed.push(destination);
			}
			self.check_current_catalog()?;
			// Both names are siblings. Readers retain a complete catalog if the
			// process ends between installing asset files and this atomic swap.
			if self.original_catalog.is_some() {
				replace_catalog(&catalog_candidate, &catalog_path)
			} else {
				install(&catalog_candidate, &catalog_path)
			}
		})();
		let _ = fs::remove_file(&catalog_candidate);
		if let Err(error) = result {
			let failures = installed
				.into_iter()
				.rev()
				.filter_map(|path| {
					fs::remove_file(&path).err().map(|remove_error| {
						format!("{} could not be removed ({remove_error})", path.display())
					})
				})
				.collect::<Vec<_>>();
			return Err(if failures.is_empty() {
				error
			} else {
				format!(
					"{error}. Asset revision rollback requires recovery: {}",
					failures.join(". ")
				)
			});
		}
		Ok(self
			.revisions
			.into_iter()
			.map(|revision| revision.asset)
			.collect())
	}

	fn check_current_catalog(&self) -> Result<(), String> {
		if root(&self.root)? != self.root || catalog_bytes(&self.root)? != self.original_catalog {
			return Err("Asset root or catalog changed while preparing revisions".into());
		}
		Ok(())
	}
}
