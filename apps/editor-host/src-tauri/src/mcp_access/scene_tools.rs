//! Bounded scene metadata and object discovery for the external Editor MCP.

use std::path::Path;

use authoring_agent::{SearchArgs, ToolError, ToolScope};
use runtime::{scene_catalog::SceneId, scene_data::EntityData, SceneData};
use serde_json::{json, Value};

use crate::editor::EditorWorkspace;

pub(super) fn list_scenes(
	workspace: &EditorWorkspace,
	scope: &ToolScope,
) -> Result<Value, ToolError> {
	let session = workspace.backend.session();
	let project = session.project();
	let mut scenes: Vec<_> = project.scenes.iter().collect();
	scenes.sort_unstable_by(|a, b| a.id().as_str().cmp(b.id().as_str()));
	let scenes: Vec<_> = scenes
		.into_iter()
		.map(|scene| {
			let name = Path::new(scene.asset_path())
				.file_stem()
				.and_then(|name| name.to_str())
				.unwrap_or_else(|| scene.id().as_str());
			json!({"id": scene.id(), "name": name})
		})
		.collect();
	Ok(json!({
		"workspace_generation": scope.workspace_generation(),
		"revision": scope.revision(),
		"active_scene": session.active_scene_id(),
		"startup_scene": project.startup_scene_id,
		"scenes": scenes,
	}))
}

pub(super) fn find_scene_objects(
	document: &SceneData,
	scene: &SceneId,
	scope: &ToolScope,
	args: &SearchArgs,
) -> Result<Value, ToolError> {
	let limit = args.limit();
	let matches = matching_objects(
		&document.entities,
		&args.query().trim().to_lowercase(),
		limit + 1,
	);
	let truncated = matches.len() > limit;
	let objects: Vec<_> = matches
		.into_iter()
		.take(limit)
		.map(|entity| json!({"key": entity.key, "name": entity.name, "parent": entity.parent}))
		.collect();
	Ok(json!({
		"workspace_generation": scope.workspace_generation(),
		"revision": scope.revision(),
		"scene": scene,
		"objects": objects,
		"truncated": truncated,
	}))
}

fn matching_objects<'a>(
	entities: &'a [EntityData],
	query: &str,
	cap: usize,
) -> Vec<&'a EntityData> {
	let mut ranked = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
	for entity in entities {
		let key = entity.key.as_str().to_lowercase();
		let name = entity.name.to_lowercase();
		let rank = if key == query {
			0
		} else if name == query {
			1
		} else if name.starts_with(query) || key.starts_with(query) {
			2
		} else if name.contains(query) || key.contains(query) {
			3
		} else {
			continue;
		};
		if ranked[rank].len() < cap {
			ranked[rank].push(entity);
		}
	}
	ranked.into_iter().flatten().take(cap).collect()
}
