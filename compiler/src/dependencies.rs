//! Export only the closure of catalog scenes and saved prefab assemblies.
use super::preflight::{append_scene_error, ordered_scenes, scene_error};
use super::{
	Arc, Digest, PackageAsset, Path, PathBuf, ProjectData, Read, Sha256, checked_asset_path, fs, io,
	declared_recipe_path,
};
use engine_core::{
	animation::{AnimationAsset, AnimationSourceRef},
	asset_catalog::{AssetCatalog, AssetId, AssetKind},
	components::{ParticleEmitterSettings, ScriptDescriptor},
	scene_data::{EntityData, SceneData},
};
use gameplay_catalog::{project_gameplay, project_scripts};
use std::collections::{BTreeMap, HashMap, HashSet};

mod animation_clip;
mod catalog;
mod material_asset;
mod model;
mod pins;
mod prefab;
mod visibility;

pub mod verification;

pub(super) use catalog::read_catalog;
use prefab::prefab_paths_excluding;

const MAX_URI_EDGES: usize = 100_000;

// None is a missing registration. A registered script can still have invalid metadata.
type ScriptRegistration = Option<Result<ScriptDescriptor, String>>;

#[derive(Clone, Copy)]
pub(super) enum ScriptInputs {
	Authored,
	Packaged,
}

pub(super) struct DependencySnapshot {
	pub files: Vec<PackageAsset>,
	pub source_files: Vec<PackageAsset>,
	pub generated_files: BTreeMap<PathBuf, Vec<u8>>,
	pub catalog_source: Option<PackageAsset>,
	pub catalog_output: Option<Vec<u8>>,
}

