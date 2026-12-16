use crate::project_location::ProjectLocation;
use crate::{
	editor::{project_gameplay, EditorWorkspace, ReloadPolicy},
	state::EditorState,
};
use bridge::editor::{
	EditorCapabilitiesDto, EditorCommandRequest, EditorSnapshotDto, ViewportBoundsDto,
	ViewportStatusDto,
};
use runtime::{
	collision::{Contact, DebugShape},
	editor::{CommandFactory, PrefabData},
};
use serde::Serialize;
use std::{
	path::Path,
	process::Command,
	sync::{
		atomic::{AtomicU64, Ordering},
		Arc, Mutex,
	},
	time::Instant,
};
use tauri::{Emitter, State, WebviewWindow};
mod agent_context;
pub use agent_context::*;
mod game_builder;
pub use game_builder::*;
mod world_builder;
pub use world_builder::*;
mod agent_proposals;
pub use agent_proposals::*;
mod agent_session;
pub use agent_session::*;
mod mcp_access;
pub use mcp_access::*;
mod asset_authoring;
pub use asset_authoring::*;
mod particle_preview;
pub use particle_preview::*;
mod asset_thumbnail;
pub use asset_thumbnail::*;
mod workspace_tools;
pub use workspace_tools::*;
mod orthographic;
pub use orthographic::*;
mod audio_audition;
pub use audio_audition::*;
mod feedback_audio;
pub use feedback_audio::*;
mod input_actions;
pub use input_actions::*;
mod linked_prefabs;
mod nested_props;
pub use nested_props::*;
mod nested_prop_refresh;
pub use nested_prop_refresh::*;
mod prop_overrides;
pub use prop_overrides::*;
mod prop_recovery;
pub use linked_prefabs::*;
pub use prop_recovery::*;
mod animation;
pub use animation::*;
mod animator;
pub use animator::*;
mod controls_graph;
pub use controls_graph::*;
mod material_asset;
pub use material_asset::*;
mod ui_document;
pub use ui_document::*;
mod authored_clip;
pub use authored_clip::*;
mod clip_timeline;
pub use clip_timeline::*;
mod camera;
pub use camera::*;
mod prop_preview;
pub use prop_preview::*;
mod build;
mod material_graph;
pub use build::*;
pub use material_graph::editor_compile_material_graph;
mod documents;
pub use documents::*;
mod document_recovery;
pub use document_recovery::*;
mod world_grid;
pub use world_grid::*;
mod terrain;
pub use terrain::*;
mod navigation;
pub use navigation::editor_navigation_floor_cells;
mod biome;
pub use biome::*;
mod probe_bake;
pub use probe_bake::*;
#[tauri::command]
pub async fn editor_preview_environment(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: crate::editor::environment_preview::EnvironmentPreviewRequest,
) -> Result<Option<runtime::environment_profile::RuntimeEnvironment>, String> {
	trusted_window(&window)?;
	workspace(state, true, Some("preview environment profile"), move |editor| editor.edit_environment_preview(request)).await
}
mod water;
pub use water::*;
mod watershed;
pub use watershed::*;
mod project_object_index;
pub use project_object_index::*;
mod foliage;
pub use foliage::*;
mod world_trail;
pub use world_trail::*;
mod world_edit;
pub use world_edit::*;
mod world_canopy;
pub use world_canopy::*;
mod additive_scenes;
pub use additive_scenes::*;
mod scene_verification;
pub use scene_verification::*;
mod scene_diagnostics;
pub use scene_diagnostics::*;
mod viewport;
pub use viewport::*;
mod viewport_menu;
pub use viewport_menu::*;
mod play_from_here;
pub use play_from_here::*;
mod playtest;
pub use playtest::*;

#[tauri::command]
pub fn editor_close_detached_panel(window: WebviewWindow, label: String) -> Result<(), String> {
	use tauri::Manager;
	trusted_window(&window)?;
	crate::panel_windows::close(window.app_handle(), &label)
}

pub(crate) fn trusted_window(window: &WebviewWindow) -> Result<(), String> {
	let url = window.url().map_err(|e| e.to_string())?;
	let packaged = (url.scheme() == "tauri" && url.host_str() == Some("localhost"))
		|| (matches!(url.scheme(), "http" | "https") && url.host_str() == Some("tauri.localhost"));
	let development = cfg!(debug_assertions)
		&& url.scheme() == "http"
		&& url.host_str() == Some("localhost")
		&& url.port() == Some(4200);
	if window.label() != "main" || !(packaged || development) {
		return Err("Editor commands require the trusted main application window".into());
	}
	Ok(())
}

