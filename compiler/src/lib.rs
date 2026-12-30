use std::{
	collections::BTreeSet,
	fs,
	io::{self, Read, Write},
	path::{Path, PathBuf},
	sync::Arc,
};

use engine_core::project::{MAX_PROJECT_BYTES, ProjectData};
use sha2::{Digest, Sha256};

#[cfg(not(feature = "native-examples"))]
use gameplay_catalog as project_gameplay;
#[cfg(feature = "native-examples")]
use native_game_examples as project_gameplay;

pub mod authoring_diff;
mod animation_retarget;
mod dependencies;
mod export;
mod export_inputs;
mod export_receipt;
mod preflight;
mod scaffold;
pub mod world_canopy;

pub use animation_retarget::retarget_animation;

pub use dependencies::verification::{
	DependencyOpen, DependencyOwner, DependencyProblem, DependencySeverity, DependencyTarget,
	inspect_scene_dependencies,
};
pub use export::{
	complete_staged_project, complete_staged_project_with_player, finish_staged_project,
	install_authored_project, install_prepared_project, install_project_from_manifest,
	stage_prepared_project,
};
pub use preflight::{packaged_playable_fingerprint, prepare_project, validate_mesh_visibility};
pub use export_receipt::{export_launch_command, isolated_playtest_profile, verify_exported_project};
pub use scaffold::{
	create_authoring_project, create_authoring_project_from_template, create_blank_project,
	create_first_playable_project, install_project, project_path,
};

use export::{copy_prepared_project, validate_export_snapshot};
use export_inputs::ExportInputs;
#[cfg(test)]
use preflight::read_authored_scene;
use preflight::validate_catalog_scenes;

const DECLARED_ASSET_EXTENSIONS: [&str; 5] = ["wav", "rs", "wasm", "terrain-tile", "terrain-drainage"];

#[derive(Clone, PartialEq, Eq)]
struct PackageAsset {
	relative: PathBuf,
	bytes: u64,
	fingerprint: [u8; 32],
}

/// Validated authoring inputs. The manifest is captured before a build and
/// checked again while copying, rejecting changed assets instead of mixing eras.
pub struct PreparedProject {
	project: ProjectData,
	asset_root: PathBuf,
	files: Vec<PackageAsset>,
	source_files: Vec<PackageAsset>,
	generated_files: std::collections::BTreeMap<PathBuf, Vec<u8>>,
	total_bytes: u64,
	catalog_source: Option<PackageAsset>,
	catalog_output: Option<Vec<u8>>,
	export_inputs: ExportInputs,
}

/// Bounded receipts for rechecking live native Play inputs without retaining
/// generated package assets or a second project manifest.
pub struct PlayableSourceReceipts {
	asset_root: PathBuf,
	files: Vec<PackageAsset>,
	has_gameplay_sources: bool,
	catalog: Option<PackageAsset>,
	export_inputs: ExportInputs,
}

impl PlayableSourceReceipts {
	pub fn verify(&self) -> Result<(), String> {
		verify_source_receipts(
			&self.asset_root,
			&self.files,
			self.catalog.as_ref(),
			self.has_gameplay_sources,
		)?;
		self.export_inputs.verify(&self.asset_root)
	}
}

