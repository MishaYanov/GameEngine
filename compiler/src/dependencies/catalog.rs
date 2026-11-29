//! Resolve catalog identities and freeze catalog input and output.

use engine_core::animation::AnimationClipRef;
use engine_core::asset_catalog::{
	AssetCatalog, AssetId, AssetKind, CATALOG_FILE, MAX_CATALOG_BYTES,
};

use super::{
	Closure, Digest, PackageAsset, Path, Read, SceneData, Sha256, checked_asset_path, fs, io,
};

impl Closure<'_> {
	pub(super) fn record_particle_sprite(&mut self, id: &AssetId) -> Result<(), String> {
		if self.particle_sprites.contains(id) { return Ok(()); }
		bridge::particle_sprite::read_project(self.root, id)?;
		self.record_expected(id, AssetKind::Texture)?;
		self.particle_sprites.insert(id.clone());
		Ok(())
	}
	pub(super) fn record_expected(&mut self, id: &AssetId, kind: AssetKind) -> Result<(), String> {
		if self
			.catalog
			.by_id(id)
			.is_none_or(|asset| asset.kind != kind)
		{
			return Err(format!(
				"Missing or invalid {kind:?} asset identity {}",
				id.as_str()
			));
		}
		self.record(id)
	}

	pub(super) fn record_animator_clip(&mut self, clip: &AnimationClipRef) -> Result<(), String> {
		match clip {
			AnimationClipRef::Imported { source, clip_index } => {
				self.animation_asset(source)?
					.resolve_clip_index(source, *clip_index)?;
				self.record(&source.asset_id)
			}
			AnimationClipRef::Authored {
				asset_id,
				expected_sha256,
			} => {
				if self.catalog.by_id(asset_id).is_none_or(|asset| {
					asset.kind != AssetKind::AnimationClip || &asset.fingerprint != expected_sha256
				}) {
					return Err("Missing or changed clip revision".into());
				}
				self.record(asset_id)
			}
		}
	}

	pub(super) fn record(&mut self, id: &AssetId) -> Result<(), String> {
		if self.ids.contains(id) {
			return Ok(());
		}
		if let Some(message) = self.asset_failures.get(id) {
			return Err(message.clone());
		}
		if self.asset_stack.contains(id) {
			return Err(format!(
				"Cyclic asset dependency at identity {}",
				id.as_str()
			));
		}
		if self.asset_stack.len() == 64 {
			return Err("Asset dependency nesting exceeds 64 levels".into());
		}
		self.asset_stack.insert(id.clone());
		let result = self.record_contents(id);
		self.asset_stack.remove(id);
		match &result {
			Ok(()) => {
				self.ids.insert(id.clone());
			}
			Err(message) => {
				self.asset_failures.insert(id.clone(), message.clone());
			}
		}
		result
	}

	fn record_contents(&mut self, id: &AssetId) -> Result<(), String> {
		let asset = self
			.catalog
			.by_id(id)
			.ok_or("Unresolved dependency asset identity")?
			.clone();
		if let Some(bytes) = self.pinned_clip_sources.get(id).cloned() {
			let prefab = engine_core::editor::PrefabData::from_json(
				std::str::from_utf8(&bytes).map_err(|error| error.to_string())?,
			)?;
			self.entities(&prefab.expanded_entities()?)?;
			self.generate(asset.path.into(), bytes)?;
			return Ok(());
		}
		let bytes = self.file_for_kind(Path::new(&asset.path), Some(asset.kind))?;
		if asset.kind == AssetKind::RustScript {
			let text = std::str::from_utf8(&bytes).map_err(|error| error.to_string())?;
			let metadata = bridge::script_assets::metadata(&asset, text)?;
			for sprite in &metadata.particle_sprites {
				self.record_particle_sprite(sprite)?;
			}
			let wasm = gameplay_catalog::project_scripts::compile(&asset.path, text)?;
			self.generate(bridge::script_assets::artifact_path(id).into(), wasm)?;
			let mut asset = asset;
			asset.bytes = bytes.len() as u64;
			asset.fingerprint = format!("{:x}", Sha256::digest(&bytes));
			asset.dependencies = metadata.particle_sprites;
			asset.dependencies.sort_unstable();
			asset.dependencies.dedup();
			self.catalog.replace(asset)?;
			return Ok(());
		}
		if bytes.len() as u64 != asset.bytes
			|| format!("{:x}", Sha256::digest(&bytes)) != asset.fingerprint
		{
			return Err(format!(
				"Asset {} changed outside its catalog; reimport it before export",
				asset.path
			));
		}
		if asset.kind != AssetKind::UiDocument {
			for dependency in &asset.dependencies {
				self.record(dependency)?;
			}
		}
		match asset.kind {
			AssetKind::Model => {
				self.model(Path::new(&asset.path), None)?;
			}
			AssetKind::Prefab => self.prefab(Path::new(&asset.path))?,
			AssetKind::InputActions => {
				engine_core::input::InputActionMap::from_json(&bytes)?;
			}
			AssetKind::ControlsGraph => {
				engine_core::input::ControlGraph::from_json(&bytes)?;
			}
			AssetKind::AudioClip => {
				bridge::audio_clip::inspect(&bytes)
					.map_err(|error| format!("{}: {error}", asset.path))?;
			}
			AssetKind::SkyPanorama => {
				bridge::sky_panorama::decode(&bytes)
					.map_err(|error| format!("{}: {error}", asset.path))?;
			}
			AssetKind::Scene => {
				let scene = SceneData::from_json(
					std::str::from_utf8(&bytes).map_err(|error| error.to_string())?,
				)?;
				self.entities(&scene.entities)?;
			}
			AssetKind::AnimationClip => self.validate_animation_clip(&asset, &bytes)?,
			AssetKind::AnimatorGraph => {
				let graph = engine_core::animation::AnimatorGraph::from_json(&bytes)?;
				for state in graph.states {
					self.record_animator_clip(&state.clip)
						.map_err(|error| format!("Animator state {:?}: {error}", state.id))?;
				}
			}
			AssetKind::UiDocument => {
				let document = engine_core::ui_document::UiDocument::from_json(&bytes)?;
				bridge::ui_document::validate_assets(&self.catalog, &document)?;
				let dependencies = document.assets().into_iter().cloned().collect::<Vec<_>>();
				if !asset.dependencies.is_empty() && asset.dependencies != dependencies {
					return Err(format!("UI dependency metadata differs from {:?}", asset.path));
				}
				for widget in &document.widgets {
					if let Some(id) = &widget.image {
						self.record_particle_sprite(id)?;
					}
					if let Some(id) = &widget.script {
						self.record_expected(id, AssetKind::RustScript)?;
					}
				}
				let mut asset = asset;
				asset.dependencies = dependencies;
				self.catalog.replace(asset)?;
			}
			AssetKind::Texture | AssetKind::RustScript => {}
		}
		Ok(())
	}

	pub(super) fn export_catalog(&mut self) -> Result<Vec<u8>, String> {
		let mut exported = self.catalog.clone();
		exported.assets.retain(|asset| self.ids.contains(&asset.id));
		for asset in &mut exported.assets {
			asset.source_path = None;
			if self.pinned_clip_sources.contains_key(&asset.id)
				&& let Some(bytes) = self.generated_files.get(Path::new(&asset.path))
			{
				asset.bytes = bytes.len() as u64;
				asset.fingerprint = format!("{:x}", Sha256::digest(bytes));
				asset.dependencies.retain(|id| self.ids.contains(id));
				continue;
			}
			if let Ok(path) = checked_asset_path(self.root, Path::new(&asset.path))
				&& let Ok(relative) = path.strip_prefix(self.root)
				&& let Some(bytes) = self.generated_files.get(relative)
			{
				asset.bytes = bytes.len() as u64;
				asset.fingerprint = format!("{:x}", Sha256::digest(bytes));
			}
		}
		let bytes = exported.to_json()?.into_bytes();
		if self.files.len() == 10_000 || self.bytes + bytes.len() as u64 > 512 * 1024 * 1024 {
			return Err("Export catalog exceeds the package file/byte budget".into());
		}
		self.files.insert(
			CATALOG_FILE.into(),
			PackageAsset {
				relative: CATALOG_FILE.into(),
				bytes: bytes.len() as u64,
				fingerprint: Sha256::digest(&bytes).into(),
			},
		);
		Ok(bytes)
	}
}

