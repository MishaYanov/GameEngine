use super::*;
use runtime::npc_navigation::{floor_cells_from_colliders, WalkableCell};

static FLOOR_BAKE_WORKER: Mutex<()> = Mutex::new(());

#[tauri::command]
pub async fn editor_navigation_floor_cells(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	clearance_height: f32,
	expected_generation: u64,
	expected_revision: u64,
) -> Result<Vec<WalkableCell>, String> {
	trusted_window(&window)?;
	let (document, selection) = workspace(state.clone(), false, None, move |editor| {
		if editor.generation != expected_generation {
			return Err("Navigation floor selection belongs to a closed project".into());
		}
		editor.check_revision(expected_revision)?;
		let session = editor.backend.session();
		if session.is_playing() || session.has_transaction() {
			return Err(
				"Stop Play and finish the current edit before deriving navigation cells".into(),
			);
		}
		if !(1..=256).contains(&session.selection().len()) {
			return Err("Select 1 to 256 walkable floor colliders".into());
		}
		Ok((session.authored_document(), session.selection().to_vec()))
	})
	.await?;
	let floors = selection.clone();
	let cells = tauri::async_runtime::spawn_blocking(move || {
		let _worker = FLOOR_BAKE_WORKER
			.try_lock()
			.map_err(|_| "A navigation floor bake is already running")?;
		floor_cells_from_colliders(&document, &floors, clearance_height)
	})
	.await
	.map_err(|error| format!("Navigation floor worker failed: {error}"))??;
	workspace(state, false, None, move |editor| {
		editor.check_revision(expected_revision)?;
		let session = editor.backend.session();
		if editor.generation != expected_generation
			|| session.selection() != selection
			|| session.is_playing()
			|| session.has_transaction()
		{
			return Err("The floor selection changed during the navigation bake".into());
		}
		Ok(cells)
	})
	.await
}