struct Closure<'a> {
	root: &'a Path,
	project: &'a ProjectData,
	catalog: AssetCatalog,
	files: BTreeMap<PathBuf, PackageAsset>,
	ids: HashSet<AssetId>,
	models: HashMap<PathBuf, usize>,
	pbr_meshes: HashSet<(PathBuf, usize, bool)>,
	pbr_images: HashSet<(PathBuf, usize)>,
	animations: HashMap<AssetId, Arc<engine_core::animation::AnimationAsset>>,
	materials: engine_core::material::definition::MaterialLibrary,
	verified_png_textures: HashMap<AssetId, [u32; 2]>,
	biome_rule_requirements: HashMap<AssetId, (AssetId, bool)>,
	animation_bytes: usize,
	prefabs: HashSet<PathBuf>,
	prefab_stack: HashSet<PathBuf>,
	generated_files: BTreeMap<PathBuf, Vec<u8>>,
	generated_bytes: u64,
	linked_sources: HashSet<String>,
	clip_owners: HashSet<AssetId>,
	pinned_clip_sources: HashMap<AssetId, Vec<u8>>,
	pinned_clip_bytes: usize,
	resolved_paths: HashMap<PathBuf, PathBuf>,
	bytes: u64,
	asset_stack: HashSet<AssetId>,
	asset_failures: HashMap<AssetId, String>,
	script_descriptors: HashMap<String, ScriptRegistration>,
	scripts: ScriptInputs,
	uri_edges: usize,
	#[cfg(test)]
	file_reads: usize,
}
impl<'a> Closure<'a> {
	fn new(project: &'a ProjectData, root: &'a Path, catalog: AssetCatalog) -> Self {
		let clip_owners = catalog
			.assets
			.iter()
			.filter(|asset| asset.kind == AssetKind::AnimationClip && asset.dependencies.len() == 1)
			.map(|asset| asset.dependencies[0].clone())
			.collect();
		Self {
			root,
			project,
			catalog,
			files: BTreeMap::new(),
			ids: HashSet::new(),
			models: HashMap::new(),
			pbr_meshes: HashSet::new(),
			pbr_images: HashSet::new(),
			animations: HashMap::new(),
			materials: BTreeMap::new(),
			verified_png_textures: HashMap::new(),
			biome_rule_requirements: HashMap::new(),
			animation_bytes: 0,
			prefabs: HashSet::new(),
			prefab_stack: HashSet::new(),
			generated_files: BTreeMap::new(),
			generated_bytes: 0,
			linked_sources: HashSet::new(),
			clip_owners,
			pinned_clip_sources: HashMap::new(),
			pinned_clip_bytes: 0,
			resolved_paths: HashMap::new(),
			bytes: 0,
			asset_stack: HashSet::new(),
			asset_failures: HashMap::new(),
			script_descriptors: crate::project_gameplay::script_descriptors()
				.into_iter()
				.map(|descriptor| (descriptor.id.clone(), Some(Ok(descriptor))))
				.collect(),
			scripts: ScriptInputs::Authored,
			uri_edges: 0,
			#[cfg(test)]
			file_reads: 0,
		}
	}
	fn gameplay(&mut self, sources: &mut Vec<PackageAsset>) -> Result<(), String> {
		if self.project.gameplay_module.as_deref() != Some(project_gameplay::ID) {
			return Ok(());
		}
		let wasm = match self.scripts {
			ScriptInputs::Authored => {
				project_scripts::compile_gameplay_inputs(self.root, |relative, bytes| {
					// Gameplay source participates only in preflight receipts. It must
					// never also be copied as an attached object script.
					let key = self.key(relative)?;
					if self.files.contains_key(&key) {
						return Err(format!(
							"Gameplay source {} is also a packaged dependency",
							relative.display()
						));
					}
					sources.push(PackageAsset {
						// Keep the module spelling used by rustc and by subsequent discovery.
						relative: relative.to_owned(),
						bytes: bytes.len() as u64,
						fingerprint: Sha256::digest(bytes).into(),
					});
					Ok(())
				})?
			}
			ScriptInputs::Packaged => bridge::script_assets::read_gameplay_file(
				self.root,
				project_gameplay::ARTIFACT,
				bridge::script_assets::MAX_SCRIPT_ARTIFACT_BYTES,
			)?,
		};
		self.generate(project_gameplay::ARTIFACT.into(), wasm)
	}
	fn generate(&mut self, path: PathBuf, bytes: Vec<u8>) -> Result<(), String> {
		self.generate_bounded(path, bytes, 16 * 1024 * 1024)
	}
	fn generate_bounded(&mut self, path: PathBuf, bytes: Vec<u8>, file_limit: usize) -> Result<(), String> {
		let prior = self
			.generated_files
			.get(&path)
			.map_or(0, |bytes| bytes.len() as u64);
		let total = self.generated_bytes - prior + bytes.len() as u64;
		if bytes.len() > file_limit || total > 512 * 1024 * 1024 {
			return Err(format!("Generated asset output exceeds its {} MiB file or 512 MiB aggregate budget", file_limit / (1024 * 1024)));
		}
		self.generated_bytes = total;
		self.generated_files.insert(path, bytes);
		Ok(())
	}
	fn key(&mut self, relative: &Path) -> Result<PathBuf, String> {
		if let Some(key) = self.resolved_paths.get(relative) {
			return Ok(key.clone());
		}
		if relative.as_os_str().len() > 1024 {
			return Err("Dependency path exceeds 1024 characters".into());
		}
		if self.resolved_paths.len() >= MAX_URI_EDGES {
			return Err("Dependency closure exceeds 100000 distinct path spellings".into());
		}
		let path = checked_asset_path(self.root, relative)
			.map_err(|error| format!("Dependency {}: {error}", relative.display()))?;
		let key = path
			.strip_prefix(self.root)
			.map_err(|error| error.to_string())?
			.to_path_buf();
		self.resolved_paths.insert(relative.to_owned(), key.clone());
		Ok(key)
	}
	fn file(&mut self, relative: &Path) -> Result<Vec<u8>, String> {
		self.file_for_kind(relative, None)
	}
	fn scene_file(&mut self, relative: &Path) -> Result<Vec<u8>, String> {
		self.file_for_kind(relative, Some(AssetKind::Scene))
	}
	fn file_for_kind(
		&mut self,
		relative: &Path,
		kind: Option<AssetKind>,
	) -> Result<Vec<u8>, String> {
		let relative = self.key(relative)?;
		let path = checked_asset_path(self.root, &relative)
			.map_err(|error| format!("Dependency {}: {error}", relative.display()))?;
		let metadata = fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
		let extension = relative
			.extension()
			.and_then(|value| value.to_str())
			.unwrap_or("")
			.to_ascii_lowercase();
		if kind == Some(AssetKind::UiDocument) && metadata.len() > engine_core::ui_document::MAX_BYTES as u64 {
			return Err(format!("UI document {} exceeds 256 KiB", relative.display()));
		}
		let audio_clip = kind == Some(AssetKind::AudioClip);
		let rust_script = kind == Some(AssetKind::RustScript);
		if rust_script && (extension != "rs" || metadata.len() > engine_core::components::MAX_RUST_SCRIPT_BYTES as u64) {
			return Err(format!("Rust script {} requires source within 64 KiB", relative.display()));
		}
		if kind == Some(AssetKind::SkyPanorama)
			&& (extension != "png"
				|| metadata.len() > engine_core::components::MAX_SKY_PANORAMA_FILE_BYTES as u64)
		{
			return Err(format!(
				"Sky Panorama {} exceeds the 12 MiB .png budget",
				relative.display()
			));
		}
		if audio_clip
			&& (extension != "wav"
				|| metadata.len() > engine_core::audio_clip::MAX_AUDIO_CLIP_WAV_BYTES as u64)
		{
			return Err(format!(
				"Audio Clip {} requires a .wav file within the 30-second budget",
				relative.display()
			));
		}
		if relative
			.to_string_lossy()
			.to_ascii_lowercase()
			.ends_with(engine_core::input::INPUT_ACTION_MAP_SUFFIX)
			&& metadata.len() > engine_core::input::MAX_INPUT_ACTION_MAP_BYTES as u64
		{
			return Err(format!(
				"Input Actions {} exceeds 64 KiB",
				relative.display()
			));
		}
		if relative
			.to_string_lossy()
			.to_ascii_lowercase()
			.ends_with(engine_core::animation::ANIMATOR_GRAPH_SUFFIX)
			&& metadata.len() > engine_core::animation::MAX_ANIMATOR_GRAPH_BYTES as u64
		{
			return Err("Animator asset exceeds 256 KiB".into());
		}
		if relative
			.to_string_lossy()
			.to_ascii_lowercase()
			.ends_with(engine_core::input::CONTROL_GRAPH_SUFFIX)
			&& metadata.len() > engine_core::input::MAX_CONTROL_GRAPH_BYTES as u64
		{
			return Err("Controls Graph asset exceeds 128 KiB".into());
		}
		let json_limit = if kind == Some(AssetKind::Scene) {
			engine_core::scene_data::MAX_SCENE_BYTES as u64
		} else {
			16 * 1024 * 1024
		};
		if !metadata.is_file()
			|| metadata.len() > 64 * 1024 * 1024
			|| (extension == "json" && metadata.len() > json_limit)
		{
			return Err(format!(
				"Dependency {} exceeds its regular-file size limit",
				relative.display()
			));
		}
		if !audio_clip && !rust_script
			&& (!["gltf", "glb", "bin", "png", "jpg", "jpeg", "json"].contains(&extension.as_str())
				|| declared_recipe_path(&relative))
		{
			return Err(format!(
				"Unsupported dependency format: {}",
				relative.display()
			));
		}
		self.check_budget(&relative, metadata.len())?;
		let mut bytes = Vec::new();
		#[cfg(test)]
		{
			self.file_reads += 1;
		}
		fs::File::open(&path)
			.map_err(|error| error.to_string())?
			.take(metadata.len() + 1)
			.read_to_end(&mut bytes)
			.map_err(|error| error.to_string())?;
		if bytes.len() as u64 != metadata.len() {
			return Err("Dependency changed during preflight".into());
		}
		self.record_bytes(relative, &bytes)?;
		Ok(bytes)
	}
	fn check_budget(&self, relative: &Path, len: u64) -> Result<(), String> {
		if !self.files.contains_key(relative)
			&& (self.files.len() >= 10_000 || self.bytes.saturating_add(len) > 512 * 1024 * 1024)
		{
			return Err("Dependency closure exceeds 10000 files or 512 MiB".into());
		}
		Ok(())
	}
	fn record_bytes(&mut self, relative: PathBuf, bytes: &[u8]) -> Result<(), String> {
		let len = bytes.len() as u64;
		self.check_budget(&relative, len)?;
		let asset = PackageAsset {
			relative: relative.clone(),
			bytes: len,
			fingerprint: Sha256::digest(bytes).into(),
		};
		if let Some(previous) = self.files.get(&relative) {
			if previous != &asset {
				return Err("Dependency changed during preflight".into());
			}
		} else {
			self.bytes += len;
			self.files.insert(relative, asset);
		}
		Ok(())
	}
	fn linked_authoring_sources(&mut self, scene: &SceneData) {
		for link in scene
			.entities
			.iter()
			.filter_map(|entity| entity.linked_prefab.as_ref())
		{
			let path = self
				.catalog
				.by_id(&link.source.source_id)
				.map_or(link.source.path.as_str(), |asset| asset.path.as_str());
			self.linked_sources.insert(path.to_ascii_lowercase());
			self.linked_sources
				.insert(link.source.path.to_ascii_lowercase());
			for pin in &link.source.prefab.composition.pins {
				let path = self
					.catalog
					.by_id(&pin.version.asset_id)
					.map_or(pin.path.as_str(), |asset| asset.path.as_str());
				self.linked_sources.insert(path.to_ascii_lowercase());
				self.linked_sources.insert(pin.path.to_ascii_lowercase());
			}
		}
	}

