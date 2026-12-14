use super::*;
use crate::editor::particle_preview::ParticlePreviewRequest;

#[tauri::command]
pub async fn editor_preview_particles(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: ParticlePreviewRequest,
) -> Result<(), String> {
	trusted_window(&window)?;
	workspace(state, true, Some("preview particles"), move |editor| {
		editor.edit_particle_preview(request)
	})
	.await
}
