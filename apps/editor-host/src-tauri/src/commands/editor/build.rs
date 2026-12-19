//! Trusted native commands for staging, finishing, and inspecting a standalone export.

use super::*;
use crate::{
	release_resources::EditorResources,
	state::project_build::{
		BuildDiagnosticCode, BuildReservation, ProjectBuildOutput, ProjectBuildReadback,
	},
};
use std::path::PathBuf;
use tauri_plugin_dialog::DialogExt;

const BUILD_CHANGED: &str = "editor://project-build-changed";

pub type ProjectBuildDto = ProjectBuildOutput;

#[derive(Serialize)]
pub struct PreparedBuildDto {
	build_id: u64,
	#[serde(flatten)]
	output: ProjectBuildOutput,
}

#[tauri::command]
pub async fn editor_prepare_project_build(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	expected_revision: u64,
	destination: String,
) -> Result<PreparedBuildDto, String> {
	trusted_window(&window)?;
	let resources = EditorResources::for_window(&window)?;
	let (reservation, staged, _) = stage_build(
		&window,
		state,
		resources,
		expected_revision,
		destination,
		false,
	)
	.await?;
	Ok(PreparedBuildDto {
		build_id: reservation.id(),
		output: ProjectBuildOutput::from(&staged),
	})
}

#[tauri::command]
pub async fn editor_finish_project_build(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	build_id: u64,
) -> Result<ProjectBuildDto, String> {
	trusted_window(&window)?;
	let resources = EditorResources::for_window(&window)?;
	let builds = Arc::clone(&state.project_build);
	let (reservation, staged) = workspace(state, false, None, move |workspace| {
		BuildReservation::finish(builds, build_id, workspace.generation)
	})
	.await?;
	finish_build(&window, reservation, staged, move || resources.player()).await
}

#[tauri::command]
pub async fn editor_project_build_status(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	workspace_generation: u64,
) -> Result<ProjectBuildReadback, String> {
	trusted_window(&window)?;
	let builds = state
		.project_build
		.lock()
		.map_err(|_| "Build state lock failed")?;
	Ok(builds.readback(workspace_generation))
}

#[tauri::command]
pub async fn editor_discard_project_build(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	build_id: u64,
) -> Result<(), String> {
	trusted_window(&window)?;
	let builds = Arc::clone(&state.project_build);
	workspace(state, false, None, move |workspace| {
		builds
			.lock()
			.map_err(|_| "Build state lock failed")?
			.discard(workspace.generation, build_id)
	})
	.await?;
	notify(&window);
	Ok(())
}

#[tauri::command]
pub async fn editor_build_project(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	expected_revision: u64,
	destination: String,
) -> Result<ProjectBuildDto, String> {
	trusted_window(&window)?;
	let resources = EditorResources::for_window(&window)?;
	let (reservation, staged, player) = stage_build(
		&window,
		state,
		resources,
		expected_revision,
		destination,
		true,
	)
	.await?;
	finish_build(&window, reservation, staged, move || Ok(player)).await
}

#[derive(Serialize)]
pub struct ProjectRunDto {
	path: String,
	process_id: u32,
}

#[tauri::command]
pub async fn editor_run_build(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	expected_path: String,
	fresh_profile: Option<bool>,
) -> Result<ProjectRunDto, String> {
	trusted_window(&window)?;
	let builds = Arc::clone(&state.project_build);
	let installed = workspace(state, false, None, move |workspace| {
		let builds = builds.lock().map_err(|_| "Build state lock failed")?;
		Ok(builds.installed(workspace.generation))
	})
	.await?;
	tauri::async_runtime::spawn_blocking(move || {
		let mut command = build_launch_command(installed.as_ref(), Path::new(&expected_path))?;
		let profile = fresh_profile.unwrap_or(false).then(|| compiler::isolated_playtest_profile(&mut command)).transpose()?;
		let mut child = command.spawn().map_err(|error| {
			engine_logger::error!(target: "project_build", "Built game launch failed: operation=spawn, kind={:?}", error.kind());
			format!("Could not run built game: {error}")
		})?;
		let process_id = child.id();
		if let Some(profile) = profile {
			std::thread::spawn(move || {
				let _ = child.wait();
				if let Err(error) = profile.close() {
					engine_logger::warn!(target: "project_build", "Playtest profile cleanup failed: kind={:?}", error.kind());
				}
			});
		}
		Ok(ProjectRunDto { path: expected_path, process_id })
	})
	.await
	.map_err(|error| format!("Game launch worker failed: {error}"))?
}