	fn entities(&mut self, entities: &[EntityData]) -> Result<(), String> {
		for entity in entities {
			self.entity(entity)
				.map_err(|error| format!("Object {:?}: {error}", entity.key.as_str()))?;
		}
		Ok(())
	}

	fn scene_entities(&mut self, scene: &SceneData, scene_id: Option<&engine_core::scene_catalog::SceneId>) -> Result<(), String> {
		bridge::terrain_asset::prepare_scene_with(scene, |id| self.prepare_terrain_tile(id))?;
		if scene
			.entities
			.iter()
			.any(|entity| entity.water_surface.is_some())
		{
			// The bridge holds the catalog while the sink freezes only package files.
			let catalog = std::mem::take(&mut self.catalog);
			let result = bridge::water_asset::prepare_scene_from_catalog(
				self.root,
				scene,
				&catalog,
				|asset, bytes, pattern| {
					self.freeze_water_recipe(asset, bytes, pattern)?;
					self.ids.insert(asset.id.clone());
					Ok(())
				},
			);
			self.catalog = catalog;
			result?;
		}
		self.entities(&scene.entities)?;
		self.check_probe_grid(scene, scene_id)
	}

	fn check_probe_grid(&mut self, scene: &SceneData, scene_id: Option<&engine_core::scene_catalog::SceneId>) -> Result<(), String> {
		let Some(id) = scene.environment.lighting.as_ref().and_then(|lighting| lighting.probe_grid.as_ref()) else { return Ok(()); };
		let entry = self.catalog.by_id(id).filter(|asset| asset.kind == AssetKind::ProbeGrid)
			.ok_or("Scene lighting requires a catalogued Probe Grid")?;
		let (_, grid) = bridge::probe_bake_scene::read(self.root, entry)?;
		let dynamic = scene_id.map(|scene| bridge::probe_bake_scene::dynamic_keys(self.project, scene)).transpose()?.unwrap_or_default();
	let catalog = std::mem::take(&mut self.catalog);
	let input = bridge::probe_bake_scene::prepare_with_model_check(self.root, scene, &catalog, &dynamic, || false,
		|relative, bytes| {
			let relative = self.key(relative)?;
			self.record_bytes(relative, bytes)
		});
	self.catalog = catalog;
	let input = input?;
		let expected = engine_core::probe_grid::bake::probe_bake_fingerprint(grid.layout(), &input.as_scene(), || false)?;
		if grid.source_fingerprint() != expected {
			return Err("The Scene's diffuse probe grid is stale. Bake and apply a new grid before exporting".into());
		}
		self.record_expected(id, AssetKind::ProbeGrid)
	}

