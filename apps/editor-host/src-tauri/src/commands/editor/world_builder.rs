use super::*;
use crate::editor::game_builder::BuilderRequest;
use serde_json::Value;

#[tauri::command]
pub async fn editor_world_builder(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: BuilderRequest,
) -> Result<Value, String> {
	trusted_window(&window)?;
	if matches!(request.action.as_str(), "import_world" | "export_world") {
		return super::game_builder::editor_game_builder(window, state, request).await;
	}
	let redraw = matches!(
		request.action.as_str(),
		"apply" | "view" | "close_view" | "cancel"
	);
	workspace(state, redraw, Some("world_builder"), move |active| {
		active.world_builder(request)
	})
	.await
}
