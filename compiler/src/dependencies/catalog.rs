//! Resolve catalog identities and freeze catalog input and output.

use bridge::particle_sprite::SpriteImage;
use engine_core::{
	animation::AnimationClipRef,
	asset_catalog::{AssetCatalog, AssetId, AssetKind, CATALOG_FILE, MAX_CATALOG_BYTES, PersistentAsset},
	biome::BiomeAssignment,
	components::{ScriptDescriptor, ScriptIssue, project_script_asset},
	terrain::TerrainTile,
};

use super::{
	Closure, Digest, PackageAsset, Path, Read, SceneData, ScriptInputs, Sha256, checked_asset_path, fs, io,
};

impl Closure<'_> {
	// Resolve a declaration once across all owners and prefabs in this pass.
	// Leave owner-specific validation to the caller, even for a cached failure.
	pub(super) fn script_descriptor(&mut self, id: &str) -> Result<&ScriptDescriptor, ScriptIssue> {
		let registration = self
			.script_descriptors
			.entry(id.to_owned())
			.or_insert_with(|| {
				let asset = self.catalog.by_id(&project_script_asset(id)?)?;
				(asset.kind == AssetKind::RustScript).then(|| {
					bridge::script_assets::read_source(self.root, asset)
						.and_then(|text| bridge::script_assets::descriptor(asset, &text))
				})
			});
		match registration {
			Some(Ok(descriptor)) => Ok(descriptor),
			Some(Err(error)) => Err(ScriptIssue::InvalidConfiguration(error.clone())),
			None => Err(ScriptIssue::MissingRegistration(id.to_owned())),
		}
	}

	pub(super) fn record_weathering_mask(&mut self, id: &AssetId) -> Result<(), String> {
		let asset = bridge::weathering_mask::entry(&self.catalog, id)?.clone();
		self.record_png_revision(asset, bridge::weathering_mask::read)
	}

	pub(super) fn record_particle_sprite(&mut self, id: &AssetId) -> Result<[u32; 2], String> {
		if let Some(dimensions) = self.verified_png_textures.get(id) {
			return Ok(*dimensions);
		}
		let (_, image) = bridge::particle_sprite::read_project(self.root, id)?;
		let dimensions = [image.width, image.height];
		self.record_expected(id, AssetKind::Texture)?;
		self.verified_png_textures.insert(id.clone(), dimensions);
		Ok(dimensions)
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
		if asset.kind == AssetKind::TerrainTile {
			return self.record_terrain_tile(&asset).map(drop);
		}
		if asset.kind == AssetKind::Material {
			return self.record_material(&asset);
		}
		if asset.kind == AssetKind::WaterRecipe {
			return self.record_water_recipe(&asset);
		}
		if asset.kind == AssetKind::TerrainDrainage {
			return self.record_drainage(&asset);
		}
		if asset.kind == AssetKind::BiomeRule {
			return self.record_biome_rule(&asset);
		}
		if asset.kind == AssetKind::ProbeGrid {
			let relative = self.key(Path::new(&asset.path))?;
			self.check_budget(&relative, asset.bytes)?;
			let (bytes, _) = bridge::probe_bake_scene::read(self.root, &asset)?;
			return self.record_bytes(relative, &bytes);
		}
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
			let wasm = match self.scripts {
				ScriptInputs::Authored => gameplay_catalog::project_scripts::compile(&asset.path, text)?,
				ScriptInputs::Packaged => bridge::script_assets::read_artifact(self.root, id)?,
			};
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
				let scene_id = self.project.scenes.iter().find(|scene| scene.asset_path() == asset.path)
					.map(|scene| scene.id().clone());
				self.scene_entities(&scene, scene_id.as_ref())?;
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
			AssetKind::BiomeRule
			| AssetKind::Material
			| AssetKind::Texture
			| AssetKind::RustScript
			| AssetKind::TerrainDrainage
			| AssetKind::ProbeGrid
			| AssetKind::TerrainTile
			| AssetKind::WaterRecipe => {}
		}
		Ok(())
	}

	pub(super) fn prepare_terrain_tile(
		&mut self,
		id: &AssetId,
	) -> Result<(PersistentAsset, TerrainTile), String> {
		let asset = self
			.catalog
			.by_id(id)
			.filter(|asset| asset.kind == AssetKind::TerrainTile)
			.ok_or_else(|| format!("Missing Terrain Tile asset {}", id.as_str()))?
			.clone();
		let tile = self.record_terrain_tile(&asset)?;
		self.ids.insert(id.clone());
		Ok((asset, tile))
	}

	fn record_terrain_tile(&mut self, asset: &PersistentAsset) -> Result<TerrainTile, String> {
		let relative = self.key(Path::new(&asset.path))?;
		self.check_budget(&relative, asset.bytes)?;
		let (bytes, tile) = bridge::terrain_asset::read(self.root, asset)?;
		bridge::terrain_asset::validate_layer_assets(&self.catalog, asset, &tile)?;
		self.record_bytes(relative, &bytes)?;
		for texture in &tile.layers {
			let layer = self
				.catalog
				.by_id(texture)
				.ok_or("Missing Terrain Tile layer")?
				.clone();
			self.record_png_revision(layer, bridge::terrain_asset::read_layer_revision)?;
		}
		Ok(tile)
	}

	fn record_water_recipe(&mut self, asset: &PersistentAsset) -> Result<(), String> {
		let (bytes, recipe) = bridge::water_asset::read(self.root, asset)?;
		let pattern =
			bridge::water_asset::validate_pattern_asset(&self.catalog, asset, &recipe)?.cloned();
		self.freeze_water_recipe(asset, &bytes, pattern.as_ref())
	}

	pub(super) fn freeze_water_recipe(
		&mut self,
		asset: &PersistentAsset,
		bytes: &[u8],
		pattern: Option<&PersistentAsset>,
	) -> Result<(), String> {
		let relative = self.key(Path::new(&asset.path))?;
		self.check_budget(&relative, asset.bytes)?;
		self.record_bytes(relative, bytes)?;
		if let Some(pattern) = pattern {
			self.record_png_revision(pattern.clone(), bridge::water_asset::read_pattern_revision)?;
		}
		Ok(())
	}

	fn record_drainage(&mut self, asset: &PersistentAsset) -> Result<(), String> {
		let relative = self.key(Path::new(&asset.path))?;
		self.check_budget(&relative, asset.bytes)?;
		let (bytes, drainage) = bridge::drainage_asset::read(self.root, asset)?;
		bridge::drainage_asset::validate_source_assets(&self.catalog, asset, &drainage)?;
		self.record_bytes(relative, &bytes)?;
		for source in drainage.sources {
			self.record_expected(&source.asset_id, AssetKind::TerrainTile)?;
		}
		Ok(())
	}

	pub(super) fn record_biome_assignment(&mut self, assignment: &BiomeAssignment) -> Result<(), String> {
		self.record_expected(&assignment.rule_revision, AssetKind::BiomeRule)?;
		let (owner, requires_drainage) = self.biome_rule_requirements
			.get(&assignment.rule_revision)
			.ok_or("Biome rule revision is missing from the dependency closure")?;
		if owner != &assignment.rule_id {
			return Err("Biome assignment points to a revision of another rule".into());
		}
		if *requires_drainage != assignment.drainage.is_some() {
			return Err("Biome assignment drainage does not match its rule's moisture requirement".into());
		}
		if let Some(drainage) = &assignment.drainage {
			self.record_expected(drainage, AssetKind::TerrainDrainage)?;
		}
		Ok(())
	}

	fn record_biome_rule(&mut self, asset: &PersistentAsset) -> Result<(), String> {
		let relative = self.key(Path::new(&asset.path))?;
		self.check_budget(&relative, asset.bytes)?;
		let (bytes, rule) = bridge::biome_asset::read(self.root, asset)?;
		let palette = bridge::biome_asset::validate_palette_assets(&self.catalog, asset, &rule)?;
		bridge::biome_asset::verify_palette_files(self.root, &palette)?;
		self.record_bytes(relative, &bytes)?;
		for model in &asset.dependencies {
			self.record_expected(model, AssetKind::Model)?;
		}
		for binding in palette {
			self.model(Path::new(&binding.path), Some(binding.mesh_index))?;
		}
		self.biome_rule_requirements
			.insert(asset.id.clone(), (rule.rule_id, rule.moisture.is_some()));
		Ok(())
	}

	pub(super) fn record_png_revision(
		&mut self,
		asset: PersistentAsset,
		read: impl FnOnce(&Path, &PersistentAsset) -> Result<(Vec<u8>, SpriteImage), String>,
	) -> Result<(), String> {
		if self.verified_png_textures.contains_key(&asset.id) {
			return Ok(());
		}
		let relative = self.key(Path::new(&asset.path))?;
		self.check_budget(&relative, asset.bytes)?;
		let (bytes, image) = read(self.root, &asset)?;
		self.record_bytes(relative, &bytes)?;
		self.ids.insert(asset.id.clone());
		self.verified_png_textures.insert(asset.id, [image.width, image.height]);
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
	let snapshot = if crate::catalog_file_present(root).map_err(|error| error.to_string())? {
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
