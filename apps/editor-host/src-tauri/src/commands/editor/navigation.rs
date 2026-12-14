use super::*;
use runtime::npc_navigation::{
	WalkableCell, collision_floor_cells, collision_floor_cells_with_terrain,
	floor_cells_from_colliders,
};

static FLOOR_BAKE_WORKER: Mutex<()> = Mutex::new(());

#[tauri::command]
pub async fn editor_navigation_floor_cells(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	clearance_height: f32,
	clip_obstacles: Option<bool>,
	expected_generation: u64,
	expected_revision: u64,
) -> Result<Vec<WalkableCell>, String> {
	trusted_window(&window)?;
	let clip_obstacles = clip_obstacles.unwrap_or(false);
	let (document, selection, physics, asset_root) =
		workspace(state.clone(), false, None, move |editor| {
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
			let physics = if clip_obstacles {
				session
					.project()
					.rigid_body_scenes
					.iter()
					.find(|physics| &physics.scene_id == session.active_scene_id())
					.cloned()
			} else {
				None
			};
			Ok((
				session.authored_document(),
				session.selection().to_vec(),
				physics,
				editor.asset_root.clone(),
			))
		})
		.await?;
	let floors = selection.clone();
	let cells = tauri::async_runtime::spawn_blocking(move || {
		let _worker = FLOOR_BAKE_WORKER
			.try_lock()
			.map_err(|_| "A navigation floor bake is already running")?;
		if !clip_obstacles {
			return floor_cells_from_colliders(&document, &floors, clearance_height);
		}
		let selection: std::collections::HashSet<_> = floors.iter().collect();
		if document
			.entities
			.iter()
			.any(|entity| entity.terrain_tile.is_some() && selection.contains(&entity.key))
		{
			let terrain = bridge::terrain_asset::prepare_colliders(&asset_root, &document)?;
			return collision_floor_cells_with_terrain(
				&document,
				&floors,
				clearance_height,
				physics.as_ref(),
				&terrain,
			);
		}
		collision_floor_cells(&document, &floors, clearance_height, physics.as_ref())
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
