use super::*;
use crate::editor::game_builder::{store, string, BuilderRequest};
use serde_json::{json, Value};
use std::io::Read;
use tauri_plugin_dialog::DialogExt;

#[tauri::command]
pub async fn editor_game_builder(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: BuilderRequest,
) -> Result<Value, String> {
	trusted_window(&window)?;
	if matches!(
		request.action.as_str(),
		"project_plan" | "run_checks" | "poll_checks" | "cancel_checks"
	) {
		return workspace(state, false, None, move |active| {
			active.plan_action(request)
		})
		.await;
	}
	let (suffix, label, basename, limit) = match request.action.as_str() {
		"import_blueprint" | "export_blueprint" => (
			".gameblueprint.json",
			"Game blueprint",
			"setup",
			store::BLUEPRINT_LIMIT,
		),
		"import_world" | "export_world" => (
			".worldblueprint.json",
			"World blueprint",
			"world",
			store::BLUEPRINT_LIMIT,
		),
		"import_markdown" | "export_markdown" => {
			(".md", "Markdown", "design", store::MARKDOWN_LIMIT)
		}
		_ => {
			return workspace(
				state,
				request.action == "apply",
				Some("game_builder"),
				move |active| active.game_builder(request),
			)
			.await;
		}
	};
	let saving = request.action.starts_with("export_");
	let generation = request.expected_generation;
	let revision = request.expected_revision;
	workspace(state.clone(), false, None, move |active| {
		active.check_builder(generation, revision)
	})
	.await?;
	let dialog_window = window.clone();
	let name = request.data["name"]
		.as_str()
		.filter(|s| store::valid_id(s))
		.unwrap_or(basename)
		.to_owned();
	let extension = suffix.rsplit('.').next().unwrap_or("json");
	// The trusted native file dialog supplies the only external path. Never accept paths from recipes.
	let selected = tauri::async_runtime::spawn_blocking(move || {
		let dialog = dialog_window
			.dialog()
			.file()
			.set_parent(&dialog_window)
			.add_filter(label, &[extension]);
		if saving {
			dialog
				.set_file_name(format!("{name}{suffix}"))
				.blocking_save_file()
		} else {
			dialog.blocking_pick_file()
		}
	})
	.await
	.map_err(|e| e.to_string())?;
	let Some(file) = selected else {
		return Ok(if saving { json!(false) } else { Value::Null });
	};
	let path = file.into_path().map_err(|e| e.to_string())?;
	let filename = path
		.file_name()
		.and_then(|n| n.to_str())
		.unwrap_or("")
		.to_ascii_lowercase();
	if !filename.ends_with(suffix) {
		return Err(format!("Choose a {suffix} file"));
	}
	trusted_window(&window)?;
	workspace(state, false, Some("builder_transfer"), move |active| {
		active.check_builder(generation, revision)?;
		if saving {
			let text = match request.action.as_str() {
				"export_world" => active.world_blueprint_export(
					string(&request.data, "id")?,
					string(&request.data, "expected_hash")?,
				)?,
				"export_markdown" => string(&request.data, "text")?.to_owned(),
				_ => active.blueprint_export(string(&request.data, "id")?)?,
			};
			if text.len() as u64 > limit {
				return Err("The export exceeds its size limit.".into());
			}
			store::write_new(&path, &text)?;
			Ok(json!(true))
		} else {
			let meta = std::fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
			if !meta.is_file() || meta.len() > limit {
				return Err("Choose a regular file within the import size limit.".into());
			}
			let mut text = String::new();
			std::fs::File::open(path)
				.map_err(|e| e.to_string())?
				.take(limit + 1)
				.read_to_string(&mut text)
				.map_err(|e| e.to_string())?;
			if text.len() as u64 > limit {
				return Err("The import exceeds its size limit.".into());
			}
			let text = text.trim_start_matches('\u{feff}');
			match request.action.as_str() {
				"import_world" => active.import_world_blueprint(text),
				"import_markdown" => Ok(json!(text)),
				_ => active.parse_blueprint("", text),
			}
		}
	})
	.await
}
