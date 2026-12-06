use super::*;
use engine_core::{
	EngineBuilder, EntityKey, Key, SceneData,
	command::{EditorCommandDto as Command, EditorCommandRequest},
	playtest_trace::{MAX_PLAYTEST_BYTES, PlaytestFingerprint},
	project::{BehaviorSpace, BehaviorSpec, SceneBehavior, SceneRoute},
	scene_catalog::SceneDescriptor,
	scene_data::{
		CURRENT_SCHEMA_VERSION, ColliderData, ColliderInteraction, EntityData, TransformData,
	},
};
use std::{fs, hint::black_box, path::PathBuf, sync::Arc};

struct Fixture {
	project: ProjectData,
	entry: SceneData,
	destination: SceneData,
	identity: PlaytestIdentity,
	next: SceneId,
}

impl Fixture {
	fn new() -> Self {
		let actor = entity("actor", [0.0; 3]).with_collider(Some(ColliderData::Sphere {
			radius: 0.25,
			offset: [0.0; 3],
			interaction: ColliderInteraction::default(),
		}));
		let gate = entity("gate", [0.0; 3]).with_collider(Some(ColliderData::Box {
			half_extents: [0.5; 3],
			offset: [0.0; 3],
			interaction: ColliderInteraction {
				sensor: true,
				..Default::default()
			},
		}));
		let mut entry = scene(vec![actor, gate]);
		entry
			.bindings
			.insert("playtest_checkpoint_gate".into(), key("gate"));
		let destination = scene(vec![
			entity("actor", [1.0, 0.0, 0.0]),
			entity("arrival", [1.0, 0.0, 0.0]),
		]);
		let entry_id = SceneId::new("entry").unwrap();
		let next = SceneId::new("next").unwrap();
		let mut project =
			ProjectData::for_scene_with_id("Route", entry_id.clone(), "scenes/entry.json", &entry)
				.unwrap();
		project
			.scenes
			.insert(SceneDescriptor::new(next.clone(), "scenes/next.json").unwrap())
			.unwrap();
		for scene_id in [&entry_id, &next] {
			project.behaviors.push(SceneBehavior {
				scene_id: scene_id.clone(),
				behavior: BehaviorSpec::ControlledMove {
					entity: key("actor"),
					speed: 4.0,
					space: BehaviorSpace::World,
				},
			});
		}
		project.scene_routes.push(
			serde_json::from_value::<SceneRoute>(serde_json::json!({
				"id": "gate-route", "from": entry_id, "to": next,
				"activate": {"kind": "enter_sensor", "sensor": "gate", "actor": "actor"},
				"arrival": "arrival", "arrival_actor": "actor"
			}))
			.unwrap(),
		);
		let identity = PlaytestIdentity {
			entry_scene_id: entry_id,
			entry_scene_path: "scenes/entry.json".into(),
			playable_fingerprint: PlaytestFingerprint([7; 32]),
			fixed_hz: project.fixed_hz,
		};
		Self {
			project,
			entry,
			destination,
			identity,
			next,
		}
	}

	fn engine(&self) -> Engine {
		EngineBuilder::new(self.entry.clone(), self.project.clone())
			.with_scenes(vec![(self.next.clone(), self.destination.clone())])
			.build()
			.unwrap()
	}

	fn transition(engine: &mut Engine) {
		let (candidate, _) = engine.prepare_pending_play_scene().unwrap();
		engine.commit_play_scene(candidate).unwrap();
	}

	fn record(&self) -> PlaytestTrace {
		let mut engine = self.engine();
		engine
			.arm_playtest_recording(self.identity.clone())
			.unwrap();
		command(&mut engine, Command::StartPlay);
		let step = f64::from(self.identity.fixed_hz).recip();
		let outcome = engine.tick(step).unwrap();
		assert_eq!(outcome.requested_scene.as_ref(), Some(&self.next));
		Self::transition(&mut engine);
		command(&mut engine, Command::SetPaused { paused: true });
		command(&mut engine, Command::SetPaused { paused: false });
		replay_engine_input(&mut engine, &[], Default::default()).unwrap();
		replay_engine_input(&mut engine, &[Key::W.into()], Default::default()).unwrap();
		for _ in 0..24 {
			assert_eq!(engine.tick(step).unwrap().steps, 1);
		}
		engine.finish_playtest_recording().unwrap()
	}
}