impl PreparedProject {
	pub fn project(&self) -> &ProjectData {
		&self.project
	}
	pub fn asset_root(&self) -> &Path {
		&self.asset_root
	}
	pub fn asset_count(&self) -> usize {
		self.files.len() + self.export_inputs.runtime.len()
	}
	pub fn total_bytes(&self) -> u64 {
		self.total_bytes + self.export_inputs.runtime.iter().map(|input| input.output.bytes).sum::<u64>()
	}
	pub fn uses_project_host(&self) -> bool {
		self.export_inputs.host.is_some()
	}
	/// Fingerprint the playable package, including generated runtime scene bytes.
	/// Workspace paths and catalog source locations are outside its identity.
	pub fn playable_fingerprint(&self) -> Result<[u8; 32], String> {
		fn field(hash: &mut Sha256, value: &[u8]) {
			hash.update((value.len() as u64).to_le_bytes());
			hash.update(value);
		}
		let mut hash = Sha256::new();
		field(&mut hash, b"game-engine-playable-project-v1");
		field(&mut hash, self.project.to_json()?.as_bytes());
		let catalog_path = Path::new(engine_core::asset_catalog::CATALOG_FILE);
		field(&mut hash, b"package-files");
		hash.update((self.files.iter().filter(|asset| asset.relative != catalog_path).count() as u64).to_le_bytes());
		for asset in self.files.iter().filter(|asset| asset.relative != catalog_path) {
			let relative = asset.relative.to_str().ok_or("Playable package paths must use Unicode")?.replace('\\', "/");
			field(&mut hash, relative.as_bytes());
			hash.update(asset.bytes.to_le_bytes());
			hash.update(asset.fingerprint);
		}
		field(&mut hash, b"catalog-identities");
		if let Some(bytes) = &self.catalog_output {
			let mut catalog = engine_core::asset_catalog::AssetCatalog::from_json(
				std::str::from_utf8(bytes).map_err(|error| error.to_string())?,
			)?;
			catalog.assets.sort_unstable_by(|left, right| left.id.cmp(&right.id));
			hash.update((catalog.assets.len() as u64).to_le_bytes());
			for asset in &catalog.assets {
				let bytes = serde_json::to_vec(asset).map_err(|error| error.to_string())?;
				field(&mut hash, &bytes);
			}
		} else {
			hash.update(0_u64.to_le_bytes());
		}
		if self.export_inputs.files().next().is_some() {
			field(&mut hash, b"project-export-files-v1");
			for input in self.export_inputs.files() {
				field(&mut hash, export_inputs::path_string(&input.output.relative).as_bytes());
				hash.update(input.output.bytes.to_le_bytes());
				hash.update(input.output.fingerprint);
			}
		}
		Ok(hash.finalize().into())
	}

	pub fn into_playable_source_receipts(self) -> PlayableSourceReceipts {
		PlayableSourceReceipts {
			asset_root: self.asset_root,
			files: self.source_files,
			has_gameplay_sources: self.project.gameplay_module.as_deref()
				== Some(gameplay_catalog::project_gameplay::ID),
			catalog: self.catalog_source,
			export_inputs: self.export_inputs,
		}
	}
	/// Ensure the source files captured for this export match the Editor's saved bytes.
	/// Scene value comparisons can differ after deserializing authored floating-point transforms.
	pub fn verify_saved_scenes(
		&self,
		mut saved_fingerprint: impl FnMut(&str) -> Option<[u8; 32]>,
	) -> Result<(), String> {
		let captured: std::collections::HashMap<_, _> = self
			.source_files
			.iter()
			.map(|file| (file.relative.as_path(), file.fingerprint))
			.collect();
		for scene in self.project.scenes.iter() {
			let path = scene.asset_path();
			let relative = Path::new(path);
			let actual = captured.get(relative).copied().or_else(|| {
				let canonical = checked_asset_path(&self.asset_root, relative).ok()?;
				captured
					.get(canonical.strip_prefix(&self.asset_root).ok()?)
					.copied()
			});
			if actual.is_none() || actual != saved_fingerprint(path) {
				return Err(format!(
					"Scene '{}' changed on disk. Reload before building.",
					scene.id().as_str()
				));
			}
		}
		Ok(())
	}
	fn validate_inputs(&self) -> Result<(), String> {
		verify_source_receipts(
			&self.asset_root,
			&self.source_files,
			self.catalog_source.as_ref(),
			self.project.gameplay_module.as_deref() == Some(gameplay_catalog::project_gameplay::ID),
		)?;
		self.export_inputs.verify(&self.asset_root)
	}
}

