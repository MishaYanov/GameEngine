//! One append-only transaction for World Builder meshes, layers, trails and terrain.
use super::*;
use bridge::terrain_asset::{MAX_SCENE_TILE_BYTES, read_layer_revision, validate_layer_assets};
use engine_core::{editor::trail::read_trail_recipe, terrain::TerrainTile};

pub struct WorldAssets {
	staged: PreparedAssetRevisions,
	dependencies: Vec<PersistentAsset>,
	tile_bytes: u64,
}

impl WorldAssets {
	pub fn new(root: &Path) -> Result<Self, String> {
		Ok(Self {
			staged: PreparedAssetRevisions::new(root)?,
			dependencies: vec![],
			tile_bytes: 0,
		})
	}

	pub fn catalog(&self) -> &AssetCatalog {
		self.staged.catalog()
	}

	pub fn check(&self) -> Result<(), String> {
		if catalog_bytes(self.staged.root())?
			.as_deref()
			.map(fingerprint)
			!= self.staged.catalog_fingerprint()
		{
			return Err("Asset catalog changed. Preview the world again.".into());
		}
		for asset in &self.dependencies {
			self.verify(asset)?;
		}
		Ok(())
	}

	fn verify(&self, asset: &PersistentAsset) -> Result<(), String> {
		let path = asset_path(self.staged.root(), &asset.path, true)?;
		let bytes = read(&path, MAX_SOURCE)?;
		if bytes.len() as u64 != asset.bytes || fingerprint(&bytes) != asset.fingerprint {
			return Err(format!(
				"World dependency {} changed. Reimport and preview again.",
				asset.path
			));
		}
		Ok(())
	}

	/// Record every external input, including textures of selected models.
	pub fn require(&mut self, id: &AssetId) -> Result<PersistentAsset, String> {
		let asset = self
			.catalog()
			.by_id(id)
			.ok_or_else(|| format!("Reconnect missing asset {}", id.as_str()))?
			.clone();
		if !self.staged.entries().any(|e| e.id == asset.id)
			&& !self.dependencies.iter().any(|e| e.id == asset.id)
		{
			self.verify(&asset)?;
			self.dependencies.push(asset.clone());
			for dep in &asset.dependencies {
				self.require(dep)?;
			}
		}
		Ok(asset)
	}

	pub fn layer(&mut self, id: &AssetId) -> Result<PersistentAsset, String> {
		let asset = self.require(id)?;
		read_layer_revision(self.staged.root(), &asset)?;
		Ok(asset)
	}

	pub fn model(&mut self, bytes: Vec<u8>, trail: bool) -> Result<PersistentAsset, String> {
		if bytes.len() > MAX_SOURCE {
			return Err("World model exceeds 64 MiB".into());
		}
		let path = if trail {
			read_trail_recipe(&bytes)?;
			format!("models/authored-trails/{}.glb", fingerprint(&bytes))
		} else {
			format!("world-{}.glb", fingerprint(&bytes))
		};
		self.embed(path, AssetKind::Model, bytes)
	}

	pub fn texture(&mut self, bytes: Vec<u8>) -> Result<PersistentAsset, String> {
		bridge::particle_sprite::decode(&bytes).map_err(|e| e.to_string())?;
		self.embed(
			format!("world-{}.png", fingerprint(&bytes)),
			AssetKind::Texture,
			bytes,
		)
	}

	fn embed(
		&mut self,
		path: String,
		kind: AssetKind,
		bytes: Vec<u8>,
	) -> Result<PersistentAsset, String> {
		let digest = fingerprint(&bytes);
		if let Some(found) = self.catalog().by_path(&path) {
			if found.kind != kind || found.fingerprint != digest || !found.dependencies.is_empty() {
				return Err(format!(
					"World destination {path} is occupied by another asset"
				));
			}
			return self.require(&found.id.clone());
		}
		let meshes = if kind == AssetKind::Model {
			mesh_source::embedded_glb_signatures(&bytes, true)?
		} else {
			vec![]
		};
		let record = PersistentAsset {
			id: AssetId::generate(),
			kind,
			path,
			aliases: vec![],
			revision: 1,
			fingerprint: digest,
			bytes: bytes.len() as u64,
			source_path: None,
			meshes,
			dependencies: vec![],
		};
		self.staged.push_validated(record.clone(), bytes)?;
		Ok(record)
	}

