use super::*;
use crate::editor::biome::{
	BiomeDraftRequest, BiomePreview, BiomeRuleRevision, KeepBiomeRequest, PreviewBiomeRequest,
	PublishBiomeRuleRequest,
};
use runtime::{asset_catalog::AssetId, biome::BiomeRule, scene_catalog::SceneId};

#[tauri::command]
pub async fn editor_publish_biome_rule(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: PublishBiomeRuleRequest,
) -> Result<BiomeRuleRevision, String> {
	trusted_window(&window)?;
	workspace(state, false, Some("publish biome rule"), move |editor| {
		editor.publish_biome_rule(request)
	})
	.await
}

#[tauri::command]
pub async fn editor_load_biome_rule(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	scene_id: SceneId,
	expected_generation: u64,
	expected_revision: u64,
	asset_id: AssetId,
) -> Result<BiomeRule, String> {
	trusted_window(&window)?;
	workspace(state, false, Some("load biome rule"), move |editor| {
		editor.load_biome_rule(&scene_id, expected_generation, expected_revision, &asset_id)
	})
	.await
}

#[tauri::command]
pub async fn editor_preview_biome(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: PreviewBiomeRequest,
) -> Result<BiomePreview, String> {
	trusted_window(&window)?;
	let (id, work) = workspace(
		state.clone(),
		true,
		Some("begin biome preview"),
		move |editor| editor.capture_biome_preview(request),
	)
	.await?;
	let outcome = tauri::async_runtime::spawn_blocking(move || work.prepare())
		.await
		.map_err(|error| format!("Biome worker failed: {error}"))
		.and_then(|result| result);
	workspace(state, true, Some("preview biome"), move |editor| {
		editor.finish_biome_preview(id, outcome)
	})
	.await
}

#[tauri::command]
pub async fn editor_commit_biome(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: BiomeDraftRequest,
) -> Result<EditorSnapshotDto, String> {
	trusted_window(&window)?;
	let (request, work) = workspace(
		state.clone(),
		false,
		Some("check biome preview"),
		move |editor| {
			let work = editor.capture_biome_commit(&request)?;
			Ok((request, work))
		},
	)
	.await?;
	let prepared = tauri::async_runtime::spawn_blocking(move || work.prepare())
		.await
		.map_err(|error| format!("Biome worker failed: {error}"))??;
	workspace(state, true, Some("commit biome"), move |editor| {
		editor.apply_biome_preview(request, prepared)
	})
	.await
}

#[tauri::command]
pub async fn editor_cancel_biome(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: BiomeDraftRequest,
) -> Result<(), String> {
	trusted_window(&window)?;
	workspace(state, true, None, move |editor| {
		editor.cancel_biome_preview(request)
	})
	.await
}

#[tauri::command]
pub async fn editor_keep_biome_foliage(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: KeepBiomeRequest,
) -> Result<EditorSnapshotDto, String> {
	trusted_window(&window)?;
	workspace(state, true, Some("keep manual foliage"), move |editor| {
		editor.keep_biome_as_manual(request)
	})
	.await
}
