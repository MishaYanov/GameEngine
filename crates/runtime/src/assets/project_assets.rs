//! Bounded authoring asset transactions. Preparation never replaces live files.
//! Publication is failure-atomic (not a crash-atomic multi-file database).
use crate::scene_io::paths::is_linked;
use engine_core::{
	asset_catalog::{
		AssetCatalog, AssetId, AssetKind, CATALOG_FILE, MAX_CATALOG_BYTES, MeshSubassetId,
		PersistentAsset,
	},
	asset_registry::AssetRef,
	editor::PrefabData,
	linked_prefab::PrefabVariant,
	scene_data::validate_model_path,
};
use sha2::{Digest, Sha256};
use std::{
	collections::HashSet,
	fs::{self, OpenOptions},
	io::{Read, Write},
	path::{Path, PathBuf},
};

mod animation_clip;
mod animator;
mod audio_clip;
mod biome;
mod catalog_lock;
mod controls_graph;
mod glb_pack;
mod input_actions;
mod material_asset;
mod mesh_source;
mod migration;
mod particle_sprite;
mod prefab;
mod primitive;
mod revisions;
mod script;
mod sky_panorama;
mod terrain;
mod ui_document;
mod water;
mod world_builder;
pub use world_builder::WorldAssets;

pub use animation_clip::{prepare_animation_clip, read_animation_clip};
pub use bridge::runtime_prefab::{ResolvedPrefabSource, ResolvedPrefabVariant, load_source as load_prefab_source, load_source_for_authoring as load_prefab_source_for_authoring, variant_fingerprint};
pub use animator::prepare_animator;
use audio_clip::prepare_binary_import;
pub use audio_clip::{load_audio_clip, prepare_audio_clip_import};
pub use biome::prepare_biome_revision;
pub use controls_graph::prepare_control_graph;
pub use glb_pack::{
	MAX_STATIC_GLB_PACK_FILES, ReviewedStaticGlbPack, StaticGlbPackPreset, StaticGlbPackReview,
	StaticGlbPackRow, review_static_glb_pack,
};
pub use input_actions::{active_input_actions, load_input_actions, prepare_input_actions};
pub use material_asset::prepare_material;
use mesh_source::{hydrate_legacy_meshes, signatures};
pub use migration::{migrate_catalog, migrate_project_catalog};
pub use particle_sprite::prepare_particle_sprite_import;
pub use revisions::PreparedAssetRevisions;
use prefab::prefab_dependencies;
pub use primitive::{
	PreparedPrimitive, prepare_canopy_model, prepare_primitive, prepare_trail_model,
};
pub use script::prepare_rust_script;
pub use sky_panorama::{prepare_sky_panorama_import, read_sky_panorama};
pub use terrain::{PreparedTerrainRevisions, prepare_drainage_revision, prepare_terrain_revisions};
pub use ui_document::prepare_ui_document;
pub use water::prepare_water_revision;

pub fn prepare_probe_grid_revision(asset_root: &Path, grid: &engine_core::probe_grid::ProbeGrid) -> Result<PreparedAssetRevisions, String> {
	let bytes = grid.to_bytes();
	let mut prepared = PreparedAssetRevisions::new(asset_root)?;
	let entry = prepared.record(AssetKind::ProbeGrid, Vec::new(), &bytes)?;
	prepared.push_validated(entry, bytes)?;
	Ok(prepared)
}

const MAX_SOURCE: usize = 64 * 1024 * 1024;
fn asset_byte_limit(kind: AssetKind) -> usize {
	if kind == AssetKind::Material {
		return engine_core::material::definition::MAX_BYTES;
	}
	if kind == AssetKind::UiDocument {
		return engine_core::ui_document::MAX_BYTES;
	}
	if kind == AssetKind::RustScript {
		return engine_core::components::MAX_RUST_SCRIPT_BYTES;
	}
	if kind == AssetKind::SkyPanorama {
		return engine_core::components::MAX_SKY_PANORAMA_FILE_BYTES;
	}
	if kind == AssetKind::AudioClip {
		engine_core::audio_clip::MAX_AUDIO_CLIP_WAV_BYTES
	} else {
		MAX_SOURCE
	}
}
pub fn fingerprint(bytes: &[u8]) -> String {
	format!("{:x}", Sha256::digest(bytes))
}
fn read(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
	let metadata = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
	if !metadata.is_file() || is_linked(&metadata) || metadata.len() > limit as u64 {
		return Err("Asset must be a regular file within its byte limit".into());
	}
	read_bounded(fs::File::open(path).map_err(|e| e.to_string())?, limit)
}

