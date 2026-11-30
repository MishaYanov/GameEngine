use super::*;
use crate::editor::project_object_index::ProjectObjectSearchResult;

#[tauri::command]
pub async fn editor_search_project_objects(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	query: String,
	expected_generation: u64,
) -> Result<ProjectObjectSearchResult, String> {
	trusted_window(&window)?;
	let shared = Arc::clone(&state.editor);
	tauri::async_runtime::spawn_blocking(move || {
		let search = {
			let guard = shared.lock().map_err(|_| "Editor state lock failed")?;
			let workspace = guard
				.as_ref()
				.filter(|w| w.generation == expected_generation)
				.ok_or("The project changed before starting object search")?;
			workspace.capture_project_object_search()?
		};
		let found = search.run(&query)?;
		let guard = shared.lock().map_err(|_| "Editor state lock failed")?;
		let workspace = guard
			.as_ref()
			.filter(|w| w.generation == expected_generation)
			.ok_or("The project changed while searching objects")?;
		if workspace.backend.session().revision() != found.revision {
			return Err("The project changed while searching objects. Search again.".into());
		}
		Ok(found)
	})
		.await
		.map_err(|error| format!("Project object search worker failed: {error}"))?
}