async fn stage_build(
	window: &WebviewWindow,
	state: State<'_, EditorState>,
	resources: EditorResources,
	expected_revision: u64,
	destination: String,
	finish_immediately: bool,
) -> Result<(BuildReservation, compiler::StagedProject, Option<PathBuf>), String> {
	let builds = Arc::clone(&state.project_build);
	let reporter = window.clone();
	let validated = workspace(state, false, Some("prepare_build"), move |workspace| {
		let mut reservation =
			BuildReservation::start(builds, workspace.generation, expected_revision)?;
		notify(&reporter);
		let prepared = workspace
			.prepare_build(expected_revision)
			.map_err(|message| reservation.fail(BuildDiagnosticCode::ValidationFailed, message))?;
		Ok((reservation, prepared))
	})
	.await;
	let (mut reservation, prepared) = match validated {
		Ok(validated) => validated,
		Err(error) => {
			notify(window);
			return Err(error);
		}
	};
	reservation.begin_staging()?;
	notify(window);
	let result = tauri::async_runtime::spawn_blocking(move || {
		let player = if prepared.uses_project_host() {
			None
		} else {
			resources.player().map_err(|message| {
				reservation.fail(BuildDiagnosticCode::PlayerUnavailable, message)
			})?
		};
		let staged = compiler::stage_prepared_project(&prepared, &destination).map_err(|message| {
			engine_logger::error!(target: "project_build", "Build failed: operation=stage_prepared_project");
			reservation.fail(BuildDiagnosticCode::StagingFailed, message)
		})?;
		reservation.record_staged(&staged, finish_immediately)?;
		Ok((reservation, staged, player))
	})
	.await;
	notify(window);
	result.map_err(|error| format!("Project staging worker failed: {error}"))?
}

async fn finish_build(
	window: &WebviewWindow,
	mut reservation: BuildReservation,
	staged: compiler::StagedProject,
	player: impl FnOnce() -> Result<Option<PathBuf>, String> + Send + 'static,
) -> Result<ProjectBuildDto, String> {
	notify(window);
	let result = tauri::async_runtime::spawn_blocking(move || {
		let player = if staged.uses_project_host() {
			None
		} else {
			player().map_err(|message| {
				reservation.fail(BuildDiagnosticCode::PlayerUnavailable, message)
			})?
		};
		complete_export(reservation, staged, player.as_deref())
	})
	.await;
	notify(window);
	result.map_err(|error| format!("Project build worker failed: {error}"))?
}

fn complete_export(
	mut reservation: BuildReservation,
	staged: compiler::StagedProject,
	player: Option<&Path>,
) -> Result<ProjectBuildDto, String> {
	let output = ProjectBuildOutput::from(&staged);
	let ProjectBuildOutput {
		asset_count,
		asset_bytes,
		..
	} = output;
	engine_logger::info!(target: "project_build", "Build started: assets={asset_count}, bytes={asset_bytes}");
	let installed = match player {
		Some(executable) => compiler::complete_staged_project_with_player(staged, executable),
		None => compiler::complete_staged_project(staged),
	}
	.map_err(|message| {
		engine_logger::error!(target: "project_build", "Build failed: operation=finish_staged_project");
		reservation.fail(BuildDiagnosticCode::FinishFailed, message)
	})?;
	reservation.record_success(installed)?;
	engine_logger::info!(target: "project_build", "Build completed: assets={asset_count}, bytes={asset_bytes}");
	Ok(output)
}