async fn workspace<T: Send + 'static>(
	state: State<'_, EditorState>,
	invalidate: bool,
	diagnostic: Option<&'static str>,
	operation: impl FnOnce(&mut EditorWorkspace) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
	workspace_with_error(state, invalidate, diagnostic, operation).await
}

async fn workspace_with_error<T: Send + 'static, E: From<String> + Send + 'static>(
	state: State<'_, EditorState>,
	invalidate: bool,
	diagnostic: Option<&'static str>,
	operation: impl FnOnce(&mut EditorWorkspace) -> Result<T, E> + Send + 'static,
) -> Result<T, E> {
	let shared = Arc::clone(&state.editor);
	let viewport = Arc::clone(&state.viewport);
	tauri::async_runtime::spawn_blocking(move || {
		let started = diagnostic
			.filter(|_| log::log_enabled!(target: "editor", log::Level::Debug))
			.map(|_| Instant::now());
		let (result, preview_closed) = {
			let mut slot = shared.lock().map_err(|_| "Editor state lock failed".to_owned())?;
			let workspace = slot.as_mut().ok_or_else(|| "Open a scene before using the editor".to_owned())?;
			workspace.with_viewport_update(operation)
		};
		// Never hold the workspace mutex while taking the viewport mutex.
		if preview_closed || (invalidate && result.is_ok()) {
			viewport
				.lock()
				.map_err(|_| "Viewport state lock failed".to_owned())?
				.invalidate();
		}
		if let (Some(operation), Some(started)) = (diagnostic, started) {
			engine_logger::debug!(target: "editor", "Operation {operation}: accepted={}, elapsed_us={}", result.is_ok(), started.elapsed().as_micros());
		}
		result
	})
		.await
		.map_err(|e| {
			if matches!(&e, tauri::Error::JoinError(join) if join.is_panic()) {
				engine_logger::debug!(target: "editor", "Editor workspace worker panicked; panic hook owns the error record");
			} else {
				engine_logger::error!(target: "editor", "Editor workspace worker cancelled");
			}
			format!("Editor worker failed: {e}")
		})?
}

#[tauri::command]
pub fn editor_capabilities(window: WebviewWindow) -> Result<EditorCapabilitiesDto, String> {
	trusted_window(&window)?;
	let demo_project = crate::release_resources::EditorResources::for_window(&window)
		.is_ok_and(|resources| resources.demo_project_available());
	Ok(capabilities(demo_project))
}

fn capabilities(demo_project: bool) -> EditorCapabilitiesDto {
	EditorCapabilitiesDto {
		demo_project,
		state_machines: Some(runtime::state_machine::descriptor()),
		component_types: runtime::components::descriptors(),
		object_scripts: project_gameplay::script_descriptors(),
		incremental_commands: true,
		resumable_changes: true,
		protocol_version: 2,
		scene_schema_version: runtime::scene_data::CURRENT_SCHEMA_VERSION,
		commands: CommandFactory::capabilities(),
		gameplay_modules: project_gameplay::descriptors(),
		max_selection: 4096,
		max_history_entries: 128,
		history_budget_bytes: 16 * 1024 * 1024,
		embedded_viewport_supported: cfg!(target_os = "windows"),
		scene_warming_supported: cfg!(target_os = "windows"),
		scene_verification_supported: true,
		additive_scene_authoring: cfg!(target_os = "windows"),
		biome_authoring: true,
		pbr_materials: true,
		material_assets: true,
		probe_grid_baking: true,
		environment_profiles: true,
		playtest_traces: cfg!(target_os = "windows"),
		world_residency_authoring: cfg!(target_os = "windows"),
		mesh_visibility_authoring: true,
		document_recovery_supported: true,
		asset_thumbnails: true,
		animator_assets: true,
		controls_graph_assets: true,
		input_action_assets: true,
		sky_panorama_assets: true,
		primitive_assets: cfg!(target_os = "windows"),
	}
}

