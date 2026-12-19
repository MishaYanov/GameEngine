#[cfg(test)]
#[path = "../../../../tests/support/project_fixture.rs"]
mod test_project;

mod agent_session;
mod animation_preview;
mod asset_reimport_gpu;
mod camera_preview;
mod commands;
mod editor;
mod layout_preferences;
mod mcp_access;
mod panel_windows;
mod project_location;
mod release_resources;
mod state;
mod viewport;
mod viewport_interaction;
mod viewport_tools;

use crate::commands::editor::*;
use crate::commands::engine::engine_status;
use crate::commands::preferences::{
	editor_layout_preferences_load, editor_layout_preferences_project_scope,
	editor_layout_preferences_save,
};
use crate::commands::project::{
	choose_project_destination, choose_project_manifest, confirm_project_discard, create_project,
	editor_exit, editor_set_window_close_review,
};
use crate::commands::runtime_inspection::{
	editor_gameplay_inspect, editor_review_play_transforms, editor_runtime_inspect,
};
use state::EditorState;
use tauri::webview::PageLoadEvent;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
	let _logging =
		engine_logger::init_application("editor-host").expect("failed to initialize editor logger");
	engine_logger::info!("Initializing editor host; GPU resources are created on demand");
	engine_logger::component_health("editor-host", "HEALTHY", false, "Client host initialized");

	tauri::Builder::default()
		.plugin(tauri_plugin_dialog::init())
		.manage(EditorState::default())
		.on_page_load(|webview, payload| {
			if webview.label() == "main" && matches!(payload.event(), PageLoadEvent::Started) {
				panel_windows::close_all(webview.app_handle());
				let state = webview.state::<EditorState>();
				state.agent_sessions.invalidate();
				state.mcp_access.invalidate();
				state.exit.reset_window_close_page();
			}
		})
		.setup(|app| {
			let parent = panel_windows::create_main(app)?;
			let viewport = std::sync::Arc::clone(&app.state::<EditorState>().viewport);
			let window = parent.clone();
			parent.on_window_event(move |event| match event {
				tauri::WindowEvent::Destroyed => panel_windows::close_all(window.app_handle()),
				tauri::WindowEvent::CloseRequested { api, .. } => {
					api.prevent_close();
					commands::project::request_window_close(window.clone());
				}
				tauri::WindowEvent::Resized(size) => {
					if let Ok(host) = viewport.lock() {
						host.set_parent_visible(
							size.width > 0
								&& size.height > 0 && !window.is_minimized().unwrap_or(false),
						);
					}
				}
				_ => {}
			});
			Ok(())
		})
		.invoke_handler(panel_windows::main_only(tauri::generate_handler![
			engine_status,
			editor_agent_context,
			editor_agent_find_targets,
			editor_agent_play_observation,
			editor_agent_preview_proposal,
			editor_agent_discard_proposal,
			editor_agent_apply_proposal,
			editor_agent_session_start,
			editor_agent_session_stop,
			editor_mcp_grant,
			editor_mcp_revoke,
			editor_runtime_inspect,
			editor_gameplay_inspect,
			editor_create_gameplay_module,
			editor_review_play_transforms,
			create_project,
			choose_project_destination,
			choose_project_manifest,
			confirm_project_discard,
			editor_exit,
			editor_set_window_close_review,
			editor_layout_preferences_load,
			editor_layout_preferences_save,
			editor_layout_preferences_project_scope,
			editor_capabilities,
			editor_compile_material_graph,
			editor_animation_metadata,
			editor_animation_preview_open,
			editor_animation_workspace_open,
			editor_animation_clips,
			editor_open_authored_clip,
			editor_save_authored_clip,
			editor_authored_clip_preview_open,
			editor_authored_clip_preview_sample,
			editor_authored_clip_preview_close,
			editor_clip_timeline_draft_open,
			editor_clip_timeline_draft_edit,
			editor_clip_timeline_draft_save,
			editor_clip_timeline_draft_close,
			editor_clip_timeline_preview_open,
			editor_clip_timeline_preview_sample,
			editor_animation_preview_sample,
			editor_animation_preview_keys,
			editor_animation_preview_close,
			editor_camera_preview_open,
			editor_camera_preview_sample,
			editor_camera_preview_close,
			editor_prop_preview_open,
			editor_prop_preview_close,
			editor_prop_preview_frame,
			editor_prop_preview_select,
			editor_prop_preview_environment,
			editor_prop_preview_display,
			editor_prop_preview_materials,
			editor_open,
			editor_open_project,
			editor_authoring_scope,
			editor_create_scene,
			editor_register_scene,
			editor_save_scene_as,
			editor_snapshot,
			editor_get_additive_scenes,
			editor_set_additive_scene,
			editor_edit_history,
			editor_memory_bytes,
			editor_orthographic_view,
			editor_check_scenes,
			editor_execute,
			editor_execute_incremental,
			editor_execute_receipt,
			editor_changes,
			editor_save_project,
			editor_save_all,
			editor_save_all_report,
			editor_review_document_recovery,
			editor_apply_document_recovery,
			editor_preview_world_grid,
			editor_bake_terrain_collider,
			editor_bake_mesh_collider,
			editor_navigation_floor_cells,
			editor_create_terrain_tile,
			editor_commit_terrain_stroke,
			editor_preview_watershed,
			editor_commit_watershed,
			editor_cancel_watershed,
			editor_preview_water_surface,
			editor_commit_water_surface,
			editor_cancel_water_preview,
			editor_load_water_recipe,
			editor_publish_biome_rule,
			editor_load_biome_rule,
			editor_preview_biome,
			editor_commit_biome,
			editor_cancel_biome,
			editor_keep_biome_foliage,
			editor_bake_probe_grid,
			editor_cancel_probe_grid,
			editor_preview_environment,
			editor_playtest_arm,
			editor_playtest_status,
			editor_playtest_export,
			editor_playtest_open_replay,
			editor_playtest_compare,
			editor_playtest_cancel,
			editor_create_world_grid,
			editor_search_project_objects,
			editor_preview_foliage,
			editor_apply_foliage,
			editor_list_world_trails,
			editor_preview_world_trail,
			editor_game_builder,
			editor_world_builder,
			editor_apply_world_trail,
			editor_preview_world_clear,
			editor_apply_world_clear,
			editor_world_canopy_status,
			editor_rebuild_world_canopy,
			editor_checkpoint_documents,
			editor_build_project,
			editor_prepare_project_build,
			editor_finish_project_build,
			editor_project_build_status,
			editor_discard_project_build,
			editor_run_build,
			editor_choose_export_file,
			editor_submit_import,
			editor_cancel_import,
			editor_drain_imports,
			editor_save,
			editor_reload,
			editor_assets,
			editor_asset_thumbnail,
			editor_close_detached_panel,
			editor_import_model,
			editor_choose_external_glb,
			editor_choose_external_glb_pack,
			editor_review_external_glb_pack,
			editor_import_external_glb_pack,
			editor_choose_external_wav,
			editor_import_external_wav,
			editor_audio_clip_info,
			editor_choose_external_sky_png,
			editor_import_sky_panorama,
			editor_list_sky_panoramas,
			editor_choose_particle_png,
			editor_import_particle_sprite,
			editor_particle_sprite,
			editor_preview_particles,
			editor_open_rust_script,
			editor_open_rust_script_in_rustrover,
			editor_check_rust_script,
			editor_save_rust_script,
			editor_audio_source_audition,
			editor_audio_source_audition_stop,
			editor_feedback_cues_read,
			editor_feedback_cue_import,
			editor_feedback_cues_apply,
			editor_feedback_cue_preview,
			editor_import_external_glb,
			editor_ensure_primitive,
			editor_reimport_asset,
			editor_review_glb_reimports,
			editor_apply_glb_reimports,
			editor_move_asset,
			editor_list_animators,
			editor_open_animator,
			editor_save_animator,
			editor_validate_animator_actor,
			editor_list_control_graphs,
			editor_open_control_graph,
			editor_save_control_graph,
			editor_probe_controls_graph,
			editor_list_materials,
			editor_load_material,
			editor_preview_material_effect,
			editor_migrate_shader_graph,
			editor_save_material,
			editor_list_ui_documents,
			editor_load_ui_document,
			editor_save_ui_document,
			editor_assign_game_hud,
			editor_preview_ui_document,
			editor_list_input_actions,
			editor_open_input_actions,
			editor_save_input_actions,
			editor_move_input_actions,
			editor_export_prefab,
			editor_instantiate_prefab,
			editor_save_prefab,
			editor_load_prefab,
			editor_prefab_source_open,
			editor_prefab_source_close,
			editor_prefab_source_validate,
			editor_prefab_source_save,
			editor_prop_draft_edit,
			editor_prop_draft_save,
			editor_prop_nested_source,
			editor_prop_draft_add_nested,
			editor_prop_draft_refresh_nested,
			editor_review_linked_prop_overrides,
			editor_update_linked_prop_reviewed,
			editor_apply_linked_prop_override,
			editor_review_linked_prop_recovery,
			editor_recover_linked_prop,
			editor_create_linked_prefab_source,
			editor_create_prefab_variant,
			editor_instantiate_linked_prefab,
			editor_linked_prefab_status,
			editor_update_linked_prefab,
			editor_collisions,
			editor_scan_scene,
			editor_viewport_attach,
			commands::editor::editor_warm_scene,
			commands::editor::editor_set_scene_warming_mode,
			commands::editor::editor_export_warming_report,
			editor_viewport_bounds,
			editor_viewport_detach,
			editor_viewport_status,
			editor_viewport_editor_state,
			editor_viewport_action,
			editor_open_scene_menu,
			editor_play_from_here,
		]))
		.run(tauri::generate_context!())
		.expect("error while running Game Engine editor");
	engine_logger::info!("Editor stopped");
	engine_logger::component_health("editor-host", "STOPPED", false, "Client host stopped");
}