fn command(engine: &mut Engine, command: Command) {
	engine
		.execute(EditorCommandRequest {
			expected_revision: engine.session().revision(),
			command,
		})
		.unwrap();
}

fn key(text: &str) -> EntityKey {
	EntityKey::new(text).unwrap()
}

fn entity(name: &str, position: [f32; 3]) -> EntityData {
	EntityData::new(key(name), name, "box.glb").with_transform(TransformData {
		position,
		..Default::default()
	})
}

fn scene(entities: Vec<EntityData>) -> SceneData {
	SceneData {
		schema_version: CURRENT_SCHEMA_VERSION,
		bindings: Default::default(),
		entities,
		camera: Default::default(),
		default_game_camera: None,
		environment: Default::default(),
		lights: Vec::new(),
		organization: Default::default(),
		navigation: None,
	}
}

#[test]
fn replays_an_authored_transition_and_matches_exact_sampled_route() {
	let fixture = Fixture::new();
	let trace = fixture.record();
	let summary = trace.summary().unwrap();
	assert_eq!(summary.elapsed_ticks, 25);
	assert_eq!(summary.checkpoints[0].name, "gate");
	assert_eq!(summary.position_samples, 4);
	let mut replay = PlaytestReplay::new(trace, &fixture.identity, &fixture.project).unwrap();
	let mut engine = fixture.engine();
	command(&mut engine, Command::StartPlay);
	engine.set_playtest_replay_observing(true).unwrap();
	replay
		.begin(
			&engine.play_status().unwrap(),
			engine.playtest_initial_position(),
		)
		.unwrap();
	let mut transitions = 0;
	for _ in 0..96 {
		let status = engine.play_status().unwrap();
		let entry = (status.scene_generation > 0)
			.then(|| engine.playtest_initial_position())
			.flatten();
		match replay.next(&status, entry).unwrap() {
			ReplayAction::Buttons(held) => {
				replay_engine_input(&mut engine, &held, Default::default()).unwrap()
			}
			ReplayAction::Pause(paused) => {
				command(&mut engine, Command::SetPaused { paused });
				if !paused {
					replay_engine_input(&mut engine, &[], Default::default()).unwrap();
				}
			}
			ReplayAction::Tick { elapsed } => {
				replay.accept_tick(&engine.tick(elapsed).unwrap()).unwrap()
			}
			ReplayAction::WaitForTransition => {
				Fixture::transition(&mut engine);
				transitions += 1;
			}
			ReplayAction::Continue => {}
			ReplayAction::Complete => break,
			other => panic!("unexpected fixture action {other:?}"),
		}
	}
	assert_eq!(transitions, 1);
	assert_eq!(replay.summary().unwrap(), summary);
	command(&mut engine, Command::StopPlay);
	assert_eq!(*engine.session().authored_document(), fixture.entry);
}

#[test]
fn fails_before_play_for_identity_changes_and_checks_run_and_observation_ownership() {
	let fixture = Fixture::new();
	let trace = fixture.record();
	let mut identity = fixture.identity.clone();
	identity.playable_fingerprint = PlaytestFingerprint([99; 32]);
	let rejected = PlaytestReplay::new(trace.clone(), &identity, &fixture.project)
		.err()
		.unwrap();
	assert!(
		rejected.contains("changed")
			&& rejected.contains(&identity.playable_fingerprint.to_string())
	);
	let mut replay = PlaytestReplay::new(trace, &fixture.identity, &fixture.project).unwrap();
	let mut engine = fixture.engine();
	command(&mut engine, Command::StartPlay);
	let mut status = engine.play_status().unwrap();
	replay.begin(&status, None).unwrap();
	assert!(
		replay
			.next(&status, None)
			.unwrap_err()
			.contains("Actor position differs")
	);
	status.run_id.push_str("-stale");
	let error = replay.next(&status, None).unwrap_err();
	assert!(
		error.contains("entry")
			&& error.contains("tick 0")
			&& error.contains("cancelled or replaced")
	);
}

