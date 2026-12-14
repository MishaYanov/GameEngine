//! Native source consent, review, and single-transaction publication.

use super::*;
use runtime::assets::project_assets::{
	MAX_STATIC_GLB_PACK_FILES, StaticGlbPackPreset, StaticGlbPackRow, review_static_glb_pack,
};

// A pack shares the bounded file importer. Only one pack decoder or publisher
// may retain multiple source payloads at a time.
static PACK_WORK: Mutex<()> = Mutex::new(());

#[derive(Serialize)]
pub struct StaticGlbPackReviewDto {
	review_id: Option<String>,
	files: Vec<StaticGlbPackRow>,
}

#[derive(Serialize)]
pub struct StaticGlbPackImportDto {
	operation_id: String,
	assets: Vec<ModelAssetDto>,
	snapshot: EditorSnapshotDto,
}

#[tauri::command]
pub async fn editor_choose_external_glb_pack(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	expected_generation: u64,
) -> Result<Option<Vec<String>>, String> {
	trusted_window(&window)?;
	let shared = Arc::clone(&state.editor);
	tauri::async_runtime::spawn_blocking(move || {
		{
			let slot = shared.lock().map_err(|_| "Editor state lock failed")?;
			let w = slot
				.as_ref()
				.ok_or("Open a project before choosing an asset pack")?;
			check_asset_generation(w, expected_generation)?;
		}
		let Some(files) = window
			.dialog()
			.file()
			.set_parent(&window)
			.set_title("Choose static GLB pack files")
			.add_filter("Binary glTF", &["glb"])
			.blocking_pick_files()
		else {
			return Ok(None);
		};
		if !(1..=MAX_STATIC_GLB_PACK_FILES).contains(&files.len()) {
			return Err(format!(
				"Choose 1–{MAX_STATIC_GLB_PACK_FILES} static GLB files"
			));
		}
		let mut sources = Vec::with_capacity(files.len());
		let mut display = Vec::with_capacity(files.len());
		for file in files {
			let selected = file.into_path().map_err(|error| error.to_string())?;
			let metadata = fs::symlink_metadata(&selected).map_err(|error| error.to_string())?;
			if !metadata.is_file() || metadata.file_type().is_symlink() {
				return Err("Choose regular files for the GLB pack".into());
			}
			#[cfg(windows)]
			{
				use std::os::windows::fs::MetadataExt;
				if metadata.file_attributes() & 0x0400 != 0 {
					return Err("Choose regular files for the GLB pack".into());
				}
			}
			let path = selected.canonicalize().map_err(|error| error.to_string())?;
			display.push(
				path.to_str()
					.ok_or("Choose GLB files with Unicode paths")?
					.to_owned(),
			);
			sources.push(path);
		}
		trusted_window(&window)?;
		let mut slot = shared.lock().map_err(|_| "Editor state lock failed")?;
		let w = slot
			.as_mut()
			.ok_or("Open a project before choosing an asset pack")?;
		check_asset_generation(w, expected_generation)?;
		w.asset_sources.select_glb_pack(sources);
		Ok(Some(display))
	})
	.await
	.map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn editor_review_external_glb_pack(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	expected_generation: u64,
	expected_revision: u64,
	preset: StaticGlbPackPreset,
) -> Result<StaticGlbPackReviewDto, String> {
	trusted_window(&window)?;
	let admission = Admission::acquire()?;
	let shared = Arc::clone(&state.editor);
	tauri::async_runtime::spawn_blocking(move || {
		let _admission = admission;
		let _pack = PACK_WORK
			.try_lock()
			.map_err(|_| "Another GLB pack operation is active")?;
		let (root, id, sources) = {
			let mut slot = shared.lock().map_err(|_| "Editor state lock failed")?;
			let w = checked_pack_workspace(&mut slot, expected_generation, expected_revision)?;
			let (id, sources) = w.asset_sources.begin_glb_review()?;
			(w.asset_root.clone(), id, sources)
		};
		let review = review_static_glb_pack(&root, &sources, &preset)?;
		trusted_window(&window)?;
		let mut slot = shared.lock().map_err(|_| "Editor state lock failed")?;
		let w = checked_pack_workspace(&mut slot, expected_generation, expected_revision)?;
		let review_id = w
			.asset_sources
			.finish_glb_review(id, expected_revision, review.plan)?;
		Ok(StaticGlbPackReviewDto {
			review_id,
			files: review.files,
		})
	})
	.await
	.map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn editor_import_external_glb_pack(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	expected_generation: u64,
	expected_revision: u64,
	review_id: String,
) -> Result<StaticGlbPackImportDto, String> {
	trusted_window(&window)?;
	let id = AssetId::new(review_id)?;
	let admission = Admission::acquire()?;
	let shared = Arc::clone(&state.editor);
	let viewport = Arc::clone(&state.viewport);
	tauri::async_runtime::spawn_blocking(move || {
		let _admission = admission;
		let _pack = PACK_WORK
			.try_lock()
			.map_err(|_| "Another GLB pack operation is active")?;
		let plan = {
			let mut slot = shared.lock().map_err(|_| "Editor state lock failed")?;
			let w = checked_pack_workspace(&mut slot, expected_generation, expected_revision)?;
			w.asset_sources.take_glb_review(&id, expected_revision)?
		};
		let prepared = plan.prepare()?;
		trusted_window(&window)?;
		let result = {
			let mut slot = shared.lock().map_err(|_| "Editor state lock failed")?;
			let w = checked_pack_workspace(&mut slot, expected_generation, expected_revision)?;
			for asset in prepared.entries() {
				w.validate_asset_destination(&asset.path)?;
			}
			w.backend.snapshot().map_err(|error| error.to_string())?;
			// These are exclusively new assets. There are no active render
			// cache entries to replace, so publish once and invalidate once.
			let assets = prepared.publish()?;
			StaticGlbPackImportDto {
				operation_id: id.as_str().into(),
				assets: assets.iter().map(ModelAssetDto::from_asset).collect(),
				snapshot: w.asset_published()?,
			}
		};
		if let Ok(view) = viewport.lock() {
			view.invalidate();
		}
		Ok(result)
	})
	.await
	.map_err(|error| error.to_string())?
}

pub(super) fn checked_pack_workspace(
	slot: &mut Option<EditorWorkspace>,
	generation: u64,
	revision: u64,
) -> Result<&mut EditorWorkspace, String> {
	let w = slot
		.as_mut()
		.ok_or("Open a project before importing an asset pack")?;
	check_asset_generation(w, generation)?;
	w.check_revision(revision)?;
	w.backend
		.validate_asset_invalidation()
		.map_err(|error| error.to_string())?;
	Ok(w)
}
