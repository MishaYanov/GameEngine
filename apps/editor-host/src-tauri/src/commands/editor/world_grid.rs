use super::*;
use crate::editor::world_grid::WorldGridRequest;
use runtime::project::WorldGridPreview;

#[tauri::command]
pub async fn editor_preview_world_grid(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: WorldGridRequest,
) -> Result<WorldGridPreview, String> {
	trusted_window(&window)?;
	workspace(state, false, Some("preview_world_grid"), move |editor| {
		editor.preview_world_grid(&request)
	})
		.await
}

#[tauri::command]
pub async fn editor_create_world_grid(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: WorldGridRequest,
) -> Result<EditorSnapshotDto, String> {
	trusted_window(&window)?;
	workspace(state, false, Some("create_world_grid"), move |editor| {
		editor.create_world_grid(&request)
	})
		.await
}
