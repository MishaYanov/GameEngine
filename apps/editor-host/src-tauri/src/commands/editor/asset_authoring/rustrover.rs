//! Open a project Rust source file with the installed JetBrains IDE.

use super::{trusted_window, EditorState, State, WebviewWindow};

#[cfg(windows)]
use super::{check_asset_generation, project_assets, workspace, AssetId, Path, PathBuf};

#[cfg(windows)]
use std::{env, fs, process::Command};

#[tauri::command]
pub async fn editor_open_rust_script_in_rustrover(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	asset_id: String,
	expected_revision: u64,
	expected_generation: u64,
) -> Result<(), String> {
	trusted_window(&window)?;
	#[cfg(not(windows))]
	{
		let _ = (state, asset_id, expected_revision, expected_generation);
		Err("Opening scripts in RustRover is available in the Windows Editor.".into())
	}
	#[cfg(windows)]
	{
		let id = AssetId::new(asset_id)?;
		workspace(state, false, None, move |workspace| {
			workspace.check_revision(expected_revision)?;
			check_asset_generation(workspace, expected_generation)?;
			if workspace.backend.session().is_playing() {
				return Err("Stop Play before opening the script in RustRover.".into());
			}
			let source = script_path(&workspace.asset_root, &id)?;
			let project = workspace.asset_root.parent().ok_or("Missing project root")?;
			let launcher = find_rustrover(project).ok_or(
				"RustRover was not found. Install it or add its bin folder to Windows PATH, then restart the Editor.",
			)?;
			launch_command(&launcher, &source)?
				.spawn()
				.map(|_| ())
				.map_err(|error| format!("Could not start RustRover: {error}"))
		})
			.await
	}
}

#[cfg(windows)]
fn script_path(asset_root: &Path, id: &AssetId) -> Result<PathBuf, String> {
	let catalog = project_assets::load_catalog(asset_root)?;
	let asset = catalog.by_id(id).ok_or("Rust script is unavailable")?;
	if asset.kind != runtime::asset_catalog::AssetKind::RustScript {
		return Err("Choose a Rust script asset.".into());
	}
	let path = project_assets::asset_path(asset_root, &asset.path, true)?;
	if !path.is_file() {
		return Err("Rust script source must be a regular file.".into());
	}
	Ok(path)
}

#[cfg(windows)]
fn find_rustrover(project: &Path) -> Option<PathBuf> {
	if let Some(path) = env::var_os("PATH") {
		if let Some(launcher) = find_in_directories(env::split_paths(&path), project) {
			return Some(launcher);
		}
	}
	// The standalone JetBrains installer can omit the PATH entry.
	let jetbrains = PathBuf::from(env::var_os("ProgramFiles")?).join("JetBrains");
	let mut installations: Vec<_> = fs::read_dir(jetbrains)
		.ok()?
		.flatten()
		.filter(|entry| entry.file_name().to_string_lossy().starts_with("RustRover"))
		.map(|entry| entry.path().join("bin"))
		.collect();
	installations.sort_unstable();
	find_in_directories(installations.into_iter().rev(), project)
}

#[cfg(windows)]
fn find_in_directories(
	directories: impl IntoIterator<Item=PathBuf>,
	project: &Path,
) -> Option<PathBuf> {
	directories
		.into_iter()
		.filter(|directory| directory.is_absolute())
		.flat_map(|directory| ["rustrover64.exe", "rustrover.exe"].map(|name| directory.join(name)))
		.filter_map(|candidate| candidate.canonicalize().ok())
		.find(|candidate| {
			candidate.is_file()
				&& !candidate.starts_with(project)
				&& candidate
				.extension()
				.is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
		})
}

#[cfg(windows)]
fn launch_command(launcher: &Path, script: &Path) -> Result<Command, String> {
	let text = script
		.to_str()
		.ok_or("Rust script path is not valid Unicode.")?;
	let conventional = if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
		PathBuf::from(format!(r"\\{unc}"))
	} else {
		PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(text))
	};
	// Java expects a normal Windows path. Keep the canonical path when
	// removing the verbatim prefix would address a different file.
	let path = if conventional
		.canonicalize()
		.is_ok_and(|resolved| resolved == script)
	{
		conventional.as_path()
	} else {
		script
	};
	let mut command = Command::new(launcher);
	command
		.current_dir(
			launcher
				.parent()
				.ok_or("RustRover launcher has no directory.")?,
		)
		.arg(path);
	Ok(command)
}

#[cfg(all(test, windows))]
mod tests {
	use super::*;

	#[test]
	fn discovery_excludes_project_binaries_and_launch_passes_a_single_file_argument() {
		let fixture = crate::test_project::ProjectFixture::new("camera-room");
		let manifest = fixture.manifest_path();
		let project = manifest.parent().unwrap();
		let local = project.join("assets");
		let executable = local.join("rustrover64.exe");
		fs::write(&executable, []).unwrap();
		assert!(find_in_directories([PathBuf::from("."), local.clone()], project).is_none());
		assert_eq!(
			find_in_directories([local.clone()], &project.join("another-project")),
			Some(executable.clone()),
		);

		let asset =
			project_assets::prepare_rust_script(&local, "My Rust script.rs", "// source", None)
				.unwrap()
				.publish()
				.unwrap();
		let script = script_path(&local, &asset.id).unwrap();
		let command = launch_command(&executable, &script).unwrap();
		assert_eq!(command.get_program(), executable.as_os_str());
		let arguments = command.get_args().collect::<Vec<_>>();
		assert_eq!(arguments.len(), 1);
		assert_eq!(Path::new(arguments[0]).canonicalize().unwrap(), script);
		assert_eq!(command.get_current_dir(), Some(local.as_path()));

		let catalog = project_assets::load_catalog(&local).unwrap();
		let non_script = catalog
			.assets
			.iter()
			.find(|entry| entry.id != asset.id)
			.unwrap();
		assert!(script_path(&local, &non_script.id).is_err());
		fs::remove_file(&script).unwrap();
		fs::create_dir(&script).unwrap();
		assert!(script_path(&local, &asset.id).is_err());
	}
}