fn verify_source_receipts(
	root: &Path,
	files: &[PackageAsset],
	catalog: Option<&PackageAsset>,
	has_gameplay_sources: bool,
) -> Result<(), String> {
	// File hashes catch edits and removals. A new module can also change how
	// rustc resolves a previously compiled mod declaration.
	if has_gameplay_sources {
		let captured: BTreeSet<_> = files
			.iter()
			.map(|file| file.relative.as_path())
			.filter(|path| path.starts_with("gameplay"))
			.collect();
		for path in bridge::script_assets::gameplay_sources(root)? {
			if !captured.contains(path.as_path()) {
				return Err(format!(
					"Gameplay source {} appeared after preflight",
					path.display()
				));
			}
		}
	}
	for asset in files {
		checked_asset_path(root, &asset.relative)
			.and_then(|input| copy_verified_asset(&input, asset, &mut io::sink()))
			.map_err(|cause| {
				format!(
					"Prepared asset {:?} is no longer valid: {cause}",
					asset.relative
				)
			})?;
	}
	if let Some(asset) = catalog {
		let input = checked_asset_path(root, &asset.relative)
			.map_err(|error| format!("Asset catalog changed after preflight: {error}"))?;
		copy_verified_asset(&input, asset, &mut io::sink())
			.map_err(|error| format!("Asset catalog changed after preflight: {error}"))?;
	} else if catalog_file_present(root).map_err(|error| error.to_string())? {
		return Err("Asset catalog appeared after preflight".into());
	}
	Ok(())
}

fn catalog_file_present(root: &Path) -> io::Result<bool> {
	let path = root.join(engine_core::asset_catalog::CATALOG_FILE);
	match fs::symlink_metadata(path) {
		Ok(_) => Ok(true),
		Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
		Err(error) => Err(error),
	}
}

/// Exported authoring data frozen before compilation. Finishing uses only this
/// output directory and never rereads the editable project's source assets.
#[derive(Clone)]
pub struct StagedProject {
	path: PathBuf,
	manifest_bytes: u64,
	manifest_fingerprint: [u8; 32],
	files: Arc<[PackageAsset]>,
	asset_bytes: u64,
	export_inputs: ExportInputs,
}
impl StagedProject {
	pub fn path(&self) -> &Path {
		&self.path
	}
	pub fn asset_count(&self) -> usize {
		self.files.len() + self.export_inputs.runtime.len()
	}
	pub fn asset_bytes(&self) -> u64 {
		self.asset_bytes
	}
	pub fn uses_project_host(&self) -> bool {
		self.export_inputs.host.is_some()
	}
}

/// A completed export and the fingerprint of its installed executable.
#[derive(Clone)]
pub struct InstalledProject {
	staged: StagedProject,
	player: PackageAsset,
	receipt: PackageAsset,
}

impl InstalledProject {
	pub fn path(&self) -> &Path {
		self.staged.path()
	}

	pub fn verified_executable(&self) -> Result<PathBuf, String> {
		validate_export_snapshot(&self.staged, Some(&self.player.relative))?;
		let result = || -> io::Result<PathBuf> {
			let receipt = checked_asset_path(self.path(), &self.receipt.relative)?;
			copy_verified_asset(&receipt, &self.receipt, &mut io::sink())?;
			let executable = checked_asset_path(self.path(), &self.player.relative)?;
			copy_verified_asset(&executable, &self.player, &mut io::sink())?;
			Ok(executable)
		};
		result().map_err(|error| format!("Built game changed or is unavailable: {error}"))
	}
}

fn project_json(project: &ProjectData) -> Result<String, String> {
	let mut json = project.to_json()?;
	if json.len() < MAX_PROJECT_BYTES {
		json.push('\n');
	}
	Ok(json)
}

fn write_new(path: &Path, contents: &[u8]) -> io::Result<()> {
	fs::OpenOptions::new()
		.write(true)
		.create_new(true)
		.open(path)?
		.write_all(contents)
}

pub fn copy_assets(source: &Path, destination: &Path) -> std::io::Result<()> {
	let source_metadata = fs::symlink_metadata(source)?;
	if source_metadata.file_type().is_symlink() || !source_metadata.is_dir() {
		return Err(io::Error::other(
			"Asset root must be a directory without symbolic links",
		));
	}
	let root = source.canonicalize()?;
	let files = prepare_assets(&root)?;
	copy_prepared_assets(&root, destination, &files)
}

