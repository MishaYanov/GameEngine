use super::{EditorState, State, WebviewWindow, trusted_window, workspace};
use crate::editor::additive_scenes::AdditiveScenesDto;
use runtime::scene_catalog::SceneId;

#[tauri::command]
pub async fn editor_get_additive_scenes(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	expected_generation: u64,
) -> Result<AdditiveScenesDto, String> {
	trusted_window(&window)?;
	workspace(state, false, None, move |editor| {
		if editor.generation != expected_generation {
			return Err("The additive view belongs to another workspace".into());
		}
		Ok(editor.additive_scenes())
	})
	.await
}

#[tauri::command]
pub async fn editor_set_additive_scene(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	expected_generation: u64,
	expected_revision: u64,
	scene_id: SceneId,
	visible: bool,
) -> Result<AdditiveScenesDto, String> {
	trusted_window(&window)?;
	workspace(state, true, Some("set additive scene"), move |editor| {
		if editor.generation != expected_generation {
			return Err("The additive view belongs to another workspace".into());
		}
		editor.set_additive_scene(expected_revision, scene_id, visible)
	})
	.await
}