	/// Stage the same immutable recipe as the Water editor, atomically with
	/// its terrain bed. Reuse identical content when regenerating a world.
	pub fn river(
		&mut self,
		recipe: &engine_core::water::WaterRecipe,
	) -> Result<PersistentAsset, String> {
		recipe.geometry()?;
		let bytes = serde_json::to_vec(recipe).map_err(|e| e.to_string())?;
		let digest = fingerprint(&bytes);
		if let Some(saved) = self
			.catalog()
			.assets
			.iter()
			.find(|e| e.kind == AssetKind::WaterRecipe && e.fingerprint == digest)
		{
			bridge::water_asset::validate_pattern_asset(self.catalog(), saved, recipe)?;
			return self.require(&saved.id.clone());
		}
		let record = self.staged.record(
			AssetKind::WaterRecipe,
			recipe.surface_pattern.as_slice().to_vec(),
			&bytes,
		)?;
		if let Some(pattern) =
			bridge::water_asset::validate_pattern_asset(self.catalog(), &record, recipe)?
		{
			bridge::water_asset::read_pattern_revision(self.staged.root(), pattern)?;
			self.require(&pattern.id.clone())?;
		}
		self.staged.push_validated(record.clone(), bytes)?;
		Ok(record)
	}

	pub fn tile(&mut self, tile: &TerrainTile) -> Result<PersistentAsset, String> {
		let bytes = tile.to_bytes()?;
		self.tile_bytes += bytes.len() as u64;
		if self.tile_bytes > MAX_SCENE_TILE_BYTES {
			return Err("World tiles exceed the 128 MiB scene budget".into());
		}
		let digest = fingerprint(&bytes);
		if let Some(saved) = self
			.catalog()
			.assets
			.iter()
			.find(|e| e.kind == AssetKind::TerrainTile && e.fingerprint == digest)
		{
			validate_layer_assets(self.catalog(), saved, tile)?;
			return self.require(&saved.id.clone());
		}
		let record = self
			.staged
			.record(AssetKind::TerrainTile, tile.layers.clone(), &bytes)?;
		validate_layer_assets(self.catalog(), &record, tile)?;
		self.staged.push_validated(record.clone(), bytes)?;
		Ok(record)
	}

	pub fn entries(&self) -> impl Iterator<Item = &PersistentAsset> {
		self.staged.entries()
	}

	/// Mirror just this review's dependencies in an isolated native preview root.
	pub fn preview_files(&self, directory: &Path) -> Result<(), String> {
		let directory = root(directory)?;
		if directory
			.read_dir()
			.map_err(|e| e.to_string())?
			.next()
			.is_some()
		{
			return Err("Expected an empty preview directory".into());
		}
		let mut total = 0usize;
		let mut add = |a: &PersistentAsset, bytes: &[u8]| -> Result<(), String> {
			total = total.saturating_add(bytes.len());
			if total > 256 * 1024 * 1024 {
				return Err("Preview dependencies exceed 256 MiB".into());
			}
			validate_model_path(&a.path)?;
			if let Some((folder, _)) = a.path.rsplit_once('/') {
				primitive::ensure_model_directory(&directory, folder)?;
			}
			let path = asset_path(&directory, &a.path, false)?;
			if fingerprint(bytes) != a.fingerprint {
				return Err("Preview source changed".into());
			}
			write_new(&path, bytes)
		};
		for a in &self.dependencies {
			let path = asset_path(self.staged.root(), &a.path, true)?;
			add(a, &read(&path, MAX_SOURCE)?)?;
		}
		for (a, bytes) in self.staged.staged_files() {
			add(a, bytes)?;
		}
		write_new(
			&directory.join(CATALOG_FILE),
			self.catalog().to_json()?.as_bytes(),
		)
	}

	pub fn publish(self) -> Result<(), String> {
		self.check()?;
		if self.staged.entries().len() == 0 {
			return Ok(());
		}
		if self
			.staged
			.entries()
			.any(|e| e.path.starts_with("models/authored-trails/"))
		{
			primitive::ensure_model_directory(self.staged.root(), "models/authored-trails")?;
		}
		self.staged.publish().map(|_| ())
	}
}
