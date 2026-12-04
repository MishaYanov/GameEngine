use super::*;
use runtime::{
	asset_registry::AssetRef, assets::bake_terrain_collider, scene_data::ColliderData, EntityKey,
};

fn selected_mesh(
	editor: &EditorWorkspace,
	key: &EntityKey,
	generation: u64,
	revision: u64,
) -> Result<AssetRef, String> {
	if editor.generation != generation {
		return Err("Terrain bake belongs to a closed project".into());
	}
	editor.check_revision(revision)?;
	let session = editor.backend.session();
	if session.is_playing() || session.has_transaction() {
		return Err("Stop Play and finish the current edit before baking terrain".into());
	}
	if session.selection() != std::slice::from_ref(key) {
		return Err("Select the terrain mesh to bake its collider".into());
	}
	let document = session.authored_document();
	let entity = document
		.entities
		.iter()
		.find(|entity| &entity.key == key && entity.has_mesh_component())
		.ok_or("The selected object needs a Mesh Renderer")?;
	entity.model_reference()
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
	let selected = key.clone();
	let (root, reference) = workspace(state.clone(), false, None, move |editor| {
		let reference = selected_mesh(editor, &selected, expected_generation, expected_revision)?;
		Ok((editor.asset_root.clone(), reference))
	})
	.await?;
	let collider =
		tauri::async_runtime::spawn_blocking(move || bake_terrain_collider(&root, &reference))
			.await
			.map_err(|e| format!("Terrain bake worker failed: {e}"))??;
	workspace(state, false, None, move |editor| {
		selected_mesh(editor, &key, expected_generation, expected_revision)?;
		Ok(collider)
	})
	.await
}
