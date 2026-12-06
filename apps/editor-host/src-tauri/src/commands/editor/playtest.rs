//! Host-chosen local playtest files and revision-fenced authoring commands.

use std::path::PathBuf;

use runtime::{
	playtest::{read_trace, validate_trace_output, write_trace, PlaytestReplay},
	playtest_trace::{PlaytestComparison, PlaytestRouteSummary},
};
use tauri_plugin_dialog::DialogExt;

use super::*;
use crate::editor::playtest::EditorPlaytestStatus;

#[tauri::command]
pub async fn editor_playtest_arm(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	expected_generation: u64,
	expected_revision: u64,
) -> Result<(), String> {
	check_window(&window)?;
	let inputs = workspace(state.clone(), false, None, move |workspace| {
		workspace.capture_playtest_inputs(expected_generation, expected_revision, None)
	})
	.await?;
	let verified = tauri::async_runtime::spawn_blocking(move || inputs.verify())
		.await
		.map_err(|e| e.to_string())??;
	check_window(&window)?;
	workspace(state, false, None, move |workspace| {
		workspace.arm_verified_playtest(expected_generation, expected_revision, verified)
	})
	.await
}

#[tauri::command]
pub async fn editor_playtest_status(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	expected_generation: u64,
) -> Result<EditorPlaytestStatus, String> {
	check_window(&window)?;
	workspace(state, false, None, move |workspace| {
		workspace.check_playtest_generation(expected_generation)?;
		Ok(workspace.playtest_status())
	})
	.await
}

#[tauri::command]
pub async fn editor_playtest_export(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	expected_generation: u64,
) -> Result<Option<PlaytestRouteSummary>, String> {
	check_window(&window)?;
	check_generation(state.clone(), expected_generation).await?;
	let dialog_window = window.clone();
	let target = tauri::async_runtime::spawn_blocking(move || {
		dialog_window
			.dialog()
			.file()
			.set_parent(&dialog_window)
			.set_title("Export Playtest")
			.set_file_name("playtest.json")
			.add_filter("Playtest trace", &["json"])
			.blocking_save_file()
			.map(|file| {
				let path = file.into_path().map_err(|e| e.to_string())?;
				validate_trace_output(&path)
			})
			.transpose()
	})
	.await
	.map_err(|e| e.to_string())??;
	let Some(target) = target else {
		return Ok(None);
	};
	check_window(&window)?;
	let trace = workspace(state.clone(), false, None, move |workspace| {
		workspace.check_playtest_generation(expected_generation)?;
		workspace.capture_playtest_export()
	})
	.await?;
	let writing = Arc::clone(&trace);
	let summary = tauri::async_runtime::spawn_blocking(move || {
		let summary = writing.summary()?;
		write_trace(&target, &writing)?;
		Ok::<_, String>(summary)
	})
	.await
	.map_err(|e| e.to_string())??;
	let published = summary.clone();
	// Publication is durable even if the author switches projects while it runs.
	let _ = workspace(state, false, None, move |workspace| {
		workspace.check_playtest_generation(expected_generation)?;
		workspace.finish_playtest_export(&trace, published);
		Ok(())
	})
	.await;
	Ok(Some(summary))
}

#[tauri::command]
pub async fn editor_playtest_open_replay(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	expected_generation: u64,
	expected_revision: u64,
) -> Result<Option<bool>, String> {
	check_window(&window)?;
	check_generation(state.clone(), expected_generation).await?;
	let dialog_window = window.clone();
	let trace = tauri::async_runtime::spawn_blocking(move || {
		pick_trace(&dialog_window, "Replay Playtest")?
			.map(|path| read_trace(&path))
			.transpose()
	})
	.await
	.map_err(|e| e.to_string())??;
	let Some(trace) = trace else { return Ok(None) };
	let entry = trace.identity.entry_scene_id.clone();
	let inputs = workspace(state.clone(), false, None, move |workspace| {
		workspace.capture_playtest_inputs(expected_generation, expected_revision, Some(&entry))
	})
	.await?;
	let (driver, source) = tauri::async_runtime::spawn_blocking(move || {
		let verified = inputs.verify()?;
		let driver = PlaytestReplay::new(trace, &verified.identity, &verified.project)?;
		Ok::<_, String>((driver, verified.source))
	})
	.await
	.map_err(|e| e.to_string())??;
	check_window(&window)?;
	let cursor = workspace(state, true, None, move |workspace| {
		workspace.start_verified_playtest(
			expected_generation,
			expected_revision,
			driver,
			&source,
		)?;
		Ok(workspace.backend.change_cursor())
	})
	.await?;
	let _ = window.emit("editor://changes-ready", cursor);
	Ok(Some(true))
}

#[tauri::command]
pub async fn editor_playtest_compare(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	expected_generation: u64,
) -> Result<Option<PlaytestComparison>, String> {
	check_window(&window)?;
	check_generation(state.clone(), expected_generation).await?;
	let comparison = tauri::async_runtime::spawn_blocking(move || {
		let Some(baseline) = pick_trace(&window, "Select Baseline Playtest")? else {
			return Ok(None);
		};
		let baseline = read_trace(&baseline)?.summary()?;
		let Some(revised) = pick_trace(&window, "Select Revised Playtest")? else {
			return Ok(None);
		};
		let revised = read_trace(&revised)?.summary()?;
		Ok::<_, String>(Some(baseline.compare(revised)))
	})
	.await
	.map_err(|e| e.to_string())??;
	check_generation(state, expected_generation).await?;
	Ok(comparison)
}

#[tauri::command]
pub async fn editor_playtest_cancel(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	expected_generation: u64,
) -> Result<(), String> {
	check_window(&window)?;
	let cursor = workspace(state, true, None, move |workspace| {
		workspace.check_playtest_generation(expected_generation)?;
		workspace.cancel_playtest()?;
		Ok(workspace.backend.change_cursor())
	})
	.await?;
	let _ = window.emit("editor://changes-ready", cursor);
	Ok(())
}

fn check_window(window: &WebviewWindow) -> Result<(), String> {
	trusted_window(window)?;
	if !cfg!(target_os = "windows") {
		return Err("Playtest tools require the Windows native viewport".into());
	}
	Ok(())
}

async fn check_generation(state: State<'_, EditorState>, generation: u64) -> Result<(), String> {
	workspace(state, false, None, move |workspace| {
		workspace.check_playtest_generation(generation)
	})
	.await
}

fn pick_trace(window: &WebviewWindow, title: &str) -> Result<Option<PathBuf>, String> {
	check_window(window)?;
	window
		.dialog()
		.file()
		.set_parent(window)
		.set_title(title)
		.add_filter("Playtest trace", &["json"])
		.blocking_pick_file()
		.map(|file| file.into_path().map_err(|e| e.to_string()))
		.transpose()
}