#[test]
fn pending_transition_timeout_and_failure_report_scene_and_tick() {
	let fixture = Fixture::new();
	let trace = fixture.record();
	let mut replay = PlaytestReplay::new(trace, &fixture.identity, &fixture.project).unwrap();
	let mut engine = fixture.engine();
	command(&mut engine, Command::StartPlay);
	engine.set_playtest_replay_observing(true).unwrap();
	replay
		.begin(
			&engine.play_status().unwrap(),
			engine.playtest_initial_position(),
		)
		.unwrap();
	assert_eq!(
		replay.next(&engine.play_status().unwrap(), None).unwrap(),
		ReplayAction::Continue
	);
	let ReplayAction::Tick { elapsed } = replay.next(&engine.play_status().unwrap(), None).unwrap()
	else {
		panic!("expected fixed step");
	};
	replay.accept_tick(&engine.tick(elapsed).unwrap()).unwrap();
	let status = engine.play_status().unwrap();
	assert_eq!(replay.next(&status, None).unwrap(), ReplayAction::Continue);
	assert_eq!(
		replay.next(&status, None).unwrap(),
		ReplayAction::WaitForTransition
	);
	replay.transition_since = Instant::now().checked_sub(TRANSITION_TIMEOUT);
	let timeout = replay.next(&status, None).unwrap_err();
	assert!(
		timeout.contains("entry at tick 1")
			&& timeout.contains("Timed out preparing recorded scene next")
	);
	let attempt = engine.pending_scene_transition().unwrap().clone();
	engine
		.finish_unsuccessful_scene_transition(&attempt, true)
		.unwrap();
	let failure = replay
		.next(&engine.play_status().unwrap(), None)
		.unwrap_err();
	assert!(
		failure.contains("entry at tick 1") && failure.contains("Scene transition to next failed")
	);
}

#[test]
fn complete_trace_rejects_an_unrecorded_terminal_transition() {
	let fixture = Fixture::new();
	let mut trace = fixture.record();
	let transition = trace
		.records
		.iter()
		.position(|record| matches!(record, PlaytestRecord::Transition { .. }))
		.unwrap();
	trace.records.truncate(transition);
	let mut replay = PlaytestReplay::new(trace, &fixture.identity, &fixture.project).unwrap();
	let mut engine = fixture.engine();
	command(&mut engine, Command::StartPlay);
	engine.set_playtest_replay_observing(true).unwrap();
	let status = engine.play_status().unwrap();
	replay
		.begin(&status, engine.playtest_initial_position())
		.unwrap();
	assert_eq!(replay.next(&status, None).unwrap(), ReplayAction::Continue);
	let ReplayAction::Tick { elapsed } = replay.next(&status, None).unwrap() else {
		panic!("expected fixed step")
	};
	replay.accept_tick(&engine.tick(elapsed).unwrap()).unwrap();
	let status = engine.play_status().unwrap();
	assert_eq!(replay.next(&status, None).unwrap(), ReplayAction::Continue);
	assert!(
		replay
			.next(&status, None)
			.unwrap_err()
			.contains("unrecorded scene transition")
	);
}

struct LocalFiles(PathBuf);

impl Drop for LocalFiles {
	fn drop(&mut self) {
		let _ = fs::remove_file(self.0.join("trace.json"));
		let _ = fs::remove_file(self.0.join("oversized.json"));
		let _ = fs::remove_dir(&self.0);
	}
}

#[test]
fn selected_trace_files_are_bounded_and_exclusively_published() {
	let fixture = Fixture::new();
	let trace = fixture.record();
	let files =
		LocalFiles(std::env::temp_dir().join(format!("engine-playtest-{}", uuid::Uuid::new_v4())));
	fs::create_dir(&files.0).unwrap();
	let path = files.0.join("trace.json");
	assert!(validate_trace_output(PathBuf::from("relative.json").as_path()).is_err());
	write_trace(&path, &trace).unwrap();
	assert_eq!(read_trace(&path).unwrap(), trace);
	assert!(
		write_trace(&path, &trace)
			.unwrap_err()
			.contains("already exists")
	);
	let larger = files.0.join("oversized.json");
	fs::write(&larger, vec![b' '; MAX_PLAYTEST_BYTES + 1]).unwrap();
	assert!(read_trace(&larger).unwrap_err().contains("1 MiB"));
}