#[tauri::command]
pub async fn editor_snapshot(
	window: WebviewWindow,
	state: State<'_, EditorState>,
) -> Result<EditorSnapshotDto, String> {
	trusted_window(&window)?;
	workspace(state, false, None, |w| {
		w.backend.snapshot().map_err(|e| e.to_string())
	})
	.await
}
#[tauri::command]
pub async fn editor_execute(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: EditorCommandRequest,
) -> Result<EditorSnapshotDto, String> {
	trusted_window(&window)?;
	workspace(state, true, Some("execute"), move |w| w.execute(request)).await
}
fn backend_boundary(message: String) -> runtime::BackendError {
	runtime::BackendError {
		code: runtime::BackendErrorCode::InvalidCommand,
		message,
		current_revision: None,
	}
}
/// Atomically execute and capture only the changed UI data. A separate query
/// could observe another edit or workspace between receipt and synchronization.
#[tauri::command]
pub async fn editor_execute_incremental(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: EditorCommandRequest,
) -> Result<bridge::editor::EditorCommandUpdateDto, runtime::BackendError> {
	trusted_window(&window).map_err(backend_boundary)?;
	let update = workspace(state, true, Some("execute_incremental"), move |w| {
		Ok(w.execute_incremental(request))
	})
	.await
	.map_err(backend_boundary)??;
	let cursor = match &update {
		bridge::editor::EditorCommandUpdateDto::Snapshot { receipt, .. }
		| bridge::editor::EditorCommandUpdateDto::Delta { receipt, .. } => receipt.change_cursor,
	};
	let _ = window.emit("editor://changes-ready", cursor);
	Ok(update)
}
/// Small typed response for frequent commands. Full snapshots remain an
/// explicit query, so pointer motion and play input do not serialize the scene.
#[tauri::command]
pub async fn editor_execute_receipt(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: EditorCommandRequest,
) -> Result<runtime::CommandReceipt, runtime::BackendError> {
	trusted_window(&window).map_err(backend_boundary)?;
	let receipt = workspace(state, true, Some("execute_receipt"), move |w| {
		Ok(w.execute_receipt(request))
	})
	.await
	.map_err(backend_boundary)??;
	let _ = window.emit("editor://changes-ready", receipt.change_cursor);
	Ok(receipt)
}
#[tauri::command]
pub async fn editor_changes(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	cursor: u64,
) -> Result<runtime::events::ChangePage, runtime::BackendError> {
	trusted_window(&window).map_err(backend_boundary)?;
	workspace(state, false, None, move |w| {
		Ok(w.backend.changes_since(cursor))
	})
	.await
	.map_err(backend_boundary)?
}
#[tauri::command]
pub async fn editor_submit_import(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	path: String,
	position: [f32; 3],
	expected_revision: u64,
	reserved_bytes: usize,
) -> Result<crate::editor::AssetTicket, String> {
	trusted_window(&window)?;
	workspace(state, false, Some("submit_import"), move |w| {
		w.submit_import(path, position, expected_revision, reserved_bytes)
	})
	.await
}
#[tauri::command]
pub async fn editor_cancel_import(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	job_id: runtime::asset_jobs::AssetJobId,
	workspace_generation: u64,
) -> Result<bool, String> {
	trusted_window(&window)?;
	workspace(state, false, None, move |w| {
		w.cancel_import(job_id, workspace_generation)
	})
	.await
}
#[tauri::command]
pub async fn editor_drain_imports(
	window: WebviewWindow,
	state: State<'_, EditorState>,
) -> Result<Vec<crate::editor::AssetCompletion>, String> {
	trusted_window(&window)?;
	workspace(state, true, None, move |w| {
		w.drain_asset_jobs();
		Ok(w.recent_completions())
	})
	.await
}
#[derive(Serialize)]
pub struct ModelAssetDto {
	name: String,
	path: String,
	kind: &'static str,
	asset_id: Option<runtime::asset_catalog::AssetId>,
	fingerprint: Option<String>,
	revision: Option<u64>,
	source_path: Option<String>,
	mesh_count: Option<usize>,
	#[serde(skip_serializing_if = "Vec::is_empty")]
	meshes: Vec<ModelMeshDto>,
	#[serde(skip_serializing_if = "Option::is_none")]
	script_descriptor: Option<runtime::components::ScriptDescriptor>,
	#[serde(skip_serializing_if = "Vec::is_empty")]
	terrain_layers: Vec<runtime::asset_catalog::AssetId>,
}

#[derive(Serialize)]
struct ModelMeshDto {
	id: runtime::asset_catalog::MeshSubassetId,
	index: usize,
	name: String,
}

