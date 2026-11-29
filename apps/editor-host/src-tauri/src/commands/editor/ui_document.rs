use super::*;
use bridge::ui_document::{UiDocument, UiRect};
use runtime::{
	asset_catalog::{AssetId, AssetKind, PersistentAsset},
	assets::project_assets,
};

#[derive(Serialize)]
pub struct UiDocumentEntry {
	id: AssetId,
	path: String,
	fingerprint: String,
}

impl From<PersistentAsset> for UiDocumentEntry {
	fn from(asset: PersistentAsset) -> Self {
		Self {
			id: asset.id,
			path: asset.path,
			fingerprint: asset.fingerprint,
		}
	}
}

#[derive(Serialize)]
pub struct UiDocumentDto {
	#[serde(flatten)]
	entry: UiDocumentEntry,
	document: UiDocument,
}

fn check(current: &EditorWorkspace, generation: u64, revision: u64) -> Result<(), String> {
	if current.generation != generation {
		return Err("UI Editor belongs to a closed project".into());
	}
	current.check_revision(revision)
}

#[tauri::command]
pub async fn editor_list_ui_documents(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	expected_generation: u64,
	expected_revision: u64,
) -> Result<Vec<UiDocumentEntry>, String> {
	trusted_window(&window)?;
	workspace(state, false, None, move |current| {
		check(current, expected_generation, expected_revision)?;
		Ok(project_assets::load_catalog(&current.asset_root)?
			.assets
			.into_iter()
			.filter(|asset| asset.kind == AssetKind::UiDocument)
			.map(Into::into)
			.collect())
	})
	.await
}

#[tauri::command]
pub async fn editor_load_ui_document(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	asset_id: AssetId,
	expected_generation: u64,
	expected_revision: u64,
) -> Result<UiDocumentDto, String> {
	trusted_window(&window)?;
	workspace(state, false, None, move |current| {
		check(current, expected_generation, expected_revision)?;
		let (asset, document) = bridge::ui_document::load_project(&current.asset_root, &asset_id)?;
		Ok(UiDocumentDto {
			entry: asset.into(),
			document,
		})
	})
	.await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)] // Tauri exposes the asset edit fields in its public request.
pub async fn editor_save_ui_document(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	asset_id: Option<AssetId>,
	expected_fingerprint: Option<String>,
	path: Option<String>,
	document: UiDocument,
	expected_generation: u64,
	expected_revision: u64,
) -> Result<UiDocumentDto, String> {
	trusted_window(&window)?;
	workspace(state, false, Some("save_ui_document"), move |current| {
		check(current, expected_generation, expected_revision)?;
		if current.backend.session().is_playing() || current.backend.session().has_transaction() {
			return Err("Stop Play and finish the scene edit before saving UI".into());
		}
		let (destination, previous) =
			match (asset_id.as_ref(), expected_fingerprint.as_deref(), path) {
				(Some(id), Some(fingerprint), None) => {
					let catalog = project_assets::load_catalog(&current.asset_root)?;
					let asset = catalog
						.by_id(id)
						.ok_or("UI document identity is unavailable")?;
					(asset.path.clone(), Some((id, fingerprint)))
				}
				(None, None, Some(path)) => (path, None),
				_ => {
					return Err(
						"Create requires a path. Save requires an asset ID and fingerprint.".into(),
					);
				}
			};
		current.validate_asset_destination(&destination)?;
		let asset = project_assets::prepare_ui_document(
			&current.asset_root,
			&destination,
			previous,
			&document,
		)?
		.publish()?;
		Ok(UiDocumentDto {
			entry: asset.into(),
			document,
		})
	})
	.await
}

#[tauri::command]
pub async fn editor_assign_game_hud(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	asset_id: Option<AssetId>,
	slot: Option<String>,
	expected_generation: u64,
	expected_revision: u64,
) -> Result<EditorSnapshotDto, String> {
	trusted_window(&window)?;
	workspace(state, false, Some("assign_game_hud"), move |current| {
		check(current, expected_generation, expected_revision)?;
		if let Some(id) = &asset_id {
			bridge::ui_document::load_project(&current.asset_root, id)?;
		}
		let mut project = current.backend.session().project().clone();
		match slot.as_deref().unwrap_or("hud") {
			"hud" => project.game_hud = asset_id,
			"pause" => project.game_pause_ui = asset_id,
			_ => return Err("Invalid game UI document slot".into()),
		}
		current.execute(EditorCommandRequest {
			expected_revision,
			command: bridge::editor::EditorCommandDto::SetProject { project },
		})
	})
	.await
}

#[tauri::command]
pub fn editor_preview_ui_document(
	window: WebviewWindow,
	document: UiDocument,
	width: f32,
	height: f32,
) -> Result<Vec<UiRect>, String> {
	trusted_window(&window)?;
	document.layout(width, height)
}
