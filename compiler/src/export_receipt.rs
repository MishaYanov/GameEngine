//! Integrity receipt for completed exports, usable after relocating a package.

use std::process::Command;
use std::{collections::BTreeSet, io::Read};

use super::{
	Digest, PackageAsset, Path, PathBuf, Sha256, StagedProject, checked_asset_path, copy_and_hash,
	export_inputs::{path_string, verify_inventory},
	fs, io, write_new,
};

pub(super) const FILE: &str = "export-receipt.json";
const MAX_RECEIPT_BYTES: u64 = 16 * 1024 * 1024;

pub(super) fn write_receipt(
	staged: &StagedProject,
	player: &PackageAsset,
) -> Result<PackageAsset, String> {
	let path = &staged.path;
	let mut files: Vec<_> = staged
		.files
		.iter()
		.cloned()
		.map(|mut asset| {
			asset.relative = Path::new("assets").join(asset.relative);
			asset
		})
		.collect();
	files.extend(
		staged
			.export_inputs
			.runtime
			.iter()
			.map(|input| input.output.clone()),
	);
	files.push(player.clone());
	files.push(PackageAsset {
		relative: "project.json".into(),
		bytes: staged.manifest_bytes,
		fingerprint: staged.manifest_fingerprint,
	});
	for name in ["README.txt", "project-name.txt"] {
		let file = checked_asset_path(path, Path::new(name)).map_err(|error| error.to_string())?;
		let bytes = fs::metadata(&file)
			.map_err(|error| error.to_string())?
			.len();
		let fingerprint =
			copy_and_hash(&file, bytes, &mut io::sink()).map_err(|error| error.to_string())?;
		files.push(PackageAsset {
			relative: name.into(),
			bytes,
			fingerprint,
		});
	}
	verify_inventory(path, &files, &[])
		.map_err(|error| format!("Cannot finalize export: {error}"))?;
	files.sort_by(|left, right| left.relative.cmp(&right.relative));
	let mut paths = BTreeSet::new();
	if files
		.iter()
		.any(|file| !paths.insert(path_string(&file.relative).to_lowercase()))
	{
		return Err("Export contains case-insensitive file path collisions".into());
	}
	if files.len() > 11_000 {
		return Err("Export receipt exceeds file limit".into());
	}
	let entries: Vec<_> = files
		.iter()
		.map(|file| {
			serde_json::json!({"path": path_string(&file.relative),
		"bytes": file.bytes, "sha256": file.fingerprint})
		})
		.collect();
	let bytes = serde_json::to_vec_pretty(&serde_json::json!({"version": 1, "files": entries}))
		.map_err(|error| error.to_string())?;
	if bytes.len() as u64 > MAX_RECEIPT_BYTES {
		return Err("Export receipt exceeds size limit".into());
	}
	write_new(&path.join(FILE), &bytes)
		.map_err(|error| format!("Cannot write export receipt: {error}"))?;
	Ok(PackageAsset {
		relative: FILE.into(),
		bytes: bytes.len() as u64,
		fingerprint: Sha256::digest(&bytes).into(),
	})
}

