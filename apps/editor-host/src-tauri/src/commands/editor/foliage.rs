use super::*;
use crate::editor::foliage::{FoliagePreview, FoliageRequest};

#[tauri::command]
pub async fn editor_preview_foliage(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: FoliageRequest,
) -> Result<FoliagePreview, String> {
	trusted_window(&window)?;
	workspace(state, false, Some("preview_foliage"), move |editor| {
		editor.preview_foliage(&request)
	})
		.await
}

#[tauri::command]
pub async fn editor_apply_foliage(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: FoliageRequest,
	preview_hash: String,
) -> Result<EditorSnapshotDto, String> {
	trusted_window(&window)?;
	workspace(state, true, Some("apply_foliage"), move |editor| {
		editor.apply_foliage(&request, &preview_hash)
	})
		.await
}
