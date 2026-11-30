use super::*;
use crate::editor::world_canopy::{CanopyStatus, WorldCanopyRequest};
use runtime::scene_catalog::SceneId;

#[tauri::command]
pub async fn editor_world_canopy_status(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	world_id: SceneId,
	expected_generation: u64,
	expected_revision: u64,
) -> Result<Vec<CanopyStatus>, String> {
	trusted_window(&window)?;
	let inputs = workspace(state.clone(), false, None, move |editor| {
		editor.check_canopy_workspace(expected_generation, expected_revision)?;
		editor.capture_canopies(&world_id, None)
	})
		.await?;
	let statuses = tauri::async_runtime::spawn_blocking(move || inputs.statuses())
		.await
		.map_err(|error| error.to_string())??;
	workspace(state, false, None, move |editor| {
		editor.check_canopy_workspace(expected_generation, expected_revision)?;
		Ok(statuses)
	})
		.await
}

#[tauri::command]
pub async fn editor_rebuild_world_canopy(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: WorldCanopyRequest,
) -> Result<EditorSnapshotDto, String> {
	trusted_window(&window)?;
	let captured_request = request.clone();
	let inputs = workspace(state.clone(), false, None, move |editor| {
		editor.check_canopy_workspace(
			captured_request.expected_generation,
			captured_request.expected_revision,
		)?;
		editor.backend.session().check_canopy_scope(
			captured_request.expected_revision,
			&captured_request.world,
			&captured_request.cell,
		)?;
		editor.capture_canopies(&captured_request.world, Some(&captured_request.cell))
	})
		.await?;
	let candidate = tauri::async_runtime::spawn_blocking(move || inputs.build())
		.await
		.map_err(|error| error.to_string())??;
	workspace(state, true, Some("rebuild_world_canopy"), move |editor| {
		editor.apply_canopy_candidate(&request, candidate)
	})
		.await
}