impl ModelAssetDto {
	fn from_asset(asset: &runtime::asset_catalog::PersistentAsset) -> Self {
		Self {
			name: Path::new(&asset.path)
				.file_stem()
				.and_then(|name| name.to_str())
				.unwrap_or("Asset")
				.into(),
			path: asset.path.clone(),
			kind: match asset.kind {
				runtime::asset_catalog::AssetKind::Model => "model",
				runtime::asset_catalog::AssetKind::Prefab => "prefab",
				runtime::asset_catalog::AssetKind::AudioClip => "audio_clip",
				runtime::asset_catalog::AssetKind::SkyPanorama => "sky_panorama",
				runtime::asset_catalog::AssetKind::AnimatorGraph => "animator_graph",
				runtime::asset_catalog::AssetKind::AnimationClip => "animation_clip",
				runtime::asset_catalog::AssetKind::ControlsGraph => "controls_graph",
				runtime::asset_catalog::AssetKind::Material => "material",
				runtime::asset_catalog::AssetKind::UiDocument => "ui_document",
				runtime::asset_catalog::AssetKind::InputActions => "input_actions",
				runtime::asset_catalog::AssetKind::Texture => "texture",
				runtime::asset_catalog::AssetKind::TerrainTile => "terrain_tile",
				runtime::asset_catalog::AssetKind::WaterRecipe => "water_recipe",
				runtime::asset_catalog::AssetKind::ProbeGrid => "probe_grid",
				runtime::asset_catalog::AssetKind::TerrainDrainage => "terrain_drainage",
				runtime::asset_catalog::AssetKind::BiomeRule => "biome_rule",
				runtime::asset_catalog::AssetKind::RustScript => "rust_script",
				runtime::asset_catalog::AssetKind::Scene => "scene",
			},
			asset_id: Some(asset.id.clone()),
			fingerprint: Some(asset.fingerprint.clone()),
			revision: Some(asset.revision),
			source_path: asset.source_path.clone(),
			mesh_count: (asset.kind == runtime::asset_catalog::AssetKind::Model)
				.then_some(asset.meshes.len()),
			script_descriptor: None,
			terrain_layers: if asset.kind == runtime::asset_catalog::AssetKind::TerrainTile {
				asset.dependencies.clone()
			} else {
				Vec::new()
			},
			meshes: asset
				.meshes
				.iter()
				.filter_map(|mesh| {
					let identity = mesh.identity.as_ref()?;
					Some(ModelMeshDto {
						id: identity.id.clone(),
						index: mesh.index,
						name: mesh.name.clone(),
					})
				})
				.collect(),
		}
	}

	fn soundtrack_file(path: &str) -> Self {
		Self {
			name: Path::new(path)
				.file_stem()
				.and_then(|name| name.to_str())
				.unwrap_or("Game audio")
				.into(),
			path: path.into(),
			kind: "game_audio",
			asset_id: None,
			fingerprint: None,
			revision: None,
			source_path: None,
			mesh_count: None,
			meshes: Vec::new(),
			script_descriptor: None,
			terrain_layers: Vec::new(),
		}
	}
}

fn editor_asset_catalog(
	asset_root: &Path,
	migrate_project: Option<&runtime::scene_catalog::SceneCatalog>,
) -> Result<Vec<ModelAssetDto>, String> {
	use runtime::asset_catalog::AssetKind;
	use runtime::assets::project_assets;

	let catalog = match migrate_project {
		Some(scenes) => project_assets::migrate_project_catalog(asset_root, scenes)?,
		None => project_assets::load_catalog(asset_root)?,
	};
	let mut assets: Vec<_> = catalog
		.assets
		.iter()
		.filter(|asset| asset.kind != AssetKind::Scene)
		.map(|asset| {
			let mut entry = ModelAssetDto::from_asset(asset);
			if asset.kind == AssetKind::RustScript {
				entry.script_descriptor = bridge::script_assets::read_source(asset_root, asset)
					.ok()
					.and_then(|source| bridge::script_assets::descriptor(asset, &source).ok());
			}
			entry
		})
		.collect();

	match bridge::project_audio::load(asset_root) {
		Ok(Some(soundtrack)) => {
			assets.extend(soundtrack.files().filter_map(|(path, _)| {
				catalog
					.by_path(path)
					.is_none()
					.then(|| ModelAssetDto::soundtrack_file(path))
			}));
		}
		Ok(None) => {}
		Err(error) => {
			engine_logger::warn!(target: "editor_assets", "Could not list game audio: {error}")
		}
	}
	assets.sort_by(|a, b| a.path.cmp(&b.path));
	Ok(assets)
}

