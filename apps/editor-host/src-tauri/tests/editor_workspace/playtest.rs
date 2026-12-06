use super::*;
use crate::editor::playtest::ReplayFrame;
use runtime::{
	playtest::PlaytestReplay,
	playtest_trace::{PlaytestEnd, PlaytestRecord, PlaytestTrace},
};

#[test]
fn saved_playtest_scope_replays_exact_steps_and_restores_the_edit_scene() {
	let (fixture, project, second) = two_scene_project();
	let mut workspace = fixture.open();
	let generation = workspace.generation;
	let rev = workspace.backend.session().revision();
	let verified = workspace
		.capture_playtest_inputs(generation, rev, None)
		.unwrap()
		.verify()
		.unwrap();
	let identity = verified.identity.clone();
	assert!(workspace
		.capture_playtest_inputs(generation + 1, rev, None)
		.is_err());
	assert!(workspace
		.capture_playtest_inputs(generation, rev + 1, None)
		.is_err());
	workspace
		.arm_verified_playtest(generation, rev, verified)
		.unwrap();
	let asset_path = fixture.0.join("models/triangle.glb");
	let original = fs::read(&asset_path).unwrap();
	fs::write(&asset_path, b"changed after arm").unwrap();
	let error = workspace
		.execute(EditorCommandRequest {
			expected_revision: rev,
			command: Command::StartPlay,
		})
		.unwrap_err();
	assert!(error.contains("no longer valid"), "{error}");
	assert!(!workspace.backend.session().is_playing());
	fs::write(&asset_path, original).unwrap();
	let verified = workspace
		.capture_playtest_inputs(generation, rev, None)
		.unwrap()
		.verify()
		.unwrap();
	workspace
		.arm_verified_playtest(generation, rev, verified)
		.unwrap();
	run(&mut workspace, Command::StartPlay);
	for _ in 0..25 {
		workspace.backend.tick(1.0 / 60.0).unwrap();
	}
	run(&mut workspace, Command::StopPlay);
	let trace = workspace.capture_playtest_export().unwrap();
	assert_eq!(trace.identity, identity);
	let summary = trace.summary().unwrap();
	assert_eq!(summary.elapsed_ticks, 25);
	assert!(std::sync::Arc::ptr_eq(
		&trace,
		&workspace.capture_playtest_export().unwrap()
	));
	workspace.finish_playtest_export(&trace, summary);
	run(
		&mut workspace,
		Command::SwitchScene {
			scene_id: second.clone(),
		},
	);
	let rev = workspace.backend.session().revision();
	let mut altered: PlaytestTrace = (*trace).clone();
	altered.identity.playable_fingerprint.0[0] ^= 1;
	assert!(PlaytestReplay::new(altered, &identity, &project).is_err());
	assert_eq!(workspace.backend.session().active_scene_id(), &second);
	let replay = PlaytestReplay::new((*trace).clone(), &identity, &project).unwrap();
	let checked = workspace
		.capture_playtest_inputs(generation, rev, Some(&identity.entry_scene_id))
		.unwrap()
		.verify()
		.unwrap();
	workspace
		.start_verified_playtest(generation, rev, replay, &checked.source)
		.unwrap();
	assert_ne!(workspace.backend.session().active_scene_id(), &second);
	assert!(workspace
		.execute(EditorCommandRequest {
			expected_revision: workspace.backend.session().revision(),
			command: Command::SetPaused { paused: true },
		})
		.is_err());
	for _ in 0..26 {
		match workspace.advance_replay_frame().unwrap() {
			ReplayFrame::Tick(elapsed) => {
				let outcome = workspace.backend.tick(elapsed);
				assert!(workspace.accept_replay_tick(elapsed, &outcome).unwrap());
			}
			ReplayFrame::Complete => break,
			ReplayFrame::Defer | ReplayFrame::Transition => panic!("Unexpected frame in an idle replay"),
		}
	}
	assert!(!workspace.playtest_replaying());
	assert!(!workspace.backend.session().is_playing());
	assert!(!workspace.backend.session().is_dirty());
	assert_eq!(workspace.backend.session().active_scene_id(), &second);
	let status = serde_json::to_value(workspace.playtest_status()).unwrap();
	assert_eq!(status["result"]["elapsed_ticks"], 25);
	assert!(status.get("error").is_none());

	let rev = workspace.backend.session().revision();
	let replay = PlaytestReplay::new(
		PlaytestTrace {
			schema_version: trace.schema_version,
			identity: trace.identity.clone(),
			end: PlaytestEnd::Complete,
			records: vec![PlaytestRecord::Tick { count: 1 }],
		},
		&identity,
		&project,
	)
	.unwrap();
	workspace
		.start_verified_playtest(generation, rev, replay, &checked.source)
		.unwrap();
	workspace.cancel_playtest().unwrap();
	assert_eq!(workspace.backend.session().active_scene_id(), &second);
	assert!(!workspace.backend.session().is_dirty());
}
