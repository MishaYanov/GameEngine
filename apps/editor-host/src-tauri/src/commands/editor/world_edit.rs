use super::*;
use crate::editor::world_edit::{WorldClearPreview, WorldClearRequest};

#[tauri::command]
pub async fn editor_preview_world_clear(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: WorldClearRequest,
) -> Result<WorldClearPreview, String> {
	trusted_window(&window)?;
	workspace(state, false, Some("preview_world_clear"), move |editor| {
		editor.preview_world_clear(&request)
	})
		.await
}

#[tauri::command]
pub async fn editor_apply_world_clear(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: WorldClearRequest,
	preview_hash: String,
) -> Result<EditorSnapshotDto, String> {
	trusted_window(&window)?;
	workspace(state, true, Some("apply_world_clear"), move |editor| {
		editor.apply_world_clear(&request, &preview_hash)
	})
		.await
}
