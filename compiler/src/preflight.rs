//! Validate scene documents, packaged references, and project behaviors.

use std::{
	cell::OnceCell,
	collections::{BTreeMap, HashMap, HashSet},
	sync::Arc,
};

use engine_core::{
	asset_catalog::AssetCatalog,
	game_session::GameSession,
	scene_catalog::{SceneDescriptor, SceneId},
	scene_data::SceneData,
};

use super::{
	PackageAsset, Path, PathBuf, PreparedProject, ProjectData, Read, checked_asset_path,
	dependencies::{self, ScriptInputs},
	export_inputs::ExportInputs,
	fs,
};

const MAX_SCENE_REPORT_BYTES: usize = 16 * 1024;
pub(super) const OMISSION_NOTICE: &str = "\nFurther scene diagnostics omitted.";

/// Validate mesh rendering settings using the same catalog path as export.
pub fn validate_mesh_visibility(asset_root: &Path, project: &ProjectData) -> Result<(), String> {
	project.visibility.validate()?;
	if project.visibility.is_empty() {
		return Ok(());
	}
	dependencies::validate_mesh_visibility(project, &canonical_asset_root(asset_root)?)
}

pub fn prepare_project(
	project: &ProjectData,
	asset_root: &Path,
) -> Result<PreparedProject, String> {
	prepare(project, asset_root, ScriptInputs::Authored)
}

/// Compute replay identity from the installed artifacts. Never invoke rustc in the Player.
pub fn packaged_playable_fingerprint(
	project: &ProjectData,
	asset_root: &Path,
) -> Result<[u8; 32], String> {
	prepare(project, asset_root, ScriptInputs::Packaged)?.playable_fingerprint()
}

fn prepare(
	project: &ProjectData,
	asset_root: &Path,
	scripts: ScriptInputs,
) -> Result<PreparedProject, String> {
	project.validate()?;
	crate::project_gameplay::resolve(project)?;
	let asset_root = canonical_asset_root(asset_root)?;
	let dependencies::DependencySnapshot {
		files,
		source_files,
		generated_files,
		catalog_source,
		catalog_output,
	} = dependencies::prepare(project, &asset_root, scripts)?;

	validate_catalog_snapshot(project, &asset_root, &files, Some(&generated_files))?;
	let export_inputs = ExportInputs::prepare(project, &asset_root, matches!(scripts, ScriptInputs::Packaged), &files)?;

	let total_bytes = files.iter().map(|entry| entry.bytes).sum();
	Ok(PreparedProject {
		project: project.clone(),
		asset_root,
		files,
		source_files,
		generated_files,
		total_bytes,
		catalog_source,
		catalog_output,
		export_inputs,
	})
}

fn canonical_asset_root(asset_root: &Path) -> Result<PathBuf, String> {
	let metadata = fs::symlink_metadata(asset_root).map_err(|error| error.to_string())?;
	if crate::export_inputs::is_link(&metadata) || !metadata.is_dir() {
		return Err("Asset root must be a directory without symbolic links".into());
	}
	asset_root.canonicalize().map_err(|error| error.to_string())
}

#[cfg(test)]
pub(super) fn read_authored_scene(root: &Path, relative: &str) -> Result<SceneData, String> {
	engine_core::scene_data::validate_model_path(relative)?;
	let root = root.canonicalize().map_err(|e| e.to_string())?;
	let path = checked_asset_path(&root, Path::new(relative)).map_err(|e| e.to_string())?;

	read_scene_file(&path)
}

pub(super) fn scene_error(entry: &SceneDescriptor, cause: String) -> String {
	format!(
		"Scene {:?} ({:?}): {cause}",
		entry.id().as_str(),
		entry.asset_path()
	)
}

pub(super) fn validate_catalog_scenes(
	project: &ProjectData,
	root: &Path,
	files: &[PackageAsset],
) -> Result<(), String> {
	validate_catalog_snapshot(project, root, files, None)
}