#[test]
#[ignore = "opt-in CPU measurement; use the release profile"]
fn matched_playtest_recording_tick_performance() {
	struct Arm {
		world: Arc<SceneData>,
		native_state: serde_json::Value,
		timings: serde_json::Value,
		trace: Option<serde_json::Value>,
	}

	const TRIALS: usize = 3;
	const WARM_TICKS: usize = 256;
	const MEASURED_TICKS: usize = 6_000;
	let mut fixture = Fixture::new();
	fixture.project.input_profile = Some(Default::default());
	let fixed_seconds = f64::from(fixture.identity.fixed_hz).recip();
	let run = |recording: bool| {
		let mut engine = fixture.engine();
		if recording {
			engine
				.arm_playtest_recording(fixture.identity.clone())
				.unwrap();
		}
		command(&mut engine, Command::StartPlay);
		let first = engine.tick(fixed_seconds).unwrap();
		assert_eq!(first.requested_scene.as_ref(), Some(&fixture.next));
		Fixture::transition(&mut engine);
		replay_engine_input(&mut engine, &[Key::W.into()], Default::default()).unwrap();
		let destination = engine.session().render_document();
		for _ in 0..WARM_TICKS {
			assert_eq!(engine.tick(fixed_seconds).unwrap().steps, 1);
		}
		let mut durations = Vec::with_capacity(MEASURED_TICKS);
		for _ in 0..MEASURED_TICKS {
			let start = Instant::now();
			let outcome = black_box(engine.tick(black_box(fixed_seconds)).unwrap());
			durations.push(start.elapsed().as_nanos());
			assert_eq!(outcome.steps, 1);
		}
		durations.sort_unstable();
		let state = engine.session().render_document();
		assert_ne!(
			state.entities[0].transform.position,
			destination.entities[0].transform.position
		);
		let trace = recording.then(|| {
			let trace = engine.finish_playtest_recording().unwrap();
			let summary = trace.summary().unwrap();
			assert_eq!(summary.end, PlaytestEnd::Complete);
			assert_eq!(
				summary.elapsed_ticks as usize,
				1 + WARM_TICKS + MEASURED_TICKS
			);
			assert!(summary.position_samples > 500);
			assert_eq!(summary.checkpoints.len(), 1);
			let bytes = trace.to_json().unwrap().len();
			assert!(bytes <= MAX_PLAYTEST_BYTES);
			serde_json::json!({
				"bytes": bytes,
				"records": trace.records.len(),
				"position_samples": summary.position_samples,
				"elapsed_ticks": summary.elapsed_ticks,
			})
		});
		let timings = serde_json::json!({
			"p50_ns": durations[(MEASURED_TICKS * 50).div_ceil(100) - 1],
			"p95_ns": durations[(MEASURED_TICKS * 95).div_ceil(100) - 1],
		});
		Arm {
			world: state,
			native_state: engine.session().native_replay_state(),
			timings,
			trace,
		}
	};

	// Alternate arm order to reduce the effect of process warmup or machine drift.
	for trial in 0..TRIALS {
		let recording_first = trial % 2 == 1;
		let first = run(recording_first);
		let second = run(!recording_first);
		let (baseline, recorded) = if recording_first {
			(second, first)
		} else {
			(first, second)
		};
		assert_eq!(recorded.world, baseline.world);
		assert_eq!(recorded.native_state, baseline.native_state);
		println!(
			"{}",
			serde_json::json!({
				"trial": trial + 1,
				"recording_first": recording_first,
				"fixed_hz": fixture.identity.fixed_hz,
				"warm_ticks": WARM_TICKS,
				"measured_ticks": MEASURED_TICKS,
				"baseline": baseline.timings,
				"recording": recorded.timings,
				"trace": recorded.trace,
			})
		);
	}
}