/// Validate the exact recorded package file inventory and fingerprints without running its host.
/// The receipt records integrity, and is not a signature or proof of provenance.
pub fn verify_exported_project(root: &Path) -> Result<(), String> {
	let metadata = fs::symlink_metadata(root).map_err(|error| error.to_string())?;
	if !metadata.is_dir() || super::export_inputs::is_link(&metadata) {
		return Err("Export root must be a directory without links".into());
	}
	let root = root.canonicalize().map_err(|error| error.to_string())?;
	let receipt = checked_asset_path(&root, Path::new(FILE))
		.map_err(|error| format!("Export receipt: {error}"))?;
	let metadata = fs::symlink_metadata(&receipt).map_err(|error| error.to_string())?;
	if !metadata.is_file() || metadata.len() > MAX_RECEIPT_BYTES {
		return Err("Invalid export receipt size or type".into());
	}
	let mut contents = Vec::new();
	fs::File::open(receipt)
		.map_err(|error| error.to_string())?
		.take(MAX_RECEIPT_BYTES + 1)
		.read_to_end(&mut contents)
		.map_err(|error| error.to_string())?;
	if contents.len() as u64 > MAX_RECEIPT_BYTES {
		return Err("Export receipt exceeds size limit".into());
	}
	let receipt: serde_json::Value =
		serde_json::from_slice(&contents).map_err(|error| error.to_string())?;
	if receipt.get("version").and_then(|value| value.as_u64()) != Some(1) {
		return Err("Unsupported export receipt version".into());
	}
	let entries = receipt
		.get("files")
		.and_then(|value| value.as_array())
		.ok_or("Missing export receipt files")?;
	if entries.len() > 11_000 {
		return Err("Export receipt exceeds file limit".into());
	}
	let mut paths = BTreeSet::new();
	let mut files = Vec::with_capacity(entries.len());
	for entry in entries {
		let name = entry
			.get("path")
			.and_then(|value| value.as_str())
			.ok_or("Missing export file path")?;
		let relative = PathBuf::from(name);
		if name == FILE
			|| name.len() > 1040
			|| name.contains('\\')
			|| name.split('/').any(|part| matches!(part, "" | "." | ".."))
			|| !relative
				.components()
				.all(|component| matches!(component, std::path::Component::Normal(_)))
			|| !paths.insert(name.to_lowercase())
		{
			return Err(format!("Invalid or duplicate export receipt path {name:?}"));
		}
		let bytes = entry
			.get("bytes")
			.and_then(|value| value.as_u64())
			.ok_or("Missing export file size")?;
		let fingerprint = serde_json::from_value(
			entry
				.get("sha256")
				.cloned()
				.ok_or("Missing export file fingerprint")?,
		)
		.map_err(|error| error.to_string())?;
		files.push(PackageAsset {
			relative,
			bytes,
			fingerprint,
		});
	}
	let player = format!("game{}", std::env::consts::EXE_SUFFIX);
	for required in [
		"project.json",
		"readme.txt",
		"project-name.txt",
		player.as_str(),
	] {
		if !paths.contains(required) {
			return Err(format!("Export receipt omits {required}"));
		}
	}
	verify_inventory(&root, &files, &[Path::new(FILE)])
		.map_err(|error| format!("Export validation failed: {error}"))?;
	let project = super::ProjectData::load(root.join("project.json"))?;
	if let Some(config) = project.export {
		if config.host.is_some() {
			super::export_inputs::validate_native_host(&root.join(&player))?;
		}
		for entry in config.runtime_files {
			if !paths.contains(&entry.destination.to_lowercase()) {
				return Err(format!("Export receipt omits {}", entry.destination));
			}
		}
	}
	Ok(())
}

/// Prepare a verified completed export to run from its own directory.
pub fn export_launch_command(root: &Path) -> Result<Command, String> {
	verify_exported_project(root)?;
	let root = root.canonicalize().map_err(|error| error.to_string())?;
	let executable = root.join(format!("game{}", std::env::consts::EXE_SUFFIX));
	let mut command = Command::new(executable);
	command.current_dir(root).arg("--player");
	Ok(command)
}

/// Keep the game's ordinary project/save identity, but redirect conventional profile
/// roots to a new directory. Hosts must honor these environment variables.
pub fn isolated_playtest_profile(command: &mut Command) -> Result<tempfile::TempDir, String> {
	let profile = tempfile::Builder::new()
		.prefix("engine-playtest-")
		.tempdir()
		.map_err(|error| format!("Could not create an isolated playtest profile: {error}"))?;
	command
		.env("LOCALAPPDATA", profile.path())
		.env("APPDATA", profile.path())
		.env("XDG_STATE_HOME", profile.path())
		.env("XDG_CONFIG_HOME", profile.path())
		.env("XDG_DATA_HOME", profile.path());
	Ok(profile)
}