#[cfg(test)]
#[path = "../../tests/unit/commands/editor/asset_dto_contract.rs"]
mod asset_dto_contract;
#[tauri::command]
pub async fn editor_assets(
	window: WebviewWindow,
	state: State<'_, EditorState>,
) -> Result<Vec<ModelAssetDto>, String> {
	trusted_window(&window)?;
	let shared = Arc::clone(&state.editor);
	tauri::async_runtime::spawn_blocking(move || {
		let slot = shared.lock().map_err(|_| "Editor state lock failed")?;
		let workspace = slot
			.as_ref()
			.ok_or("Open a scene before using the editor")?;
		let session = workspace.backend.session();
		let scenes = (!session.is_playing() && !session.has_transaction())
			.then_some(&session.project().scenes);
		editor_asset_catalog(&workspace.asset_root, scenes)
	})
	.await
	.map_err(|error| format!("Asset catalog worker failed: {error}"))?
}
#[tauri::command]
pub async fn editor_import_model(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	path: String,
	position: [f32; 3],
	expected_revision: u64,
	expected_generation: Option<u64>,
	expected_scene: Option<runtime::scene_catalog::SceneId>,
) -> Result<EditorSnapshotDto, String> {
	trusted_window(&window)?;
	workspace(state, true, Some("import_model"), move |w| {
		if expected_generation.is_some_and(|generation| generation != w.generation)
			|| expected_scene
				.as_ref()
				.is_some_and(|scene| scene != w.backend.session().active_scene_id())
		{
			return Err("The model placement belongs to another workspace or scene".into());
		}
		w.import_model(&path, position, expected_revision)
	})
	.await
}

// The editor clipboard carries the flat scene projection. File-backed Props
// always use component records, including captures inside a scene or variant.
#[derive(Serialize, serde::Deserialize)]
#[serde(remote = "PrefabData", deny_unknown_fields)]
struct CopiedPrefab {
	schema_version: u32,
	entities: Vec<runtime::scene_data::EntityData>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	gameplay: Option<runtime::editor::PrefabGameplay>,
	#[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
	reference_slots: std::collections::BTreeMap<String, runtime::EntityKey>,
	#[serde(
		default,
		skip_serializing_if = "runtime::linked_prefab::PropComposition::is_empty"
	)]
	composition: runtime::linked_prefab::PropComposition,
}

#[derive(Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum PrefabTransfer {
	Source(PrefabData),
	Copy(#[serde(with = "CopiedPrefab")] PrefabData),
}

#[tauri::command]
pub async fn editor_export_prefab(
	window: WebviewWindow,
	state: State<'_, EditorState>,
) -> Result<PrefabTransfer, String> {
	trusted_window(&window)?;
	workspace(state, false, Some("export_prefab"), |w| {
		w.backend
			.session()
			.export_prefab()
			.map(PrefabTransfer::Copy)
	})
	.await
}
#[tauri::command]
pub async fn editor_instantiate_prefab(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	prefab: PrefabTransfer,
	position: [f32; 3],
	expected_revision: u64,
) -> Result<EditorSnapshotDto, String> {
	trusted_window(&window)?;
	workspace(state, true, Some("instantiate_prefab"), move |w| {
		let (PrefabTransfer::Copy(prefab) | PrefabTransfer::Source(prefab)) = prefab;
		w.instantiate_prefab(prefab, position, expected_revision)
	})
	.await
}
#[derive(Serialize)]
pub struct PrefabPathDto {
	path: String,
}
#[tauri::command]
pub async fn editor_save_prefab(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	path: String,
	expected_revision: u64,
) -> Result<PrefabPathDto, String> {
	trusted_window(&window)?;
	workspace(state, false, Some("save_prefab"), move |w| {
		w.save_prefab(&path, expected_revision)
			.map(|path| PrefabPathDto { path })
	})
	.await
}
#[tauri::command]
pub async fn editor_load_prefab(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	path: String,
	position: [f32; 3],
	expected_revision: u64,
) -> Result<EditorSnapshotDto, String> {
	trusted_window(&window)?;
	workspace(state, true, Some("load_prefab"), move |w| {
		w.load_prefab(&path, position, expected_revision)
	})
	.await
}
#[cfg(test)]
#[path = "../../tests/unit/commands/tests_gameplay_metadata.rs"]
mod tests_gameplay_metadata;
