use super::*;
use crate::editor::world_trail::{SavedTrail, TrailPreview, TrailRequest};
use runtime::scene_catalog::SceneId;

#[tauri::command]
pub async fn editor_list_world_trails(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	world_id: SceneId,
	expected_generation: u64,
) -> Result<Vec<SavedTrail>, String> {
	trusted_window(&window)?;
	workspace(state, false, Some("list_world_trails"), move |editor| {
		if expected_generation != editor.generation {
			return Err("The project changed before reading its trails".into());
		}
		editor.list_world_trails(&world_id)
	})
		.await
}

#[tauri::command]
pub async fn editor_preview_world_trail(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: TrailRequest,
) -> Result<TrailPreview, String> {
	trusted_window(&window)?;
	workspace(state, false, Some("preview_world_trail"), move |editor| {
		editor.preview_world_trail(&request)
	})
		.await
}

#[tauri::command]
pub async fn editor_apply_world_trail(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: TrailRequest,
	preview_hash: String,
) -> Result<EditorSnapshotDto, String> {
	trusted_window(&window)?;
	workspace(state, true, Some("apply_world_trail"), move |editor| {
		editor.apply_world_trail(&request, &preview_hash)
	})
		.await
}