	fn entity(&mut self, entity: &EntityData) -> Result<(), String> {
		if let Some(binding) = entity.material.as_ref().and_then(|material| material.binding.as_ref()) {
			self.record_material_binding(binding)?;
		}
		if let Some(tile) = &entity.terrain_tile {
			self.record_expected(&tile.settings.asset_id, AssetKind::TerrainTile)?;
		}
		if let Some(surface) = &entity.water_surface {
			self.record_expected(&surface.settings.asset_id, AssetKind::WaterRecipe)?;
		}
		for attachment in &entity.scripts {
			if let Some(id) = engine_core::components::project_script_asset(&attachment.settings.script_id) {
				self.record_expected(&id, AssetKind::RustScript)?;
			}
		}
		if let Some(emitter) = &entity.particle_emitter {
			self.record_particle_settings(&emitter.settings)?;
		}
		if let Some(image) = entity
			.sky
			.as_ref()
			.and_then(|sky| sky.settings.background.image())
		{
			self.catalog.sky_panorama(image)?;
			self.record(image)?;
		}
		if let Some(clip) = entity
			.audio_source
			.as_ref()
			.and_then(|source| source.settings.clip.as_ref())
		{
			self.catalog.audio_clip(&clip.asset)?;
			self.record(&clip.asset)
				.map_err(|error| format!("Audio Source {}: {error}", entity.key.as_str()))?;
		}
		if let Some(animator) = &entity.animator {
			let id = &animator.settings.asset_id;
			if self
				.catalog
				.by_id(id)
				.is_none_or(|asset| asset.kind != AssetKind::AnimatorGraph)
			{
				return Err(format!(
					"Object {:?} requires a valid Animator asset",
					entity.key.as_str()
				));
			}
			self.record(id)?;
		}
		if let Some(controller) = &entity.player_controller
			&& let engine_core::components::InputActionsRef::Asset { asset_id } =
				&controller.settings.input
		{
			let asset = self
				.catalog
				.by_id(asset_id)
				.ok_or("Player Controller Input Actions identity is missing")?;
			if asset.kind != AssetKind::InputActions {
				return Err("Player Controller requires an Input Actions asset".into());
			}
			self.record(asset_id)?;
		}
		if let Some(asset_id) = entity
			.player_controller
			.as_ref()
			.and_then(|controller| controller.settings.control_graph.as_ref())
		{
			if self
				.catalog
				.by_id(asset_id)
				.is_none_or(|asset| asset.kind != AssetKind::ControlsGraph)
			{
				return Err("Player Controller requires a valid Controls Graph asset".into());
			}
			self.record(asset_id)?;
		}
		if let Some(component) = &entity.animation {
			self.animation(entity, component)?;
		}
		for component in entity
			.native_behaviors
			.iter()
			.filter(|component| component.enabled)
		{
			use engine_core::components::NativeBehaviorSpec;
			match &component.behavior {
				NativeBehaviorSpec::TimedSpawner { prefab_path, .. } => {
					self.prefab_dependency(prefab_path)?;
				}
				NativeBehaviorSpec::ProjectileLauncher { settings } => {
					self.projectile_dependency(&settings.prefab_path)?;
				}
				NativeBehaviorSpec::Projectile { settings } => {
					if let Some(burst) = &settings.impact {
						self.record_particle_settings(&burst.settings)?;
					}
				}
				_ => {}
			}
		}
		if !entity.has_mesh_component() {
			return Ok(());
		}
		let resolved = self
			.catalog
			.resolve_mesh_reference(&entity.model_reference()?)?
			.map(|(asset, index)| (asset.clone(), index));
		if let Some((asset, _)) = &resolved {
			self.record(&asset.id)?;
		}
		let path = resolved
			.as_ref()
			.map_or(entity.model_path.as_str(), |(asset, _)| asset.path.as_str());
		let mesh_index = if entity.mesh_id.is_some() {
			resolved.as_ref().map(|(_, index)| *index)
		} else {
			entity.mesh_index
		};
		// Invisible logical markers may intentionally have no loadable model.
		if !entity.renderable && resolved.is_none() && !self.root.join(path).is_file() {
			return Ok(());
		}
		let relative = Path::new(path);
		if !relative
			.extension()
			.and_then(|value| value.to_str())
			.is_some_and(|extension| {
				extension.eq_ignore_ascii_case("glb") || extension.eq_ignore_ascii_case("gltf")
			}) {
			if !entity.renderable {
				return Ok(());
			}
			return Err(format!(
				"Renderable model '{}' must use glTF (.gltf or .glb)",
				entity.model_path
			));
		}
		self.model(relative, mesh_index)
			.map_err(|error| format!("Model '{}' preflight failed: {error}", entity.model_path))?;
		if let Some(pbr) = entity.material.as_ref().and_then(|material| material.pbr.as_ref()) {
			pbr.validate()?;
			self.pbr_mesh(relative, mesh_index.unwrap_or(0), pbr.weathering.is_some())?;
			if let Some(layer) = &pbr.weathering {
				self.record_weathering_mask(&layer.mask_asset_id)?;
			}
		}
		Ok(())
	}