fn notify(window: &WebviewWindow) {
	let _ = window.emit(BUILD_CHANGED, ());
}

/// Choose an authored export input without importing or executing it.
#[tauri::command]
pub async fn editor_choose_export_file(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	expected_generation: u64,
	host: bool,
) -> Result<Option<String>, String> {
	trusted_window(&window)?;
	let shared = Arc::clone(&state.editor);
	tauri::async_runtime::spawn_blocking(move || {
		let check_scope = || -> Result<PathBuf, String> {
			let slot = shared.lock().map_err(|_| "Editor state lock failed")?;
			let workspace = slot.as_ref().ok_or("Open a project first")?;
			if workspace.generation != expected_generation {
				return Err("The export settings belong to another workspace".into());
			}
			Ok(workspace
				.project_path
				.parent()
				.ok_or("Project has no parent directory")?
				.to_path_buf())
		};
		let root = check_scope()?;
		let mut dialog = window
			.dialog()
			.file()
			.set_parent(&window)
			.set_directory(&root);
		if host {
			dialog = dialog.set_title("Choose a prebuilt project host");
			if cfg!(windows) {
				dialog = dialog.add_filter("Windows executable", &["exe"]);
			}
		} else {
			dialog = dialog.set_title("Choose a project runtime file");
		}
		let Some(file) = dialog.blocking_pick_file() else {
			return Ok(None);
		};
		trusted_window(&window)?;
		if check_scope()? != root {
			return Err("The project changed during file selection".into());
		}
		let selected = file.into_path().map_err(|error| error.to_string())?;
		project_export_relative_path(&root, &selected).map(Some)
	})
	.await
	.map_err(|error| error.to_string())?
}

fn project_export_relative_path(root: &Path, selected: &Path) -> Result<String, String> {
	// Native dialogs can return an ordinary drive path while the open manifest
	// has Windows' canonical (verbatim) prefix. Match the project ancestor,
	// then inspect each original child component before accepting its relative path.
	let ancestor = selected
		.ancestors()
		.skip(1)
		.find(|ancestor| {
			ancestor
				.canonicalize()
				.is_ok_and(|candidate| candidate == root)
		})
		.ok_or("Choose a file inside the project directory")?;
	check_export_picker_component(ancestor)?;
	let relative = selected
		.strip_prefix(ancestor)
		.map_err(|_| "Choose a file inside the project directory")?;
	let mut path = root.to_path_buf();
	let mut names = Vec::new();
	for component in relative.components() {
		let std::path::Component::Normal(name) = component else {
			return Err("Choose a portable project-relative path".into());
		};
		path.push(name);
		check_export_picker_component(&path)?;
		names.push(name.to_str().ok_or("Export paths must be valid Unicode")?);
	}
	if names.is_empty() || !path.is_file() {
		return Err("Choose a regular file inside the project directory".into());
	}
	Ok(names.join("/"))
}

fn check_export_picker_component(path: &Path) -> Result<(), String> {
	let metadata = path.symlink_metadata().map_err(|error| error.to_string())?;
	if metadata.file_type().is_symlink() {
		return Err("Linked export inputs are not allowed".into());
	}
	#[cfg(windows)]
	{
		use std::os::windows::fs::MetadataExt;
		if metadata.file_attributes() & 0x400 != 0 {
			return Err("Linked export inputs are not allowed".into());
		}
	}
	Ok(())
}

fn build_launch_command(
	build: Option<&compiler::InstalledProject>,
	expected_path: &Path,
) -> Result<Command, String> {
	let build = build.ok_or("Build a project before running its exported game")?;
	if build.path() != expected_path {
		return Err("The latest completed build changed; run the current build instead".into());
	}
	let mut command = Command::new(build.verified_executable()?);
	command.current_dir(build.path()).arg("--player");
	Ok(command)
}

#[cfg(test)]
#[path = "../../../tests/unit/commands/tests_build_launch.rs"]
mod tests_build_launch;