fn prepare_assets(root: &Path) -> io::Result<Vec<PackageAsset>> {
	let audio = bridge::feedback_audio::load(root).map_err(io::Error::other)?;
	let mut cue_files = BTreeSet::new();
	if let Some(audio) = audio {
		for (name, _) in audio.files().filter(|(name, _)| name.ends_with(".wav")) {
			let path = checked_asset_path(root, Path::new(name))?;
			cue_files.insert(
				path.strip_prefix(root)
					.map_err(io::Error::other)?
					.to_path_buf(),
			);
		}
	}
	if let Some(audio) = bridge::project_audio::load(root).map_err(io::Error::other)? {
		for (name, _) in audio.files().filter(|(name, _)| name.ends_with(".wav")) {
			let path = checked_asset_path(root, Path::new(name))?;
			cue_files.insert(
				path.strip_prefix(root)
					.map_err(io::Error::other)?
					.to_path_buf(),
			);
		}
	}
	scan_assets(root, &cue_files)
}

fn verify_frozen_asset_inventory(root: &Path, expected: &[PackageAsset]) -> io::Result<()> {
	// Preflight already validated each file's format-specific byte limit and contents.
	let declared_files = expected
		.iter()
		.map(|asset| asset.relative.clone())
		.collect();
	if scan_assets(root, &declared_files)? != expected {
		return Err(io::Error::other("Staged assets changed"));
	}
	Ok(())
}

fn scan_assets(root: &Path, declared_files: &BTreeSet<PathBuf>) -> io::Result<Vec<PackageAsset>> {
	let mut files = Vec::new();
	let mut total = 0;
	collect_assets(
		root,
		root,
		0,
		&mut files,
		&mut total,
		&mut 0,
		declared_files,
	)?;
	files.sort_by(|a, b| a.0.cmp(&b.0));
	files
		.into_iter()
		.map(|(relative, bytes)| {
			let path = checked_asset_path(root, &relative)?;
			let fingerprint = copy_and_hash(&path, bytes, &mut io::sink())?;
			Ok(PackageAsset {
				relative,
				bytes,
				fingerprint,
			})
		})
		.collect()
}

fn copy_prepared_assets(root: &Path, destination: &Path, files: &[PackageAsset]) -> io::Result<()> {
	fs::create_dir_all(destination)?;
	for entry in files {
		let input = checked_asset_path(root, &entry.relative)?;
		let output = destination.join(&entry.relative);
		fs::create_dir_all(
			output
				.parent()
				.ok_or_else(|| io::Error::other("Missing asset parent"))?,
		)?;
		let mut writer = fs::OpenOptions::new()
			.write(true)
			.create_new(true)
			.open(output)?;
		copy_verified_asset(&input, entry, &mut writer)?;
	}
	Ok(())
}

fn verify_asset_fingerprint(asset: &PackageAsset, actual: [u8; 32]) -> io::Result<()> {
	if actual != asset.fingerprint {
		return Err(io::Error::other(
			"Asset changed after preflight; build again from the current authored files",
		));
	}
	Ok(())
}

fn copy_verified_asset(
	input: &Path,
	asset: &PackageAsset,
	writer: &mut impl Write,
) -> io::Result<()> {
	let actual = copy_and_hash(input, asset.bytes, writer)?;
	verify_asset_fingerprint(asset, actual)
}

fn checked_asset_path(root: &Path, relative: &Path) -> io::Result<PathBuf> {
	let mut path = root.to_path_buf();
	for component in relative.components() {
		if !matches!(component, std::path::Component::Normal(_)) {
			return Err(io::Error::other(
				"Asset path must contain only relative normal components",
			));
		}
		path.push(component);
		if export_inputs::is_link(&fs::symlink_metadata(&path)?) {
			return Err(io::Error::other("Asset symbolic links are unsupported"));
		}
	}
	let path = path.canonicalize()?;
	if !path.starts_with(root) {
		return Err(io::Error::other("Asset escaped its root"));
	}
	Ok(path)
}

