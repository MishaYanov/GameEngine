use super::*;
use crate::{
	animation_preview::timeline::{ClipDraftDto, ClipDraftOperation},
	editor::prefab_sources::PropDraftEdit,
	project_location::ProjectLocation,
};
use bridge::editor::{EditorCommandDto, EditorCommandRequest};
use runtime::animation::TimelineEdit;

#[test]
fn project_template_wire_names_are_explicit_and_default_to_blank() {
	assert!(matches!(ProjectTemplate::default(), ProjectTemplate::Blank));
	assert!(matches!(
		serde_json::from_str::<ProjectTemplate>(r#""blank""#).unwrap(),
		ProjectTemplate::Blank
	));
	assert!(matches!(
		serde_json::from_str::<ProjectTemplate>(r#""cinder_oath""#).unwrap(),
		ProjectTemplate::CinderOath
	));
	assert!(serde_json::from_str::<ProjectTemplate>(r#""other""#).is_err());
	for starter in [r#""gameplay_blank""#, r#""gameplay_counter""#] {
		serde_json::from_str::<ProjectTemplate>(starter).unwrap();
		serde_json::from_str::<crate::editor::gameplay_starter::Starter>(starter).unwrap();
	}
	assert!(serde_json::from_str::<crate::editor::gameplay_starter::Starter>(r#""blank""#).is_err());
}

fn open_workspace_for_exit() -> EditorWorkspace {
	let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
		.join("../../headless/tests/fixtures/authoring-controller/project.json");
	let location = ProjectLocation::from_manifest(&manifest).unwrap();
	EditorWorkspace::open_project_with_notifier(location, || {}).unwrap()
}

fn open_timeline() -> (EditorWorkspace, ClipDraftDto) {
	let mut workspace = open_workspace_for_exit();
	let asset = workspace.authored_clip_assets().unwrap().remove(0);
	let timeline = workspace
		.open_clip_timeline_draft(&asset.asset_id, workspace.backend.session().revision())
		.unwrap();
	(workspace, timeline)
}

fn add_marker(workspace: &mut EditorWorkspace, timeline: &ClipDraftDto, at: u32) -> ClipDraftDto {
	workspace
		.edit_clip_timeline_draft(
			&timeline.draft_id,
			timeline.draft_revision,
			ClipDraftOperation::Edit {
				edit: TimelineEdit::AddMarker {
					at,
					label: "Impact".into(),
				},
			},
		)
		.unwrap()
}

#[test]
fn exit_review_protects_unsaved_timeline_changes_on_a_clean_scene() {
	let (mut workspace, timeline) = open_timeline();
	let revision = Some(workspace.backend.session().revision());
	assert_eq!(
		ExitReview::capture(Some(&workspace), revision)
			.unwrap()
			.unsaved_changes,
		None
	);

	let dirty = add_marker(&mut workspace, &timeline, 100);
	assert!(dirty.dirty);
	assert!(!workspace.backend.session().is_dirty());
	assert!(ExitReview::capture(Some(&workspace), revision)
		.unwrap()
		.unsaved_changes
		.unwrap()
		.contains("Animation Clip Timeline"));

	workspace
		.close_clip_timeline_draft(&timeline.draft_id, true)
		.unwrap();
	assert_eq!(
		ExitReview::capture(Some(&workspace), revision)
			.unwrap()
			.unsaved_changes,
		None
	);
}

#[test]
fn exit_review_refuses_new_edits_in_an_already_dirty_timeline() {
	let (mut workspace, timeline) = open_timeline();
	let revision = Some(workspace.backend.session().revision());
	let dirty = add_marker(&mut workspace, &timeline, 100);
	let review = ExitReview::capture(Some(&workspace), revision).unwrap();
	review.verify(Some(&workspace)).unwrap();

	let changed = add_marker(&mut workspace, &dirty, 200);
	assert!(changed.dirty);
	assert_eq!(Some(workspace.backend.session().revision()), revision);
	assert_eq!(
		ExitReview::capture(Some(&workspace), revision)
			.unwrap()
			.unsaved_changes,
		review.unsaved_changes
	);
	assert!(review.verify(Some(&workspace)).is_err());

	workspace
		.edit_clip_timeline_draft(
			&changed.draft_id,
			changed.draft_revision,
			ClipDraftOperation::Undo,
		)
		.unwrap();
	assert!(review.verify(Some(&workspace)).is_err());
}

#[test]
fn exit_review_refuses_replacement_and_scene_edits_after_review() {
	let mut workspace = open_workspace_for_exit();
	let revision = workspace.backend.session().revision();
	let review = ExitReview::capture(Some(&workspace), Some(revision)).unwrap();
	let replacement = open_workspace_for_exit();
	assert_eq!(replacement.backend.session().revision(), revision);
	assert!(review.verify(Some(&replacement)).is_err());

	workspace
		.execute(EditorCommandRequest {
			expected_revision: revision,
			command: EditorCommandDto::Rename {
				key: "yard-player".into(),
				name: "Reviewed player".into(),
			},
		})
		.unwrap();
	assert!(review.verify(Some(&workspace)).is_err());
}

#[test]
fn accepted_exit_rejects_a_late_project_open_even_from_the_welcome_screen() {
	let exit = EditorExitState::default();
	let review = ExitReview::capture(None, None).unwrap();
	let mut changed = Some(open_workspace_for_exit());
	assert!(review.retire(&mut changed, &exit).is_err());
	assert!(changed.is_some());
	assert!(exit.ensure_project_can_open().is_ok());

	let mut current = None;
	assert!(review.retire(&mut current, &exit).unwrap().is_none());
	assert!(exit.ensure_project_can_open().is_err());
}

#[test]
fn exit_review_covers_prop_source_changes_and_rejects_new_edits_at_the_same_scene_revision() {
	let (mut workspace, timeline) = open_timeline();
	let revision = workspace.backend.session().revision();
	let prop = workspace
		.open_prefab_source("prefabs/training-blade.prefab.json", revision)
		.unwrap();
	let mut prefab = prop.prefab;
	prefab["entities"][0]["name"] = "Edited blade".into();
	let dirty = workspace
		.edit_prop_draft(
			&prop.draft_id,
			prop.draft_revision,
			PropDraftEdit::Apply { prefab },
		)
		.unwrap();
	let review = ExitReview::capture(Some(&workspace), Some(revision)).unwrap();
	assert_eq!(review.unsaved_changes, Some("Prop source changes"));
	review.verify(Some(&workspace)).unwrap();

	let mut prefab = dirty.prefab;
	prefab["entities"][0]["name"] = "Revised blade".into();
	workspace
		.edit_prop_draft(
			&dirty.draft_id,
			dirty.draft_revision,
			PropDraftEdit::Apply { prefab },
		)
		.unwrap();
	assert_eq!(workspace.backend.session().revision(), revision);
	assert_eq!(
		ExitReview::capture(Some(&workspace), Some(revision))
			.unwrap()
			.unsaved_changes,
		review.unsaved_changes
	);
	assert!(review.verify(Some(&workspace)).is_err());

	add_marker(&mut workspace, &timeline, 100);
	workspace
		.execute(EditorCommandRequest {
			expected_revision: revision,
			command: EditorCommandDto::Rename {
				key: "yard-player".into(),
				name: "Reviewed player".into(),
			},
		})
		.unwrap();
	let revision = workspace.backend.session().revision();
	assert_eq!(
		ExitReview::capture(Some(&workspace), Some(revision))
			.unwrap()
			.unsaved_changes,
		Some("scene, project, Animation Clip Timeline, and Prop source changes"),
	);
}

#[test]
fn exit_review_gate_rejects_a_second_request_until_the_first_finishes() {
	let gate = Mutex::new(());
	let first = exit_review_permit(&gate).unwrap().unwrap();
	assert!(exit_review_permit(&gate).unwrap().is_none());
	drop(first);
	assert!(exit_review_permit(&gate).unwrap().is_some());
}

#[test]
fn window_close_reviews_current_revision_and_file_exit_checks_the_caller_revision() {
	let (workspace, _) = open_timeline();
	let current = workspace.backend.session().revision();
	let close = ExitRequest::WindowClose;
	let stale_file_menu = ExitRequest::FileMenu {
		expected_revision: Some(current + 1),
	};

	assert_eq!(close.reviewed_revision(None), None);
	assert_eq!(close.reviewed_revision(Some(&workspace)), Some(current));
	assert_eq!(
		ExitReview::capture(Some(&workspace), close.reviewed_revision(Some(&workspace)))
			.unwrap()
			.unsaved_changes,
		None
	);
	assert!(ExitReview::capture(
		Some(&workspace),
		stale_file_menu.reviewed_revision(Some(&workspace))
	)
	.is_err());
}

#[test]
fn close_review_owner_is_bounded_and_late_cleanup_keeps_the_replacement() {
	let exit = EditorExitState::default();
	assert!(exit.set_window_close_owner(String::new(), true).is_err());
	assert!(exit.set_window_close_owner("a".repeat(65), true).is_err());
	assert!(exit
		.set_window_close_owner("bad/owner".into(), true)
		.is_err());
	exit.set_window_close_owner("older".into(), true).unwrap();
	exit.set_window_close_owner("newer".into(), true).unwrap();
	exit.set_window_close_owner("older".into(), false).unwrap();
	assert_eq!(exit.window_close_review().unwrap().owner(), Some("newer"));
	exit.set_window_close_owner("newer".into(), false).unwrap();
	assert!(exit.window_close_review().unwrap().owner().is_none());
	exit.commit();
	assert!(exit
		.set_window_close_owner("after-exit".into(), true)
		.is_err());
}

#[test]
fn a_listener_claims_an_unfinished_native_window_close_but_not_the_reviewed_file_exit() {
	let exit = EditorExitState::default();
	let close = ExitRequest::WindowClose;
	assert!(hold_unclaimed_window_close(&exit, &close)
		.unwrap()
		.is_some());
	exit.set_window_close_owner("editor".into(), true).unwrap();
	assert!(hold_unclaimed_window_close(&exit, &close).is_err());
	let reviewed = ExitRequest::FileMenu {
		expected_revision: None,
	};
	assert!(hold_unclaimed_window_close(&exit, &reviewed)
		.unwrap()
		.is_none());
}

#[test]
fn full_page_load_invalidates_stale_owner_without_waiting_for_the_previous_review_lock() {
	let exit = EditorExitState::default();
	exit.set_window_close_owner("old-page".into(), true)
		.unwrap();
	let previous_review = exit.window_close_review().unwrap();
	assert_eq!(previous_review.owner(), Some("old-page"));
	// The UI callback must run even while a worker holds the review lock.
	let (finished, did_finish) = std::sync::mpsc::channel();
	std::thread::scope(|scope| {
		scope.spawn(|| {
			exit.reset_window_close_page();
			finished.send(()).unwrap();
		});
		let completed = did_finish.recv_timeout(std::time::Duration::from_secs(2));
		drop(previous_review);
		assert!(completed.is_ok());
	});
	assert!(
		hold_unclaimed_window_close(&exit, &ExitRequest::WindowClose)
			.unwrap()
			.is_some()
	);
	assert!(exit.window_close_review().unwrap().owner().is_none());

	exit.set_window_close_owner("new-page".into(), true)
		.unwrap();
	exit.set_window_close_owner("old-page".into(), false)
		.unwrap();
	assert_eq!(
		exit.window_close_review().unwrap().owner(),
		Some("new-page")
	);
}

#[test]
fn a_missing_listener_on_the_editor_route_does_not_use_native_only_fallback() {
	for path in [
		"/editor",
		"/editor/",
		"/editor;mode=preview",
		"/editor/project",
	] {
		assert!(is_editor_route(path), "{path}");
	}
	for path in ["/", "/setup", "/index.html", "/editor-preview"] {
		assert!(!is_editor_route(path), "{path}");
	}
}

#[test]
fn invalid_project_request_returns_an_error_without_building() {
	let result = compiler::create_blank_project("../escape", "relative");
	assert!(matches!(result, Err(message) if message.contains("project name")));
}

#[test]
fn authoring_project_json_matches_the_frontend_contract() {
	let result = ProjectResult {
		path: "D:/Projects/Demo".into(),
		manifest_path: "D:/Projects/Demo/project.json".into(),
	};
	assert_eq!(
		serde_json::to_value(result).unwrap(),
		serde_json::json!({
			"path": "D:/Projects/Demo", "manifestPath": "D:/Projects/Demo/project.json"
		})
	);
}