fn read_bounded(file: fs::File, limit: usize) -> Result<Vec<u8>, String> {
	let mut bytes = Vec::new();
	file.take(limit as u64 + 1)
		.read_to_end(&mut bytes)
		.map_err(|e| e.to_string())?;
	if bytes.len() > limit {
		return Err("Asset grew beyond its byte limit".into());
	}
	Ok(bytes)
}
fn root(path: &Path) -> Result<PathBuf, String> {
	let metadata = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
	if !metadata.is_dir() || is_linked(&metadata) {
		return Err("Asset root must be a directory without symbolic links".into());
	}
	path.canonicalize().map_err(|e| e.to_string())
}
/// Validate each existing path component, including the final leaf. New targets
/// require an existing parent; imports never create an arbitrary directory tree.
pub fn asset_path(asset_root: &Path, relative: &str, must_exist: bool) -> Result<PathBuf, String> {
	validate_model_path(relative)?;
	let asset_root = root(asset_root)?;
	let mut path = asset_root.clone();
	for component in Path::new(relative).components() {
		path.push(component);
		if let Ok(metadata) = fs::symlink_metadata(&path)
			&& is_linked(&metadata)
		{
			return Err("Asset paths must not contain symbolic links".into());
		}
	}
	let parent = path
		.parent()
		.ok_or("Asset needs a parent")?
		.canonicalize()
		.map_err(|e| e.to_string())?;
	if !parent.starts_with(&asset_root) {
		return Err("Asset path escapes its root".into());
	}
	if must_exist {
		let resolved = path.canonicalize().map_err(|e| e.to_string())?;
		if !resolved.starts_with(&asset_root) {
			return Err("Asset path escapes its root".into());
		}
		Ok(resolved)
	} else {
		Ok(path)
	}
}
fn catalog_bytes(asset_root: &Path) -> Result<Option<Vec<u8>>, String> {
	let path = asset_root.join(CATALOG_FILE);
	match fs::symlink_metadata(&path) {
		Ok(_) => read(&path, MAX_CATALOG_BYTES).map(Some),
		Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
		Err(e) => Err(e.to_string()),
	}
}
pub fn load_catalog(asset_root: &Path) -> Result<AssetCatalog, String> {
	let asset_root = root(asset_root)?;
	decode_catalog(catalog_bytes(&asset_root)?.as_deref())
}

fn decode_catalog(bytes: Option<&[u8]>) -> Result<AssetCatalog, String> {
	match bytes {
		Some(bytes) => AssetCatalog::from_json(std::str::from_utf8(bytes).map_err(|e| e.to_string())?),
		None => Ok(AssetCatalog::default()),
	}
}

pub fn is_recorded_glb_source(asset: &PersistentAsset, source: &Path) -> bool {
	asset.kind == AssetKind::Model
		&& asset.path.to_ascii_lowercase().ends_with(".glb")
		&& asset.source_path.as_deref().is_some_and(|path| Path::new(path) == source)
}
pub(super) fn warm_model_path(asset_root: &Path, relative: &str) -> Result<PathBuf, String> {
	validate_model_path(relative)?;
	let asset_root = root(asset_root)?;
	crate::scene_io::paths::resolve_from_canonical_root(&asset_root, Path::new(relative))
}

pub(super) fn open_warm_file(path: &Path) -> std::io::Result<fs::File> {
	if is_linked(&fs::symlink_metadata(path)?) {
		return Err(std::io::Error::other(
			"Warm source must be an ordinary file",
		));
	}
	let mut options = OpenOptions::new();
	options.read(true);
	#[cfg(unix)]
	{
		use std::os::unix::fs::OpenOptionsExt;
		options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
	}
	#[cfg(windows)]
	{
		use std::os::windows::fs::OpenOptionsExt;
		use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
		options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
	}
	let file = options.open(path)?;
	let metadata = file.metadata()?;
	if !metadata.is_file() || is_linked(&metadata) {
		return Err(std::io::Error::other(
			"Warm source must be an ordinary file",
		));
	}
	Ok(file)
}

