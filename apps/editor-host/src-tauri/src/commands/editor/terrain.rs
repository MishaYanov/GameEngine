use super::*;
use crate::editor::terrain::{CommitTerrainStrokeRequest, CreateTerrainTileRequest};
use runtime::{
	asset_registry::AssetRef,
	assets::{bake_mesh_collider, bake_terrain_collider, CollisionBakeKind},
	scene_data::ColliderData,
	EntityKey,
};

static COLLIDER_BAKE: Mutex<()> = Mutex::new(());

#[tauri::command]
pub async fn editor_create_terrain_tile(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: CreateTerrainTileRequest,
) -> Result<EditorSnapshotDto, String> {
	trusted_window(&window)?;
	workspace(state, true, Some("create terrain tile"), move |editor| {
		editor.create_terrain_tile(request)
	})
	.await
}

#[tauri::command]
pub async fn editor_commit_terrain_stroke(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: CommitTerrainStrokeRequest,
) -> Result<EditorSnapshotDto, String> {
	trusted_window(&window)?;
	workspace(state, true, Some("commit terrain stroke"), move |editor| {
		editor.commit_terrain_stroke(request)
	})
	.await
}

fn selected_mesh(
	editor: &EditorWorkspace,
	key: &EntityKey,
	generation: u64,
	revision: u64,
) -> Result<AssetRef, String> {
	if editor.generation != generation {
		return Err("Collider bake belongs to a closed project".into());
	}
	editor.check_revision(revision)?;
	let session = editor.backend.session();
	if session.is_playing() || session.has_transaction() {
		return Err("Stop Play and finish the current edit before baking a collider".into());
	}
	if session.selection() != std::slice::from_ref(key) {
		return Err("Select one mesh to bake its collider".into());
	}
	let document = session.authored_document();
	let entity = document
		.entities
		.iter()
		.find(|entity| &entity.key == key && entity.has_mesh_component())
		.ok_or("The selected object needs a Mesh Renderer")?;
	entity.model_reference()
}

async fn bake_selected_collider(
	state: State<'_, EditorState>,
	key: EntityKey,
	expected_generation: u64,
	expected_revision: u64,
	bake: impl FnOnce(&Path, &AssetRef) -> Result<ColliderData, String> + Send + 'static,
) -> Result<ColliderData, String> {
	let selected = key.clone();
	let (root, reference) = workspace(state.clone(), false, None, move |editor| {
		let reference = selected_mesh(editor, &selected, expected_generation, expected_revision)?;
		Ok((editor.asset_root.clone(), reference))
	})
	.await?;
	let collider = tauri::async_runtime::spawn_blocking(move || {
		let _worker = COLLIDER_BAKE
			.try_lock()
			.map_err(|_| "A collider bake is already running")?;
		bake(&root, &reference)
	})
	.await
	.map_err(|error| format!("Collider bake worker failed: {error}"))??;
	workspace(state, false, None, move |editor| {
		selected_mesh(editor, &key, expected_generation, expected_revision)?;
		Ok(collider)
	})
	.await
}

#[tauri::command]
pub async fn editor_bake_mesh_collider(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	key: EntityKey,
	kind: CollisionBakeKind,
	expected_generation: u64,
	expected_revision: u64,
) -> Result<ColliderData, String> {
	trusted_window(&window)?;
	bake_selected_collider(
		state,
		key,
		expected_generation,
		expected_revision,
		move |root, reference| bake_mesh_collider(root, reference, kind),
	)
	.await
}

#[tauri::command]
pub async fn editor_bake_terrain_collider(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	key: EntityKey,
	expected_generation: u64,
	expected_revision: u64,
) -> Result<ColliderData, String> {
	trusted_window(&window)?;
	bake_selected_collider(
		state,
		key,
		expected_generation,
		expected_revision,
		bake_terrain_collider,
	)
	.await
}