	fn record_particle_settings(&mut self, settings: &ParticleEmitterSettings) -> Result<(), String> {
		let Some(sprite) = &settings.sprite_asset_id else {
			return Ok(());
		};
		let [width, height] = self.record_particle_sprite(sprite)?;
		if let Some(sheet) = settings.sprite_sheet
			&& (width < u32::from(sheet.columns) || height < u32::from(sheet.rows))
		{
			return Err(format!(
				"Particle sprite {} is {width}×{height}, too small for a {}×{} frame grid",
				sprite.as_str(), sheet.columns, sheet.rows,
			));
		}
		Ok(())
	}

	fn animation(
		&mut self,
		entity: &EntityData,
		component: &engine_core::animation::AnimationComponent,
	) -> Result<(), String> {
		let id = &component.settings.source.asset_id;
		let source = self
			.catalog
			.by_id(id)
			.ok_or("Animation source identity is missing from the catalog")?
			.clone();
		if source.kind != AssetKind::Model {
			return Err("Animation source must be a model asset".into());
		}
		let asset = self.animation_asset(&component.settings.source)?;
		asset.validate_settings(&component.settings)?;
		let mesh = if entity.mesh_id.is_some() {
			self.catalog
				.resolve_mesh_reference(&entity.model_reference()?)?
		} else {
			self.catalog
				.by_path(&entity.model_path)
				.map(|model| (model, entity.mesh_index.unwrap_or(0)))
		};
		if !entity.has_mesh_component()
			|| mesh.is_none_or(|(mesh, index)| {
				&mesh.id != id || index != asset.skin.mesh_index as usize
			}) || entity.asset_id.as_ref().is_some_and(|mesh| mesh != id)
		{
			return Err(
				"Animation requires its source model and selected mesh on the same entity".into(),
			);
		}
		self.record(id)?;
		Ok(())
	}

