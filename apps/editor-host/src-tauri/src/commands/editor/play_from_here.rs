//! Start a temporary native run without changing the authored scene or spawn.
use super::*;
use runtime::scene_catalog::SceneId;

#[tauri::command]
pub async fn editor_play_from_here(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	expected_revision: u64,
	expected_generation: u64,
	scene_id: SceneId,
	world_id: SceneId,
	position: [f32; 3],
	heading_radians: Option<f32>,
) -> Result<EditorSnapshotDto, String> {
	trusted_window(&window)?;
	let (snapshot, change_cursor) =
		workspace(state, true, Some("play_from_here"), move |workspace| {
			workspace.check_revision(expected_revision)?;
			if workspace.uses_portable_playtest_input() {
				return Err("Start the playtest from the scene's authored Play entry".into());
			}
			if workspace.generation != expected_generation
				|| workspace.backend.session().active_scene_id() != &scene_id
			{
				return Err("The start point belongs to a previous Editor scene".into());
			}
			let receipt = workspace
				.backend
				.start_play_from_here(expected_revision, world_id, position, heading_radians)
				.map_err(|error| error.to_string())?;
			let snapshot = workspace
				.backend
				.snapshot()
				.map_err(|error| error.to_string())?;
			Ok((snapshot, receipt.change_cursor))
		})
			.await?;
	let _ = window.emit("editor://changes-ready", change_cursor);
	Ok(snapshot)
}