fn validate_catalog_snapshot(
	project: &ProjectData,
	root: &Path,
	files: &[PackageAsset],
	generated: Option<&BTreeMap<PathBuf, Vec<u8>>>,
) -> Result<(), String> {
	// Keep one validated project and target index for this immutable catalog pass.
	project.validate()?;
	let source = if let Some(files) = generated {
		let modules = files
			.iter()
			.filter(|(path, _)| {
				path.starts_with("script-compiled")
					|| path.as_path() == Path::new(gameplay_catalog::project_gameplay::ARTIFACT)
			})
			.map(|(path, bytes)| (path.clone(), bytes.clone()))
			.collect();
		crate::project_gameplay::project_scripts::ScriptSource::Prepared(Arc::new(modules))
	} else {
		crate::project_gameplay::project_scripts::ScriptSource::Packaged
	};
	let factory = crate::project_gameplay::project_resolver(root, source)(project)?;
	let project = Arc::new(project.clone());
	let mut targets: HashMap<&SceneId, Vec<&engine_core::EntityKey>> = HashMap::new();
	for behavior in &project.behaviors {
		targets
			.entry(&behavior.scene_id)
			.or_default()
			.push(behavior.entity());
	}
	let packaged: HashSet<&Path> = files.iter().map(|asset| asset.relative.as_path()).collect();
	let catalog = OnceCell::new();

	let mut report = String::new();
	let mut truncated = false;

	let region_worlds: HashMap<_, _> = project
		.world_regions
		.iter()
		.map(|region| (&region.scene, &region.world))
		.collect();
	let region_roots: HashSet<_> = region_worlds.values().copied().collect();
	let mut entity_owners = HashMap::<_, HashMap<engine_core::EntityKey, &SceneId>>::new();
	for entry in ordered_scenes(&project) {
		let keys = targets.get(entry.id()).map_or(&[][..], Vec::as_slice);
		let result = validate_catalog_scene(keys, root, entry, &packaged, generated, &catalog)
			.and_then(|scene| {
				project
					.validate_scene_routes_for(entry.id(), &scene)
					.map_err(|cause| scene_error(entry, cause))?;
				project
					.sequences
					.validate_scene(entry.id(), &scene)
					.map_err(|cause| scene_error(entry, cause))?;
				project
					.validate_region_document(entry.id(), &scene)
					.map_err(|cause| scene_error(entry, cause))?;
				project
					.validate_world_lod_proxies(entry.id(), &scene)
					.map_err(|cause| scene_error(entry, cause))?;
				let region = region_worlds.get(entry.id()).copied();
				if let Some(world) =
					region.or_else(|| region_roots.contains(entry.id()).then_some(entry.id()))
				{
					let owners = entity_owners.entry(world).or_default();
					for entity in &scene.entities {
						if let Some(prior) = owners.insert(entity.key.clone(), entry.id()) {
							return Err(scene_error(
								entry,
								format!(
									"World {} entity {} is also declared in scene {}",
									world.as_str(),
									entity.key.as_str(),
									prior.as_str()
								),
							));
						}
					}
				}
				if region.is_some() {
					return Ok(());
				}
				for actor in &scene.entities {
					if let Some(component) = &actor.animator {
						bridge::animator_graph::prepare_actor(
							root,
							&project,
							entry.id(),
							&scene,
							actor,
							&component.settings,
						)
						.map_err(|error| {
							scene_error(
								entry,
								format!("Animator on {:?}: {error}", actor.key.as_str()),
							)
						})?;
					}
				}
				let terrain_root = root.to_path_buf();
				let mut game = GameSession::with_factory_for_scene_and_terrain(
					Arc::clone(&project),
					entry.id().clone(),
					Arc::new(scene),
					Arc::clone(&factory),
					Some(Arc::new(move |_, scene| {
						bridge::terrain_asset::prepare_colliders(&terrain_root, scene)
					})),
				)
				.map_err(|cause| scene_error(entry, cause))?;
				let animator_root = root.to_path_buf();
				game.set_animator_resolver(Arc::new(move |project, id, scene| {
					bridge::animator_graph::prepare_scene(&animator_root, project, id, scene)
				}))
				.map_err(|cause| scene_error(entry, cause))?;
				game.active()
					.require_animators_ready()
					.map_err(|cause| scene_error(entry, cause))?;
				let animation_root = root.to_path_buf();
				game.set_animation_resolver(Arc::new(move |scene| {
					bridge::animation_asset::prepare_scene(&animation_root, scene)
				}))
				.map_err(|cause| scene_error(entry, cause))?;
				let material_root = root.to_path_buf();
				let input_root = root.to_path_buf();
				game.set_material_resolver(Arc::new(move |scene| bridge::material_asset::prepare_scene(&material_root, scene)))
				.map_err(|cause| scene_error(entry, cause))?;
				game.set_input_actions_resolver(Arc::new(move |scene| {
					bridge::input_actions::load_scene(&input_root, scene)
				}))
				.map_err(|cause| scene_error(entry, cause))?;
				let controls_root = root.to_path_buf();
				game.set_control_graph_resolver(Arc::new(move |project, scene, input| {
					bridge::controls_graph::prepare_scene(&controls_root, project, scene, input)
				}))
				.map_err(|cause| scene_error(entry, cause))?;
				game.active()
					.require_control_graph_ready()
					.map_err(|cause| scene_error(entry, cause))
			});
		if let Err(error) = result {
			append_scene_error(&mut report, &error, &mut truncated);
		}
	}

	for lod in &project.world_lods {
		if let Some(detail) = &lod.detail
			&& entity_owners
			.get(&lod.world)
			.is_none_or(|owners| !owners.contains_key(detail))
		{
			append_scene_error(
				&mut report,
				&format!(
					"World {} has no detail entity {}",
					lod.world.as_str(),
					detail.as_str()
				),
				&mut truncated,
			);
		}
	}

	if report.is_empty() {
		Ok(())
	} else {
		Err(report)
	}
}