	fn animation_asset(
		&mut self,
		source: &AnimationSourceRef,
	) -> Result<Arc<AnimationAsset>, String> {
		if let Some(asset) = self.animations.get(&source.asset_id) {
			asset.validate_source(source)?;
			return Ok(Arc::clone(asset));
		}
		let asset = bridge::animation_asset::load(self.root, source)?;
		self.animation_bytes = self
			.animation_bytes
			.checked_add(asset.retained_bytes())
			.filter(|bytes| *bytes <= 128 * 1024 * 1024)
			.ok_or("Export animation preparation exceeds 128 MiB")?;
		self.animations
			.insert(source.asset_id.clone(), Arc::clone(&asset));
		Ok(asset)
	}
}

pub(super) fn validate_mesh_visibility(project: &ProjectData, root: &Path) -> Result<(), String> {
	let (catalog, _) = catalog::capture_catalog(root)?;
	Closure::new(project, root, catalog).record_visibility(&project.visibility)
}

// Old authoring allowed saving a prefab at any relative JSON path. Discover
// recognizable assemblies globally without adding unrelated JSON to the export.
pub(super) fn prepare(
	project: &ProjectData,
	root: &Path,
	scripts: ScriptInputs,
) -> Result<DependencySnapshot, String> {
	let (catalog, catalog_source) = catalog::capture_catalog(root)?;
	let mut closure = Closure::new(project, root, catalog);
	closure.scripts = scripts;
	closure.record_visibility(&project.visibility)?;
	let screens=project_gameplay::screen_assets(project)?;
 for id in project.game_hud.iter().chain(&project.game_pause_ui).chain(&screens) {
		closure.record_expected(id, AssetKind::UiDocument)?;
	}
	for assignment in &project.biome_assignments {
		closure.record_biome_assignment(assignment).map_err(|cause| {
			format!("Biome assignment in scene {:?}: {cause}", assignment.scene_id.as_str())
		})?;
	}
	if let Some(audio) = bridge::feedback_audio::load(root)? {
		audio.mix().validate_scenes(&project.scenes)?;
		for (path, bytes) in audio.files() {
			let relative = closure.key(Path::new(path))?;
			closure.record_bytes(relative, bytes)?;
		}
	}
	if let Some(audio) = bridge::project_audio::load(root)? {
		for (path, bytes) in audio.files() {
			let relative = closure.key(Path::new(path))?;
			closure.record_bytes(relative, bytes)?;
		}
	}
	let mut report = String::new();
	let mut truncated = false;
	for entry in ordered_scenes(project) {
		let result = (|| {
			let bytes = closure.scene_file(Path::new(entry.asset_path()))?;
			let scene = SceneData::from_json(
				std::str::from_utf8(&bytes).map_err(|error| error.to_string())?,
			)?;
			let keys: HashSet<_> = scene.entities.iter().map(|entity| &entity.key).collect();
			for (index, behavior) in project.behaviors_for(entry.id()).enumerate() {
				if !keys.contains(behavior.entity()) {
					return Err(format!(
						"Behavior {index} targets missing entity {:?}",
						behavior.entity().as_str()
					));
				}
			}
			closure.linked_authoring_sources(&scene);
			closure.capture_clip_owner_pins(&scene)?;
			if engine_core::linked_prefab::needs_runtime_projection(&scene) {
				let runtime = engine_core::linked_prefab::resolve_scene(&scene);
				closure.scene_entities(&runtime, Some(entry.id()))?;
				let key = closure.key(Path::new(entry.asset_path()))?;
				closure.generate_bounded(key, runtime.to_json()?.into_bytes(), engine_core::scene_data::MAX_SCENE_BYTES)?;
			} else {
				closure.scene_entities(&scene, Some(entry.id()))?;
			}
			Ok::<_, String>(())
		})();
		if let Err(error) = result {
			append_scene_error(&mut report, &scene_error(entry, error), &mut truncated);
		}
	}
	if !report.is_empty() {
		return Err(report);
	}
	for path in prefab_paths_excluding(root, project, 512 * 1024 * 1024, &closure.linked_sources)? {
		if closure.linked_sources.contains(
			&path
				.to_string_lossy()
				.replace('\\', "/")
				.to_ascii_lowercase(),
		) {
			continue;
		}
		closure
			.prefab(&path)
			.map_err(|error| format!("Prefab {}: {error}", path.display()))?;
	}
	closure.record_animation_library()?;
	// Include metadata for any dependency addressed by path, not only explicit IDs.
	let catalog_paths: Vec<_> = closure
		.catalog
		.assets
		.iter()
		.filter_map(|asset| {
			let path = checked_asset_path(root, Path::new(&asset.path)).ok()?;
			Some((
				asset.id.clone(),
				path.strip_prefix(root).ok()?.to_path_buf(),
			))
		})
		.collect();
	loop {
		let ids = catalog_paths
			.iter()
			.filter(|(id, path)| closure.files.contains_key(path) && !closure.ids.contains(id))
			.map(|(id, _)| id.clone())
			.collect::<Vec<_>>();
		if ids.is_empty() {
			break;
		}
		for id in ids {
			closure.record(&id)?;
		}
	}
	let mut source_files: Vec<_> = closure.files.values().cloned().collect();
	closure.gameplay(&mut source_files)?;
	for (relative, bytes) in &closure.generated_files {
		closure.files.insert(
			relative.clone(),
			PackageAsset {
				relative: relative.clone(),
				bytes: bytes.len() as u64,
				fingerprint: Sha256::digest(bytes).into(),
			},
		);
	}
	let catalog_output = if catalog_source.is_some() {
		Some(closure.export_catalog()?)
	} else {
		None
	};
	if closure.files.values().map(|file| file.bytes).sum::<u64>() > 512 * 1024 * 1024 {
		return Err("Resolved dependency package exceeds 512 MiB".into());
	}
	Ok(DependencySnapshot {
		files: closure.files.into_values().collect(),
		source_files,
		generated_files: closure.generated_files,
		catalog_source,
		catalog_output,
	})
}

#[cfg(test)]
#[path = "../tests/unit/dependencies.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/unit/dependencies/discovery_tests.rs"]
mod discovery_tests;

#[cfg(test)]
#[path = "../tests/unit/dependencies/terrain_tests.rs"]
mod terrain_tests;

#[cfg(test)]
#[path = "../tests/unit/dependencies/water_tests.rs"]
mod water_tests;

#[cfg(test)]
#[path = "../tests/unit/dependencies/biome_tests.rs"]
mod biome_tests;
