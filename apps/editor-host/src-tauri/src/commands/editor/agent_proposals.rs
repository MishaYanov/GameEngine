//! Trusted IPC for preparing, reviewing, and adopting a scene-local Agent edit.

use super::{trusted_window, workspace};
use crate::{
	editor::agent_proposals::{
		AgentPlayObservation, AgentProposalApproval, AgentProposalPreview, AgentProposalReceipt,
		AgentProposalRequest, AgentTargetQuery, AgentTargets,
	},
	state::EditorState,
};
use tauri::{Emitter, State, WebviewWindow};

#[tauri::command]
pub async fn editor_agent_find_targets(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: AgentTargetQuery,
) -> Result<AgentTargets, String> {
	trusted_window(&window)?;
	workspace(state, false, Some("agent_find_targets"), move |active| {
		active.find_agent_targets(request)
	})
	.await
}

#[tauri::command]
pub async fn editor_agent_play_observation(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: AgentTargetQuery,
) -> Result<AgentPlayObservation, String> {
	trusted_window(&window)?;
	workspace(
		state,
		false,
		Some("agent_play_observation"),
		move |active| active.observe_agent_play(request),
	)
	.await
}

#[tauri::command]
pub async fn editor_agent_preview_proposal(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: AgentProposalRequest,
) -> Result<AgentProposalPreview, String> {
	trusted_window(&window)?;
	workspace(
		state,
		false,
		Some("agent_preview_proposal"),
		move |active| active.preview_agent_proposal(request),
	)
	.await
}

#[tauri::command]
pub async fn editor_agent_discard_proposal(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: AgentProposalApproval,
) -> Result<bool, String> {
	trusted_window(&window)?;
	workspace(state, true, Some("agent_discard_proposal"), move |active| {
		active.discard_agent_proposal(request)
	})
	.await
}

#[tauri::command]
pub async fn editor_agent_apply_proposal(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: AgentProposalApproval,
) -> Result<AgentProposalReceipt, String> {
	trusted_window(&window)?;
	let (receipt, cursor) = workspace(state, true, Some("agent_apply_proposal"), move |active| {
		active.approve_agent_proposal(request)
	})
	.await?;
	let _ = window.emit("editor://changes-ready", cursor);
	Ok(receipt)
}