pub(super) fn load_catalog_for_warming(
	asset_root: &Path,
	budget: &mut super::import_budget::ImportBudget<'_>,
) -> Result<AssetCatalog, String> {
	let path = warm_model_path(asset_root, CATALOG_FILE)?;
	let bytes = budget
		.read_file_at_most(&path, MAX_CATALOG_BYTES)
		.map_err(|e| e.to_string())?;
	budget.preflight_json(&bytes).map_err(|e| e.to_string())?;
	AssetCatalog::from_json(std::str::from_utf8(&bytes).map_err(|e| e.to_string())?)
}

pub fn resolve_asset(asset_root: &Path, reference: &AssetRef) -> Result<AssetRef, String> {
	resolve_asset_with_model(asset_root, reference, &mut None, |_| ())
		.map(|(reference, ())| reference)
}

pub(super) fn resolve_asset_with_model<T>(
	asset_root: &Path,
	reference: &AssetRef,
	catalog: &mut Option<AssetCatalog>,
	use_model: impl FnOnce(Option<&PersistentAsset>) -> T,
) -> Result<(AssetRef, T), String> {
	reference.validate()?;
	let catalog = match catalog {
		Some(catalog) => catalog,
		vacant => vacant.insert(load_catalog(asset_root)?),
	};
	match catalog.resolve_mesh_reference(reference)? {
		Some((asset, index)) => {
			let physical_index =
				(reference.mesh_index.is_some() || reference.mesh_id.is_some()).then_some(index);
			Ok((
				AssetRef::new(&asset.path, physical_index)?
					.with_asset_id(Some(asset.id.clone()))
					.with_mesh_id(reference.mesh_id.clone()),
				use_model(Some(asset)),
			))
		}
		None => Ok((reference.clone(), use_model(None))),
	}
}
fn unique(asset_root: &Path, suffix: &str) -> PathBuf {
	asset_root.join(format!(
		".engine-asset-{}.{suffix}",
		AssetId::generate().as_str()
	))
}
fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
	let mut file = OpenOptions::new()
		.write(true)
		.create_new(true)
		.open(path)
		.map_err(|e| e.to_string())?;
	let result = file.write_all(bytes).and_then(|_| file.sync_all());
	drop(file);
	if let Err(error) = result {
		let _ = fs::remove_file(path);
		return Err(error.to_string());
	}
	Ok(())
}
pub(crate) fn install_new(source: &Path, target: &Path) -> Result<(), String> {
	// MoveFileExW without REPLACE_EXISTING publishes exclusively on volumes that
	// do not support hard links. std::fs::rename may replace an existing target.
	#[cfg(windows)]
	{
		use std::os::windows::ffi::OsStrExt;
		let source: Vec<_> = source.as_os_str().encode_wide().chain(Some(0)).collect();
		let target: Vec<_> = target.as_os_str().encode_wide().chain(Some(0)).collect();
		let result = unsafe {
			windows_sys::Win32::Storage::FileSystem::MoveFileExW(
				source.as_ptr(),
				target.as_ptr(),
				0,
			)
		};
		if result == 0 {
			Err(std::io::Error::last_os_error().to_string())
		} else {
			Ok(())
		}
	}
	#[cfg(not(windows))]
	{
		fs::hard_link(source, target).map_err(|e| e.to_string())
	}
}
pub struct PreparedAssetChange {
	root: PathBuf,
	operation_id: String,
	candidate: PathBuf,
	destination: String,
	original_catalog: Option<Vec<u8>>,
	original_asset: Option<(PathBuf, String)>,
	catalog: AssetCatalog,
	asset: PersistentAsset,
	reimport: bool,
}
impl PreparedAssetChange {
	/// Captured disk state to compare with an editor draft opened earlier.
	pub fn previous_fingerprint(&self) -> Option<&str> {
		self.original_asset
			.as_ref()
			.map(|(_, fingerprint)| fingerprint.as_str())
	}
	pub fn operation_id(&self) -> &str {
		&self.operation_id
	}
	pub fn candidate_path(&self) -> &Path {
		&self.candidate
	}
	pub fn destination_path(&self) -> &str {
		&self.destination
	}
	pub fn asset(&self) -> &PersistentAsset {
		&self.asset
	}
	pub fn is_reimport(&self) -> bool {
		self.reimport
	}
	/// Ensure the reviewed source and destination still resolve to this asset in the captured catalog.
	pub fn validate_reviewed_glb_source(&self, source: &Path, destination: &str) -> Result<(), String> {
		if !self.reimport || self.destination != destination {
			return Err("The asset destination changed after review. Review the pack again.".into());
		}
		let catalog = decode_catalog(self.original_catalog.as_deref())?;
		let mut matching = catalog.assets.iter().filter(|asset| is_recorded_glb_source(asset, source));
		if matching.next().is_none_or(|asset| asset.id != self.asset.id || asset.path != destination)
			|| matching.next().is_some()
		{
			return Err("The recorded source assignment changed after review. Review the pack again.".into());
		}
		Ok(())
	}

