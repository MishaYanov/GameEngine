//! The trusted native window owns consent and revocation for the external MCP connection.

use super::*;
use crate::{
	mcp_access::{Connection, ReadResources},
	release_resources::AgentResources,
};
use authoring_agent::knowledge::EngineHelp;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

#[tauri::command]
pub async fn editor_mcp_grant(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	workspace_generation: u64,
) -> Result<Option<Connection>, String> {
	trusted_window(&window)?;
	let page = state.mcp_access.page()?;
	let access = Arc::clone(&state.mcp_access);
	let shared = Arc::clone(&state.editor);
	let exit = Arc::clone(&state.exit);
	tauri::async_runtime::spawn_blocking(move || {
		{
			let slot = shared.lock().map_err(|_| "The workspace is unavailable")?;
			if !slot.as_ref().is_some_and(|workspace| workspace.generation == workspace_generation) {
				return Err("The project changed. Request access again.".into());
			}
		}
		let accepted = window.dialog()
			.message("A local MCP client with the token can inspect the scene, selected layout, assets, Game Builder settings and blueprints, and search Editor help and documents you explicitly share. If proposal submission is enabled in Game Builder, it can also send changes for your review. Only you can apply them. Access expires in 10 minutes or when you revoke it or change projects.")
			.title("Allow external Agent access?")
			.parent(&window)
			.buttons(MessageDialogButtons::OkCancelCustom("Allow read access".into(), "Cancel".into()))
			.blocking_show();
		if !accepted {
			return Ok(None);
		}
		trusted_window(&window)?;
		let resources = AgentResources::for_window(&window).ok().map_or_else(ReadResources::default, |resources| ReadResources {
			help: EngineHelp::open(&resources.root.join("engine-help")).ok().filter(|help| !help.is_empty()),
			worker_path: Some(resources.executable.to_string_lossy().into_owned()),
		});
		let slot = shared.lock().map_err(|_| "The workspace is unavailable")?;
		let workspace = slot.as_ref().filter(|workspace| workspace.generation == workspace_generation)
			.ok_or("The project changed. Request access again.")?;
		access.issue(page, workspace, Arc::clone(&shared), exit, resources).map(Some)
	})
	.await
	.map_err(|_| "The external Agent access request stopped".to_owned())?
}

#[tauri::command]
pub fn editor_mcp_revoke(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	workspace_generation: u64,
	token: String,
) -> Result<bool, String> {
	trusted_window(&window)?;
	Ok(state.mcp_access.revoke(workspace_generation, &token))
}