fn validate_model_references(
	scene: &SceneData,
	root: &Path,
	packaged: &HashSet<&Path>,
	catalog: &OnceCell<Result<AssetCatalog, String>>,
) -> Result<(), String> {
	let mut checked = HashSet::new();
	// One immutable catalog view per validation pass, initialized at the same
	// point in scene validation so earlier scene/behavior errors retain priority.
	let catalog = catalog
		.get_or_init(|| dependencies::read_catalog(root))
		.as_ref()
		.map_err(Clone::clone)?;

	for entity in scene.entities.iter().filter(|entity| entity.renderable) {
		let resolved = catalog.resolve_mesh_reference(&entity.model_reference()?)?;
		let model_path =
			resolved.map_or(entity.model_path.as_str(), |(asset, _)| asset.path.as_str());
		if !checked.insert(model_path) {
			continue;
		}

		let relative = Path::new(model_path);
		let supported = relative
			.extension()
			.and_then(|value| value.to_str())
			.is_some_and(|extension| {
				extension.eq_ignore_ascii_case("gltf") || extension.eq_ignore_ascii_case("glb")
			});

		if !supported {
			return Err(format!(
				"Renderable model '{}' must use glTF (.gltf or .glb)",
				entity.model_path
			));
		}

		prepared_asset_path(root, relative, packaged)
			.map_err(|error| format!("Model '{}' preflight failed: {error}", entity.model_path))?;
	}

	Ok(())
}

fn validate_catalog_scene(
	targets: &[&engine_core::EntityKey],
	root: &Path,
	entry: &SceneDescriptor,
	packaged: &HashSet<&Path>,
	generated: Option<&BTreeMap<PathBuf, Vec<u8>>>,
	catalog: &OnceCell<Result<AssetCatalog, String>>,
) -> Result<SceneData, String> {
	let path = prepared_asset_path(root, Path::new(entry.asset_path()), packaged)
		.map_err(|cause| scene_error(entry, cause))?;
	let scene =
		if let Some(bytes) = generated.and_then(|data| data.get(path.strip_prefix(root).ok()?)) {
			std::str::from_utf8(bytes)
				.map_err(|error| error.to_string())
				.and_then(SceneData::from_json)
		} else {
			read_scene_file(&path)
		}
		.map_err(|cause| scene_error(entry, cause))?;

	// read_scene_file parses and validates the document before returning it.
	// Only cross-document target membership remains to check here.
	if !targets.is_empty() {
		let keys: HashSet<_> = scene.entities.iter().map(|entity| &entity.key).collect();
		for (index, target) in targets.iter().enumerate() {
			if !keys.contains(target) {
				return Err(scene_error(
					entry,
					format!(
						"Behavior {index} targets missing entity {:?}",
						target.as_str()
					),
				));
			}
		}
	}

	validate_model_references(&scene, root, packaged, catalog)
		.map_err(|cause| scene_error(entry, cause))?;

	Ok(scene)
}

pub(super) fn ordered_scenes(project: &ProjectData) -> Vec<&SceneDescriptor> {
	let mut scenes: Vec<_> = project.scenes.iter().collect();

	scenes.sort_by(|a, b| a.id().as_str().cmp(b.id().as_str()));

	scenes
}

pub(super) fn append_scene_error(report: &mut String, error: &str, truncated: &mut bool) {
	if *truncated {
		return;
	}

	// Keep space for the notice, including its leading newline.
	let content_limit = MAX_SCENE_REPORT_BYTES - OMISSION_NOTICE.len();
	let remaining = content_limit.saturating_sub(report.len());
	let separator = if report.is_empty() { "" } else { "\n" };

	if separator.len() + error.len() <= remaining {
		report.push_str(separator);
		report.push_str(error);
		return;
	}

	// Append as much of this error as fits.
	if remaining >= separator.len() {
		report.push_str(separator);

		let mut end = remaining - separator.len();

		while !error.is_char_boundary(end) {
			end -= 1;
		}

		report.push_str(&error[..end]);
	}

	report.push_str(OMISSION_NOTICE);
	*truncated = true;
}

pub(super) fn prepared_asset_path(
	root: &Path,
	relative: &Path,
	packaged: &HashSet<&Path>,
) -> Result<PathBuf, String> {
	let path = checked_asset_path(root, relative).map_err(|error| error.to_string())?;
	if !fs::metadata(&path)
		.map_err(|error| error.to_string())?
		.is_file()
	{
		return Err("Asset must be a regular file".into());
	}
	let canonical_relative = path.strip_prefix(root).map_err(|error| error.to_string())?;
	if !packaged.contains(canonical_relative) {
		return Err("Asset is absent from the prepared asset snapshot".into());
	}
	Ok(path)
}

pub(super) fn read_scene_file(path: &Path) -> Result<SceneData, String> {
	// Read and parse the already-resolved file.
	let file = fs::File::open(path).map_err(|e| e.to_string())?;
	let mut json = String::new();

	file.take(engine_core::scene_data::MAX_SCENE_BYTES as u64 + 1)
		.read_to_string(&mut json)
		.map_err(|e| e.to_string())?;

	engine_core::scene_data::parse_json(&json).map(|parsed| parsed.data)
}

#[cfg(test)]
#[path = "../tests/unit/tests_preflight_catalog.rs"]
mod tests;
