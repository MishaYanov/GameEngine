use super::*;
use crate::editor::probe_bake::{ProbeBakeRequest, ProbeBakeResult, ProbeBakeScope};

#[tauri::command]
pub async fn editor_bake_probe_grid(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: ProbeBakeRequest,
) -> Result<ProbeBakeResult, String> {
	trusted_window(&window)?;
	let work = workspace(
		state.clone(),
		false,
		Some("capture probe bake"),
		move |editor| editor.capture_probe_bake(request),
	)
	.await?;
	let id = work.worker_id().clone();
	let outcome = tauri::async_runtime::spawn_blocking(move || work.prepare())
		.await
		.map_err(|error| format!("Probe bake worker failed: {error}"))
		.and_then(|result| result);
	workspace(state, false, Some("publish probe grid"), move |editor| {
		editor.finish_probe_bake(&id, outcome)
	})
	.await
}

#[tauri::command]
pub async fn editor_cancel_probe_grid(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: ProbeBakeScope,
) -> Result<bool, String> {
	trusted_window(&window)?;
	workspace(state, false, None, move |editor| {
		editor.cancel_probe_bake(request)
	})
	.await
}