	/// Check again under the host workspace lock, after CPU/GPU preparation.
	pub fn validate_current(&self) -> Result<(), String> {
		if catalog_bytes(&self.root)? != self.original_catalog {
			return Err("Asset catalog changed while preparing the operation".into());
		}
		let byte_limit = asset_byte_limit(self.asset.kind);
		if let Some((path, expected)) = &self.original_asset
			&& fingerprint(&read(path, byte_limit)?) != *expected
		{
			return Err("Asset changed while preparing the operation".into());
		}
		if fingerprint(&read(&self.candidate, byte_limit)?) != self.asset.fingerprint {
			return Err("Prepared asset changed before publication".into());
		}
		if self.asset.kind == AssetKind::Material {
			material_asset::check_texture_revisions(self)?;
		}
		let destination = asset_path(&self.root, &self.destination, false)?;
		if !self.reimport && destination.exists() {
			return Err("Asset destination already exists".into());
		}
		Ok(())
	}
	pub fn publish(self) -> Result<PersistentAsset, String> {
		self.publish_with(install_new)
	}
	fn publish_with(
		self,
		install: impl FnMut(&Path, &Path) -> Result<(), String>,
	) -> Result<PersistentAsset, String> {
		self.install_with(install, |asset| Ok(asset.clone()))
	}

	/// Roll back the new file and catalog if the associated authoring edit is rejected.
	pub fn publish_new_with<T>(
		self,
		apply: impl FnOnce(&PersistentAsset) -> Result<T, String>,
	) -> Result<T, String> {
		if self.original_asset.is_some() || self.reimport {
			return Err("Only new assets can be published with an authoring edit".into());
		}
		self.install_with(install_new, apply)
	}