fn copy_and_hash(
	path: &Path,
	expected_bytes: u64,
	writer: &mut impl Write,
) -> io::Result<[u8; 32]> {
	let metadata = fs::symlink_metadata(path)?;
	if !metadata.is_file() {
		return Err(io::Error::other("Export input must be a regular file"));
	}
	if metadata.len() != expected_bytes {
		return Err(io::Error::other("Asset changed size after preflight"));
	}
	let file = fs::File::open(path)?;
	let metadata = file.metadata()?;
	if !metadata.is_file() || metadata.len() != expected_bytes {
		return Err(io::Error::other("Export input changed before reading"));
	}
	let mut reader = file.take(expected_bytes.saturating_add(1));
	let mut buffer = [0u8; 64 * 1024];
	let mut copied = 0u64;
	let mut fingerprint = Sha256::new();
	loop {
		let read = reader.read(&mut buffer)?;
		if read == 0 {
			break;
		}
		copied += read as u64;
		if copied > expected_bytes {
			return Err(io::Error::other("Asset grew during installation"));
		}
		fingerprint.update(&buffer[..read]);
		writer.write_all(&buffer[..read])?;
	}
	if copied != expected_bytes {
		return Err(io::Error::other("Asset shrank during installation"));
	}
	Ok(fingerprint.finalize().into())
}

fn declared_recipe_path(path: &Path) -> bool {
	let path = path.to_string_lossy().to_ascii_lowercase();
	path.ends_with(engine_core::water::WATER_RECIPE_SUFFIX)
		|| path.ends_with(engine_core::biome::BIOME_RULE_SUFFIX)
		|| path.ends_with(engine_core::material::definition::SUFFIX)
		|| path.ends_with(engine_core::probe_grid::PROBE_GRID_SUFFIX)
}

fn collect_assets(
	root: &Path,
	path: &Path,
	depth: usize,
	files: &mut Vec<(PathBuf, u64)>,
	total: &mut u64,
	visited: &mut usize,
	declared_files: &BTreeSet<PathBuf>,
) -> io::Result<()> {
	*visited += 1;
	if depth > 32 || *visited > 10_000 {
		return Err(io::Error::other(
			"Assets exceed 32 directory levels or 10000 entries",
		));
	}
	let metadata = fs::symlink_metadata(path)?;
	if metadata.file_type().is_symlink() || !path.canonicalize()?.starts_with(root) {
		return Err(io::Error::other(
			"Asset symbolic links and paths outside the asset root are unsupported",
		));
	}
	if metadata.is_dir() {
		for entry in fs::read_dir(path)? {
			collect_assets(
				root,
				&entry?.path(),
				depth + 1,
				files,
				total,
				visited,
				declared_files,
			)?;
		}
		return Ok(());
	}
	if !metadata.is_file() || metadata.len() > 64 * 1024 * 1024 {
		return Err(io::Error::other(
			"Asset must be a regular file of at most 64 MiB",
		));
	}
	let extension = path
		.extension()
		.and_then(|value| value.to_str())
		.unwrap_or("")
		.to_ascii_lowercase();
	let relative = path.strip_prefix(root).map_err(io::Error::other)?;
	let declared_only = DECLARED_ASSET_EXTENSIONS.contains(&extension.as_str())
		|| declared_recipe_path(relative);
	let supported = if declared_only {
		declared_files.contains(relative)
	} else {
		["png", "jpg", "jpeg", "obj", "gltf", "glb", "bin", "json"].contains(&extension.as_str())
	};
	if !supported {
		return Err(io::Error::other(format!(
			"Unsupported packaged asset format: {}",
			relative.display()
		)));
	}
	if extension == "json" && metadata.len() > 16 * 1024 * 1024
		&& (!declared_files.contains(relative) || metadata.len() > engine_core::scene_data::MAX_SCENE_BYTES as u64)
	{
		return Err(io::Error::other("Asset JSON exceeds 16 MiB"));
	}
	*total = total
		.checked_add(metadata.len())
		.ok_or_else(|| io::Error::other("Asset byte count overflow"))?;
	if *total > 512 * 1024 * 1024 {
		return Err(io::Error::other("Assets exceed 512 MiB"));
	}
	if relative.as_os_str().len() > 1024 {
		return Err(io::Error::other("Asset path exceeds 1024 characters"));
	}
	files.push((relative.to_path_buf(), metadata.len()));
	Ok(())
}

#[cfg(test)]
#[path = "../../tests/support/project_fixture.rs"]
mod test_project;

#[cfg(test)]
#[path = "../tests/unit/tests_lib.rs"]
mod tests;