pub(crate) fn read_catalog(root: &Path) -> Result<AssetCatalog, String> {
	let relative = Path::new(CATALOG_FILE);
	match fs::symlink_metadata(root.join(relative)) {
		Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(AssetCatalog::default()),
		Err(error) => Err(error.to_string()),
		Ok(_) => {
			let path = checked_asset_path(root, relative).map_err(|error| error.to_string())?;
			let mut bytes = String::new();
			fs::File::open(path)
				.map_err(|error| error.to_string())?
				.take(MAX_CATALOG_BYTES as u64 + 1)
				.read_to_string(&mut bytes)
				.map_err(|error| error.to_string())?;
			AssetCatalog::from_json(&bytes)
		}
	}
}

pub(super) fn capture_catalog(root: &Path) -> Result<(AssetCatalog, Option<PackageAsset>), String> {
	let snapshot = if root.join(CATALOG_FILE).exists() {
		let path =
			checked_asset_path(root, Path::new(CATALOG_FILE)).map_err(|error| error.to_string())?;
		let mut bytes = Vec::new();
		fs::File::open(path)
			.map_err(|error| error.to_string())?
			.take(MAX_CATALOG_BYTES as u64 + 1)
			.read_to_end(&mut bytes)
			.map_err(|error| error.to_string())?;
		let catalog = AssetCatalog::from_json(
			std::str::from_utf8(&bytes).map_err(|error| error.to_string())?,
		)?;
		let snapshot = PackageAsset {
			relative: CATALOG_FILE.into(),
			bytes: bytes.len() as u64,
			fingerprint: Sha256::digest(&bytes).into(),
		};
		(catalog, Some(snapshot))
	} else {
		(AssetCatalog::default(), None)
	};
	Ok(snapshot)
}