	fn install_with<T>(
		self,
		mut install: impl FnMut(&Path, &Path) -> Result<(), String>,
		apply: impl FnOnce(&PersistentAsset) -> Result<T, String>,
	) -> Result<T, String> {
		let _publication = catalog_lock::lock_catalog(&self.root)?;
		self.validate_current()?;
		let byte_limit = asset_byte_limit(self.asset.kind);
		let target = asset_path(&self.root, &self.destination, false)?;
		let catalog_path = self.root.join(CATALOG_FILE);
		let catalog_temp = unique(&self.root, "catalog.tmp");
		write_new(&catalog_temp, self.catalog.to_json()?.as_bytes())?;
		let backup = unique(&self.root, "previous.tmp");
		let catalog_backup = unique(&self.root, "catalog-previous.tmp");
		let mut target_saved = false;
		let mut target_installed = false;
		let mut catalog_saved = false;
		let mut catalog_installed = false;
		let result = (|| {
			// Move retains the old path until both publications have succeeded.
			if self.reimport {
				fs::rename(&target, &backup).map_err(|e| e.to_string())?;
				target_saved = true;
				let expected = &self
					.original_asset
					.as_ref()
					.ok_or("Replacement source is unavailable")?
					.1;
				if fingerprint(&read(&backup, byte_limit)?) != *expected {
					return Err("Asset changed at the publication boundary".into());
				}
			}
			// Exclusive publication never replaces a concurrently created target.
			install(&self.candidate, &target)?;
			target_installed = true;
			if let Some(expected) = &self.original_catalog {
				fs::rename(&catalog_path, &catalog_backup).map_err(|e| e.to_string())?;
				catalog_saved = true;
				if read(&catalog_backup, MAX_CATALOG_BYTES)? != *expected {
					return Err("Asset catalog changed at the publication boundary".into());
				}
			}
			install(&catalog_temp, &catalog_path)?;
			catalog_installed = true;
			if !self.reimport
				&& let Some((old, expected)) = &self.original_asset
			{
				if fingerprint(&read(old, byte_limit)?) != *expected {
					return Err("Moved asset changed at the publication boundary".into());
				}
				fs::remove_file(old).map_err(|e| e.to_string())?;
			}
			apply(&self.asset)
		})();
		if let Err(error) = result {
			let mut failures = Vec::new();
			if catalog_installed && let Err(e) = fs::remove_file(&catalog_path) {
				failures.push(e.to_string());
			}
			if catalog_saved && let Err(e) = install_new(&catalog_backup, &catalog_path) {
				failures.push(e);
			}
			if target_installed && let Err(e) = fs::remove_file(&target) {
				failures.push(e.to_string());
			}
			if target_saved && let Err(e) = install_new(&backup, &target) {
				failures.push(e);
			}
			let _ = fs::remove_file(&catalog_temp);
			return Err(if failures.is_empty() {
				error
			} else {
				format!(
					"{error}; rollback needs recovery (asset backup {}, catalog backup {}): {}",
					backup.display(),
					catalog_backup.display(),
					failures.join("; ")
				)
			});
		}
		let _ = fs::remove_file(&catalog_temp);
		let _ = fs::remove_file(&catalog_backup);
		let _ = fs::remove_file(&backup);
		result
	}
}
impl Drop for PreparedAssetChange {
	fn drop(&mut self) {
		let _ = fs::remove_file(&self.candidate);
	}
}
enum AssetInput<'a> {
	External(&'a Path),
	Picker(&'a Path),
	Move(&'a Path),
}

fn prepare(
	asset_root: &Path,
	input: AssetInput<'_>,
	destination: &str,
	previous: Option<&PersistentAsset>,
	used: &HashSet<usize>,
	stable: &HashSet<MeshSubassetId>,
) -> Result<PreparedAssetChange, String> {
	let asset_root = root(asset_root)?;
	validate_model_path(destination)?;
	let move_asset = matches!(input, AssetInput::Move(_));
	if !destination.to_ascii_lowercase().ends_with(".glb") && !move_asset {
		return Err("Imported model destination must use .glb".into());
	}
	let original_catalog = catalog_bytes(&asset_root)?;
	let mut catalog = decode_catalog(original_catalog.as_deref())?;
	if previous.is_some_and(|old| catalog.by_id(&old.id) != Some(old)) {
		return Err("Asset metadata changed while preparing the operation".into());
	}
	if catalog
		.by_path(destination)
		.is_some_and(|asset| previous.is_none_or(|old| old.id != asset.id) || move_asset)
	{
		return Err("Destination is reserved by an asset or historical alias".into());
	}
	let target = asset_path(&asset_root, destination, false)?;
	if (previous.is_none() || move_asset) && target.exists() {
		return Err("Asset destination already exists".into());
	}
	let bytes = match previous {
		Some(old) if old.kind == AssetKind::AudioClip => {
			load_audio_clip(&asset_root, old)?.into_wav()
		}
		Some(old) if old.kind == AssetKind::SkyPanorama => read_sky_panorama(&asset_root, old)?.0,
		_ => match input {
			AssetInput::Picker(source) => glb_pack::read_source(source, MAX_SOURCE)?,
			AssetInput::External(source) | AssetInput::Move(source) => read(source, MAX_SOURCE)?,
		},
	};
	let source = match input {
		AssetInput::Picker(path) | AssetInput::External(path) | AssetInput::Move(path) => path,
	};
	let candidate = unique(&asset_root, "candidate.tmp");
	write_new(&candidate, &bytes)?;
	let result = (|| {
		let meshes = if move_asset {
			previous
				.ok_or("Move requires an existing asset")?
				.meshes
				.clone()
		} else {
			mesh_source::embedded_glb_signatures(&bytes, false)?
		};
		let mut asset = PersistentAsset {
			id: previous.map_or_else(AssetId::generate, |old| old.id.clone()),
			path: destination.into(),
			kind: previous.map_or(AssetKind::Model, |old| old.kind),
			aliases: previous.map_or_else(Vec::new, |old| old.aliases.clone()),
			revision: previous.map_or(Ok(1), |old| {
				old.revision
					.checked_add(1)
					.ok_or("Asset revision exhausted")
			})?,
			fingerprint: fingerprint(&bytes),
			bytes: bytes.len() as u64,
			source_path: Some(source.to_string_lossy().into_owned()),
			meshes,
			dependencies: previous.map_or_else(Vec::new, |old| old.dependencies.clone()),
		};
		let original_asset = previous
			.map(|old| {
				Ok::<_, String>((
					asset_path(&asset_root, &old.path, true)?,
					old.fingerprint.clone(),
				))
			})
			.transpose()?;
		if let Some(old) = previous {
			if move_asset {
				asset.aliases.push(old.path.clone());
				asset.source_path = old.source_path.clone();
			} else {
				let mut old = old.clone();
				if old.fingerprint != asset.fingerprint {
					mesh_source::check_character_reimport(&asset_root, &old, &bytes)?;
					hydrate_legacy_meshes(&asset_root, &mut old)?;
				}
				old.preserve_mesh_ids(&mut asset, used)?;
				let retained: HashSet<_> = asset
					.meshes
					.iter()
					.filter_map(|mesh| mesh.identity.as_ref().map(|identity| &identity.id))
					.collect();
				if let Some(missing) = stable.iter().find(|id| !retained.contains(*id)) {
					return Err(format!(
						"Reimport would remove or ambiguously replace referenced mesh identity {}",
						missing.as_str()
					));
				}
			}
		}
		catalog.replace(asset.clone())?;
		Ok(PreparedAssetChange {
			root: asset_root,
			operation_id: AssetId::generate().as_str().into(),
			candidate: candidate.clone(),
			destination: destination.into(),
			original_catalog,
			original_asset,
			catalog,
			asset,
			reimport: previous.is_some() && !move_asset,
		})
	})();
	if result.is_err() {
		let _ = fs::remove_file(candidate);
	}
	result
}
pub fn prepare_import(
	asset_root: &Path,
	source: &Path,
	destination: &str,
) -> Result<PreparedAssetChange, String> {
	prepare_new_model(asset_root, AssetInput::External(source), destination)
}

/// Import the exact canonical path granted by the native file chooser.
pub fn prepare_picked_glb_import(
	asset_root: &Path,
	source: &Path,
	destination: &str,
) -> Result<PreparedAssetChange, String> {
	prepare_new_model(asset_root, AssetInput::Picker(source), destination)
}

fn prepare_new_model(
	asset_root: &Path,
	input: AssetInput<'_>,
	destination: &str,
) -> Result<PreparedAssetChange, String> {
	prepare(
		asset_root,
		input,
		destination,
		None,
		&HashSet::new(),
		&HashSet::new(),
	)
}
pub fn prepare_reimport(
	asset_root: &Path,
	id: &AssetId,
	source: Option<&Path>,
	expected_fingerprint: &str,
	used_meshes: &HashSet<usize>,
) -> Result<PreparedAssetChange, String> {
	prepare_reimport_with_references(
		asset_root,
		id,
		source,
		expected_fingerprint,
		used_meshes,
		&HashSet::new(),
	)
}

/// Require older numeric slots and explicitly authored mesh identities to
/// survive before a candidate can replace the current model.
pub fn prepare_reimport_with_references(
	asset_root: &Path,
	id: &AssetId,
	source: Option<&Path>,
	expected_fingerprint: &str,
	used_meshes: &HashSet<usize>,
	stable_meshes: &HashSet<MeshSubassetId>,
) -> Result<PreparedAssetChange, String> {
	prepare_model_reimport(
		asset_root,
		id,
		AssetInput::External(source.ok_or("Choose a reimport source")?),
		expected_fingerprint,
		used_meshes,
		stable_meshes,
	)
}

/// Revalidate the native chooser path on every review, apply and retry.
pub fn prepare_picked_glb_reimport(
	asset_root: &Path,
	id: &AssetId,
	source: &Path,
	expected_fingerprint: &str,
	used_meshes: &HashSet<usize>,
	stable_meshes: &HashSet<MeshSubassetId>,
) -> Result<PreparedAssetChange, String> {
	prepare_model_reimport(
		asset_root,
		id,
		AssetInput::Picker(source),
		expected_fingerprint,
		used_meshes,
		stable_meshes,
	)
}

fn prepare_model_reimport(
	asset_root: &Path,
	id: &AssetId,
	input: AssetInput<'_>,
	expected_fingerprint: &str,
	used_meshes: &HashSet<usize>,
	stable_meshes: &HashSet<MeshSubassetId>,
) -> Result<PreparedAssetChange, String> {
	let catalog = load_catalog(asset_root)?;
	let old = catalog.by_id(id).ok_or("Asset identity is unavailable")?;
	if old.kind != AssetKind::Model || old.fingerprint != expected_fingerprint {
		return Err("Asset fingerprint changed; refresh before reimporting".into());
	}
	prepare(
		asset_root,
		input,
		&old.path,
		Some(old),
		used_meshes,
		stable_meshes,
	)
}
pub fn prepare_move(
	asset_root: &Path,
	id: &AssetId,
	destination: &str,
) -> Result<PreparedAssetChange, String> {
	let catalog = load_catalog(asset_root)?;
	let old = catalog.by_id(id).ok_or("Asset identity is unavailable")?;
	// External-buffer .gltf moves require rewriting dependencies. Keep supported
	// authoring moves explicit and safe: self-contained imported GLBs only.
	let source = asset_path(asset_root, &old.path, true)?;
	match old.kind {
		AssetKind::Model => {
			if !old.path.to_ascii_lowercase().ends_with(".glb")
				|| !destination.to_ascii_lowercase().ends_with(".glb")
			{
				return Err(
					"Supported model moves require self-contained .glb source and destination"
						.into(),
				);
			}
			signatures(&source, asset_root, true)?;
		}
		AssetKind::Prefab => {
			if !destination.to_ascii_lowercase().ends_with(".json") {
				return Err("Prefab files use .json".into());
			}
			load_prefab_source(asset_root, &old.path)?;
		}
		AssetKind::InputActions => {
			if !destination
				.to_ascii_lowercase()
				.ends_with(engine_core::input::INPUT_ACTION_MAP_SUFFIX)
			{
				return Err("Input Actions assets use .input-actions.json".into());
			}
			load_input_actions(asset_root, old)?;
		}
		AssetKind::AudioClip => {
			if !destination.to_ascii_lowercase().ends_with(".wav") {
				return Err("Audio Clip destinations use .wav".into());
			}
		}
		AssetKind::SkyPanorama => {
			if !destination.to_ascii_lowercase().ends_with(".png") {
				return Err("Sky Panorama destinations use .png".into());
			}
		}
		_ => return Err("This asset kind does not support moving".into()),
	}
	prepare(
		asset_root,
		AssetInput::Move(&source),
		destination,
		Some(old),
		&HashSet::new(),
		&HashSet::new(),
	)
}
pub fn prepare_prefab(
	asset_root: &Path,
	destination: &str,
	prefab: &PrefabData,
) -> Result<PreparedAssetChange, String> {
	prepare_prefab_publication(asset_root, destination, PrefabPublication::Complete(prefab))
}

pub fn prepare_prefab_variant(
	asset_root: &Path,
	destination: &str,
	variant: &PrefabVariant,
) -> Result<PreparedAssetChange, String> {
	prepare_prefab_publication(asset_root, destination, PrefabPublication::Variant { variant, create_only: false })
}

pub fn prepare_new_prefab_variant(
	asset_root: &Path,
	destination: &str,
	variant: &PrefabVariant,
) -> Result<PreparedAssetChange, String> {
	prepare_prefab_publication(asset_root, destination, PrefabPublication::Variant { variant, create_only: true })
}

enum PrefabPublication<'a> {
	Complete(&'a PrefabData),
	Variant { variant: &'a PrefabVariant, create_only: bool },
}

fn prepare_prefab_publication(
	asset_root: &Path,
	destination: &str,
	publication: PrefabPublication<'_>,
) -> Result<PreparedAssetChange, String> {
	let asset_root = root(asset_root)?;
	if !destination.to_ascii_lowercase().ends_with(".json") {
		return Err("Prefab files use .json".into());
	}
	let target = asset_path(&asset_root, destination, false)?;
	let original_catalog = catalog_bytes(&asset_root)?;
	let mut catalog = match &original_catalog {
		Some(bytes) => AssetCatalog::from_json(std::str::from_utf8(bytes).map_err(|error| error.to_string())?)?,
		None => AssetCatalog::default(),
	};
	let old = catalog.by_path(destination).cloned();
	if old
		.as_ref()
		.is_some_and(|asset| asset.path != destination || asset.kind != AssetKind::Prefab)
	{
		return Err("Prefab destination conflicts with a reserved asset path".into());
	}
	if matches!(publication, PrefabPublication::Variant { create_only: true, .. })
		&& (old.is_some() || target.exists())
	{
		return Err("Prefab variant destination already exists".into());
	}
	let original_asset = if target.exists() {
		let bytes = read(&target, PrefabData::MAX_JSON_BYTES)?;
		let existing = std::str::from_utf8(&bytes).map_err(|error| error.to_string());
		match publication {
			PrefabPublication::Complete(_) if old.is_none() => { PrefabData::from_json(existing?)?; }
			PrefabPublication::Complete(_) => {
				if existing.is_ok_and(|source| PrefabVariant::from_json(source).is_ok()) {
					return Err("Use prefab variant authoring to update this variant".into());
				}
			}
			PrefabPublication::Variant { .. } => {
				if old.is_none() || PrefabVariant::from_json(existing?).is_err() {
					return Err("Prefab variant destination is occupied by another file".into());
				}
			}
		}
		Some((target, fingerprint(&bytes)))
	} else {
		if matches!(publication, PrefabPublication::Variant { .. }) && old.is_some() {
			return Err("Registered prefab variant source is missing".into());
		}
		None
	};
	let owner = old
		.as_ref()
		.map_or_else(AssetId::generate, |asset| asset.id.clone());
	let resolved;
	let (prefab, bytes, variant_base) = match publication {
		PrefabPublication::Complete(prefab) => (prefab, prefab.to_json()?.into_bytes(), None),
		PrefabPublication::Variant { variant, .. } => {
			let bytes = variant.to_json()?.into_bytes();
			resolved = bridge::runtime_prefab::resolve_source_bytes(Some(owner.clone()), destination, &bytes, |id| {
				bridge::runtime_prefab::read_base(&asset_root, &catalog, id)
			})?;
			resolved.prefab.validate_linked_player_components()?;
			(&resolved.prefab, bytes, Some(variant.base_asset_id.clone()))
		}
	};
	if !prefab.composition.is_empty() {
		prefab
			.composition
			.validate(Some(&owner), &prefab.entities, &prefab.reference_slots)?;
	}
	// Enroll legacy model references in this same catalog transaction; saving a
	// prefab must not publish an incomplete dependency graph or rewrite the scene.
	for entity in prefab.expanded_entities()?.iter() {
		if catalog
			.resolve_mesh_reference(&entity.model_reference()?)?
			.is_some()
		{
			continue;
		}
		if !entity.renderable && !asset_path(&asset_root, &entity.model_path, false)?.exists() {
			continue;
		}
		let path = asset_path(&asset_root, &entity.model_path, true)?;
		let bytes = read(&path, MAX_SOURCE)?;
		let meshes = signatures(&path, &asset_root, false)?;
		catalog.replace(PersistentAsset {
			id: AssetId::generate(),
			path: entity.model_path.clone(),
			kind: AssetKind::Model,
			aliases: Vec::new(),
			revision: 1,
			fingerprint: fingerprint(&bytes),
			bytes: bytes.len() as u64,
			source_path: None,
			meshes,
			dependencies: Vec::new(),
		})?;
	}
	let dependencies = prefab_dependencies(&asset_root, &catalog, prefab)?;
	let asset = PersistentAsset {
		id: owner,
		path: destination.into(),
		kind: AssetKind::Prefab,
		aliases: old
			.as_ref()
			.map_or_else(Vec::new, |asset| asset.aliases.clone()),
		revision: old.as_ref().map_or(Ok(1), |asset| {
			asset
				.revision
				.checked_add(1)
				.ok_or("Asset revision exhausted")
		})?,
		fingerprint: fingerprint(&bytes),
		bytes: bytes.len() as u64,
		source_path: None,
		meshes: Vec::new(),
		// Inherited component references can change when a base is saved. The
		// compiler walks the currently resolved prefab to discover those.
		dependencies: variant_base.map_or(dependencies, |base| vec![base]),
	};
	catalog.replace(asset.clone())?;
	let candidate = unique(&asset_root, "candidate.tmp");
	write_new(&candidate, &bytes)?;
	Ok(PreparedAssetChange {
		root: asset_root,
		operation_id: AssetId::generate().as_str().into(),
		candidate,
		destination: destination.into(),
		original_catalog,
		reimport: original_asset.is_some(),
		original_asset,
		catalog,
		asset,
	})
}

#[cfg(test)]
#[path = "../../tests/unit/assets/project_assets.rs"]
mod tests;
