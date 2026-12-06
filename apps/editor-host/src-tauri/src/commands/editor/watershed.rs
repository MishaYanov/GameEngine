use super::*;
use crate::editor::watershed::{
	WatershedCancelRequest, WatershedDraftRequest, WatershedPreview, WatershedPreviewRequest,
};

#[tauri::command]
pub async fn editor_preview_watershed(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: WatershedPreviewRequest,
) -> Result<WatershedPreview, String> {
	trusted_window(&window)?;
	let work = workspace(
		state.clone(),
		true,
		Some("begin watershed"),
		move |editor| editor.capture_watershed(request),
	)
	.await?;
	let id = work.id().clone();
	let outcome = tauri::async_runtime::spawn_blocking(move || work.prepare())
		.await
		.map_err(|error| format!("Watershed worker failed: {error}"))
		.and_then(|result| result);
	workspace(state, true, Some("preview watershed"), move |editor| {
		editor.finish_watershed(&id, outcome)
	})
	.await
}

#[tauri::command]
pub async fn editor_commit_watershed(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: WatershedDraftRequest,
) -> Result<EditorSnapshotDto, String> {
	trusted_window(&window)?;
	workspace(state, true, Some("commit watershed"), move |editor| {
		editor.commit_watershed(request)
	})
	.await
}

#[tauri::command]
pub async fn editor_cancel_watershed(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: WatershedCancelRequest,
) -> Result<(), String> {
	trusted_window(&window)?;
	workspace(state, true, None, move |editor| {
		editor.cancel_watershed(request)
	})
	.await
}
