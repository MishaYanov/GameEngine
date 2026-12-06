use super::*;
use crate::editor::water::{WaterPreviewDto, WaterPreviewRequest, WaterPreviewScope};
use runtime::{scene_catalog::SceneId, water::WaterRecipe, EntityKey};

#[tauri::command]
pub async fn editor_preview_water_surface(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: WaterPreviewRequest,
) -> Result<WaterPreviewDto, String> {
	trusted_window(&window)?;
	workspace(state, true, Some("preview water surface"), move |editor| {
		editor.create_water_preview(request)
	})
	.await
}

#[tauri::command]
pub async fn editor_commit_water_surface(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: WaterPreviewScope,
) -> Result<EditorSnapshotDto, String> {
	trusted_window(&window)?;
	workspace(state, true, Some("commit water surface"), move |editor| {
		editor.apply_water_preview(request)
	})
	.await
}

#[tauri::command]
pub async fn editor_cancel_water_preview(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: WaterPreviewScope,
) -> Result<(), String> {
	trusted_window(&window)?;
	workspace(state, true, None, move |editor| {
		editor.cancel_water_preview(request)
	})
	.await
}

#[tauri::command]
pub async fn editor_load_water_recipe(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	scene_id: SceneId,
	expected_generation: u64,
	expected_revision: u64,
	key: EntityKey,
) -> Result<WaterRecipe, String> {
	trusted_window(&window)?;
	workspace(state, false, None, move |editor| {
		editor.water_recipe(&scene_id, expected_generation, expected_revision, &key)
	})
	.await
}
