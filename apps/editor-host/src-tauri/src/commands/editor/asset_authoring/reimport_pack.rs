//! Reviewed batch execution through the ordinary per-asset publication path.

use super::{static_glb_pack::checked_pack_workspace, *};
use crate::editor::asset_sources::ReviewedGlbReimport;
use std::collections::HashSet;

static REIMPORT_REVIEW: Mutex<()> = Mutex::new(());

#[derive(Serialize)]
pub struct ReimportPackReviewDto {
	review_id: Option<String>,
	files: Vec<ReimportReviewRow>,
}

#[derive(Serialize)]
struct ReimportReviewRow {
	source_name: String,
	destination_path: Option<String>,
	error: Option<String>,
}

#[derive(Serialize)]
pub struct ReimportPackResultDto {
	results: Vec<ReimportResultRow>,
	retry_id: Option<String>,
	snapshot: EditorSnapshotDto,
}

#[derive(Serialize)]
struct ReimportResultRow {
	asset_id: AssetId,
	path: String,
	status: &'static str,
	error: Option<String>,
}

#[tauri::command]
pub async fn editor_review_glb_reimports(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	expected_generation: u64,
	expected_revision: u64,
	retry_id: Option<String>,
) -> Result<ReimportPackReviewDto, String> {
	trusted_window(&window)?;
	let retry_id = retry_id.map(AssetId::new).transpose()?;
	let admission = Admission::acquire()?;
	let shared = Arc::clone(&state.editor);
	tauri::async_runtime::spawn_blocking(move || {
		let _admission = admission;
		let _review = REIMPORT_REVIEW.try_lock().map_err(|_| "Another reimport review is active")?;
		let (root, review_id, assignments) = {
			let mut slot = shared.lock().map_err(|_| "Editor state lock failed")?;
			let w = checked_pack_workspace(&mut slot, expected_generation, expected_revision)?;
			let (id, sources) = w.asset_sources.begin_glb_reimport_review(retry_id.as_ref())?;
			let catalog = project_assets::load_catalog(&w.asset_root)?;
			let mut targets = HashSet::new();
			let assignments: Vec<_> = sources.into_iter().map(|selected| {
				let source = selected.path;
				let mut models = catalog.assets.iter()
					.filter(|asset| project_assets::is_recorded_glb_source(asset, &source));
				let target = (|| {
					let model = models.next().ok_or("No imported GLB has this recorded source")?;
					if models.next().is_some() {
						return Err("Several assets use this source. Reimport them individually.".into());
					}
					if selected.asset_id.as_ref().is_some_and(|id| id != &model.id) {
						return Err("This source is now assigned to a different asset. Choose the remaining files again.".into());
					}
					if !targets.insert(model.id.clone()) {
						return Err("The same asset was selected more than once".into());
					}
					let used = w.used_model_references(&model.id)?;
					Ok::<_, String>((model.clone(), used))
				})();
				(source, target)
			}).collect();
			(w.asset_root.clone(), id, assignments)
		};
		let mut approved = Vec::with_capacity(assignments.len());
		let mut files = Vec::with_capacity(assignments.len());
		for (source, assignment) in assignments {
			let mut row = ReimportReviewRow {
				source_name: source.file_name().unwrap_or_default().to_string_lossy().into_owned(),
				destination_path: None,
				error: None,
			};
			let result = (|| {
				let (model, used) = assignment?;
				row.destination_path = Some(model.path.clone());
				let prepared = project_assets::prepare_reimport_with_references(
					&root,
					&model.id,
					Some(&source),
					&model.fingerprint,
					&used.legacy,
					&used.stable,
				)?;
				used.validate_pbr_replacement(&root, &prepared)?;
				Ok::<_, String>(ReviewedGlbReimport {
					asset_id: model.id,
					source,
					asset_fingerprint: model.fingerprint,
					source_fingerprint: prepared.asset().fingerprint.clone(),
					destination: model.path,
				})
			})();
			match result {
				Ok(item) => approved.push(item),
				Err(error) => row.error = Some(error),
			}
			files.push(row);
		}
		if approved.len() != files.len() {
			approved.clear();
		}
		trusted_window(&window)?;
		let mut slot = shared.lock().map_err(|_| "Editor state lock failed")?;
		let w = checked_pack_workspace(&mut slot, expected_generation, expected_revision)?;
		let review_id = w.asset_sources.finish_reimport_review(review_id, expected_revision, approved)?;
		Ok(ReimportPackReviewDto { review_id, files })
	})
	.await
	.map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn editor_apply_glb_reimports(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	expected_generation: u64,
	expected_revision: u64,
	review_id: String,
) -> Result<ReimportPackResultDto, String> {
	trusted_window(&window)?;
	let id = AssetId::new(review_id)?;
	let (mut snapshot, items) = {
		let mut slot = state.editor.lock().map_err(|_| "Editor state lock failed")?;
		let w = checked_pack_workspace(&mut slot, expected_generation, expected_revision)?;
		let snapshot = w.backend.snapshot().map_err(|error| error.to_string())?;
		let items = w.asset_sources.take_reimport_review(&id, expected_revision)?;
		(snapshot, items)
	};
	let mut results = Vec::with_capacity(items.len());
	let mut unfinished = Vec::new();
	for item in items {
		let (status, error) = if unfinished.is_empty() {
			let result = operate(
				window.clone(),
				state.clone(),
				snapshot.revision,
				expected_generation,
				Change::Reimport {
					id: item.asset_id.clone(),
					source: item.source.clone(),
					fingerprint: item.asset_fingerprint,
					reviewed_source: Some(ReviewedGlbTarget {
						review_id: id.clone(),
						fingerprint: item.source_fingerprint,
						destination: item.destination.clone(),
					}),
				},
			).await;
			match result {
				Ok(result) => {
					snapshot = result.snapshot;
					("reimported", None)
				}
				Err(error) => ("failed", Some(error)),
			}
		} else {
			("skipped", None)
		};
		if status != "reimported" {
			unfinished.push((item.source, item.asset_id.clone()));
		}
		results.push(ReimportResultRow { asset_id: item.asset_id, path: item.destination, status, error });
	}
	let mut slot = state.editor.lock().map_err(|_| "Editor state lock failed")?;
	let workspace = slot.as_mut().ok_or("Open a project before importing an asset pack")?;
	check_asset_generation(workspace, expected_generation)?;
	let retry_id = workspace.asset_sources.finish_glb_reimport(&id, unfinished);
	// A concurrent authoring edit can stop a batch. Keep the per-file result and return the latest same-project state.
	let snapshot = workspace.backend.snapshot().unwrap_or(snapshot);
	Ok(ReimportPackResultDto { results, retry_id, snapshot })
}
