mod support;

use engine_core::{
	Engine, EngineBuilder, Key, SceneData,
	asset_catalog::AssetId,
	character_controller::{CharacterControllerComponent, CharacterControllerSettings},
	command::{EditorCommandDto as Command, EditorCommandRequest},
	components::{
		ComponentId, InputActionsRef, PlayerControllerComponent, PlayerControllerSettings,
		PlayerMovementSpace,
	},
	input::{GameInputBinding, InputActionMap, InputProfile, MenuButtons, PhysicalGamepadSample},
	playtest_trace::{
		PlaytestFingerprint, PlaytestIdentity, PlaytestObservation, PlaytestRecord,
		PlaytestRecordingStatus, PlaytestScope, PlaytestTrace,
	},
	project::{BehaviorSpace, BehaviorSpec, ProjectData, SceneBehavior},
	scene_catalog::{SceneDescriptor, SceneId},
	scene_data::{ColliderData, ColliderInteraction},
};
use std::{collections::HashSet, sync::Arc};
use support::{entity, key, scene};

const STEP: f64 = 1.0 / 60.0;

struct Fixture {
	engine: Engine,
	identity: PlaytestIdentity,
	next: SceneId,
	document: Arc<SceneData>,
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
		let mut authored = scene(vec![actor, gate]);
		authored
			.bindings
			.insert("playtest_checkpoint_gate-1".into(), key("gate"));
		authored
			.bindings
			.insert("playtest_checkpoint_non-sensor".into(), key("actor"));
		let entry = SceneId::new("entry").unwrap();
		let next = SceneId::new("next").unwrap();
		let mut project =
			ProjectData::for_scene_with_id("Trace", entry.clone(), "scenes/entry.json", &authored)
				.unwrap();
		project
			.scenes
			.insert(SceneDescriptor::new(next.clone(), "scenes/next.json").unwrap())
			.unwrap();
		for scene_id in [&entry, &next] {
			project.behaviors.push(SceneBehavior {
				scene_id: scene_id.clone(),
				behavior: BehaviorSpec::ControlledMove {
					entity: key("actor"),
					speed: 2.0,
					space: BehaviorSpace::World,
				},
			});
		}
		let document = Arc::new(authored.clone());
		let engine = EngineBuilder::new(authored.clone(), project)
			.with_scenes(vec![(next.clone(), authored)])
			.build()
			.unwrap();
		Self {
			engine,
			next,
			document,
			identity: PlaytestIdentity {
				entry_scene_id: entry,
				entry_scene_path: "scenes/entry.json".into(),
				playable_fingerprint: PlaytestFingerprint([19; 32]),
				fixed_hz: 60,
			},
		}
	}

	fn command(&mut self, command: Command) {
		self.engine
			.execute(EditorCommandRequest {
				expected_revision: self.engine.session().revision(),
				command,
			})
			.unwrap();
	}

	fn advance(&mut self, frames: u32) {
		for _ in 0..frames {
			self.engine.tick(STEP).unwrap();
		}
	}
}

#[test]
fn actual_play_capture_fences_scope_and_samples_committed_checkpoints_across_scenes() {
	let mut fixture = Fixture::new();
	fixture
		.engine
		.arm_playtest_recording(fixture.identity.clone())
		.unwrap();
	assert_eq!(
		fixture.engine.playtest_recording_status(),
		PlaytestRecordingStatus::Armed
	);
	fixture.command(Command::StartPlay);
	assert_eq!(
		fixture.engine.playtest_recording_status(),
		PlaytestRecordingStatus::Recording
	);
	let status = fixture.engine.play_status().unwrap();
	let scope = PlaytestScope {
		run_id: &status.run_id,
		scene_generation: 0,
	};
	let wrong = PlaytestScope {
		run_id: "stale",
		scene_generation: 0,
	};
	fixture
		.engine
		.record_accepted_playtest_controls(wrong, &[Key::A.into()], Default::default());
	fixture
		.engine
		.set_action_controls_from_codes(
			&HashSet::from([Key::W.physical_code(), Key::F4.physical_code()]),
			PhysicalGamepadSample {
				menu: MenuButtons {
					open: true,
					..Default::default()
				},
				right_x: 10,
				..Default::default()
			},
			Default::default(),
		)
		.unwrap();
	fixture.advance(12);
	fixture.command(Command::SetPaused { paused: true });
	fixture
		.engine
		.record_accepted_playtest_controls(scope, &[Key::S.into()], Default::default());
	assert_eq!(fixture.engine.tick(4.0 * STEP).unwrap().steps, 0);
	fixture.command(Command::SetPaused { paused: false });
	let candidate = fixture
		.engine
		.session()
		.prepare_play_scene(fixture.next.clone(), Arc::clone(&fixture.document))
		.unwrap();
	fixture.engine.commit_play_scene(candidate).unwrap();
	fixture
		.engine
		.record_accepted_playtest_controls(scope, &[Key::A.into()], Default::default());
	fixture.advance(12);
	fixture.command(Command::StopPlay);
	assert_eq!(
		fixture.engine.playtest_recording_status(),
		PlaytestRecordingStatus::Ready
	);
	fixture
		.engine
		.record_accepted_playtest_controls(scope, &[Key::A.into()], Default::default());
	let trace = fixture.engine.finish_playtest_recording().unwrap();
	assert_eq!(
		fixture.engine.playtest_recording_status(),
		PlaytestRecordingStatus::Idle
	);
	assert_eq!(
		PlaytestTrace::from_json(&trace.to_json().unwrap()).unwrap(),
		trace
	);
	let buttons: Vec<_> = trace
		.records
		.iter()
		.filter_map(|record| match record {
			PlaytestRecord::Buttons { held } => Some(held.as_slice()),
			_ => None,
		})
		.collect();
	assert_eq!(buttons, [&[crate::Key::W.into()][..]]);
	assert!(
		!trace
			.records
			.iter()
			.any(|record| matches!(record, PlaytestRecord::Controller { .. }))
	);
	let summary = trace.summary().unwrap();
	assert_eq!(summary.elapsed_ticks, 24, "Recording advances through the idle destination scene");
	assert_eq!(summary.scenes[1].entry_tick, 12);
	assert_eq!(summary.scenes[1].scene_id, fixture.next);
	assert_eq!(summary.checkpoints[0].tick, 1);
	assert_eq!(summary.checkpoints[1].tick, 13);
	assert_eq!(
		summary
			.checkpoints
			.iter()
			.map(|item| item.name.as_str())
			.collect::<Vec<_>>(),
		["gate-1", "gate-1"]
	);
	assert_eq!(summary.position_samples, 4);
	assert_eq!(fixture.engine.session().render_document(), fixture.document);
}

#[test]
fn typed_input_rearm_after_possession_records_both_neutral_lanes() {
	let input_asset = AssetId::generate();
	let actor = |id: &str, position: [f32; 3], local| {
		let mut entity = entity(id, position).with_collider(Some(ColliderData::Box {
			half_extents: [0.3, 0.9, 0.3],
			offset: [0.0; 3],
			interaction: Default::default(),
		}));
		entity.character_controller = Some(CharacterControllerComponent {
			id: ComponentId::new("character").unwrap(),
			enabled: true,
			settings: CharacterControllerSettings::default(),
		});
		entity.player_controller = Some(Box::new(PlayerControllerComponent {
			id: ComponentId::new("player").unwrap(),
			enabled: true,
			settings: PlayerControllerSettings {
				input: InputActionsRef::Asset {
					asset_id: input_asset.clone(),
				},
				local,
				space: PlayerMovementSpace::World,
				control_graph: None,
			},
		}));
		entity
	};
	let authored = scene(vec![
		actor("primary", [0.0, 0.901, 0.0], true),
		actor("alternate", [5.0, 0.901, 0.0], false),
	]);
	let mut unpossessed = authored.clone();
	unpossessed.entities[0].player_controller = None;
	let mut project =
		ProjectData::for_scene("Trace possession", "scenes/main.json", &unpossessed).unwrap();
	project.input_profile = Some(InputProfile {
		actions: vec![GameInputBinding {
			id: "jump".into(),
			key: Key::Space,
			animation_parameter: None,
		}],
		..Default::default()
	});
	let identity = PlaytestIdentity {
		entry_scene_id: project.startup_scene_id.clone(),
		entry_scene_path: "scenes/main.json".into(),
		playable_fingerprint: PlaytestFingerprint([3; 32]),
		fixed_hz: 60,
	};
	let mut engine = EngineBuilder::new(authored, project)
		.input_actions_resolver(Arc::new(|_| Ok(Some(InputActionMap::starter()))))
		.build()
		.unwrap();
	engine.arm_playtest_recording(identity).unwrap();
	engine
		.execute(EditorCommandRequest {
			expected_revision: engine.session().revision(),
			command: Command::StartPlay,
		})
		.unwrap();
	let forward = HashSet::from([Key::W.physical_code()]);
	engine
		.set_action_controls_from_codes(&forward, Default::default(), Default::default())
		.unwrap();
	let status = engine.play_status().unwrap();
	let target = engine
		.session()
		.play_entity_handle(&key("alternate"))
		.unwrap();
	engine
		.request_play_possession(&status.run_id, status.scene_generation, 0, Some(target))
		.unwrap();
	assert!(engine.tick(STEP).unwrap().possession_changed);
	let blocked = HashSet::from([Key::A.physical_code()]);
	for held in [&blocked, &HashSet::new(), &forward] {
		engine
			.set_action_controls_from_codes(held, Default::default(), Default::default())
			.unwrap();
	}
	let trace = engine.finish_playtest_recording().unwrap();
	let controls: Vec<_> = trace
		.records
		.iter()
		.filter(|record| {
			matches!(
				record,
				PlaytestRecord::Buttons { .. } | PlaytestRecord::Controller { .. }
			)
		})
		.cloned()
		.collect();
	assert_eq!(
		controls,
		vec![
			PlaytestRecord::Buttons {
				held: vec![Key::W.into()]
			},
			PlaytestRecord::Buttons { held: vec![] },
			PlaytestRecord::Controller {
				left_x: 0,
				left_y: 0,
				right_x: 0,
				right_y: 0,
				face_buttons: [false; 4]
			},
			PlaytestRecord::Buttons {
				held: vec![Key::W.into()]
			},
		]
	);
}

#[test]
fn optional_replay_observation_retains_live_fixed_tick_positions_without_opening_capture() {
	let mut fixture = Fixture::new();
	fixture.command(Command::StartPlay);
	fixture.engine.set_playtest_replay_observing(true).unwrap();
	assert_eq!(
		fixture.engine.playtest_recording_status(),
		PlaytestRecordingStatus::Idle
	);
	assert!(matches!(
		fixture.engine.playtest_initial_position(),
		Some(PlaytestObservation::Position { scene_tick: 0, .. })
	));
	fixture
		.engine
		.set_game_keyboard_input_from_codes(&HashSet::from([Key::W.physical_code()]))
		.unwrap();
	let first = fixture.engine.tick(8.0 * STEP).unwrap();
	assert!(
		matches!(first.playtest_observations.as_slice(), [PlaytestObservation::Checkpoint { scene_tick: 1, name }] if name == "gate-1")
	);
	let second = fixture.engine.tick(8.0 * STEP).unwrap();
	assert!(matches!(
		second.playtest_observations.as_slice(),
		[PlaytestObservation::Position { scene_tick: 12, .. }]
	));
	fixture.engine.set_playtest_replay_observing(false).unwrap();
	assert!(
		fixture
			.engine
			.tick(8.0 * STEP)
			.unwrap()
			.playtest_observations
			.is_empty()
	);
}

#[test]
#[ignore = "local core timing fixture; run in release with --ignored --nocapture"]
fn measure_playtest_recording_tick_overhead() {
	use std::{hint::black_box, time::Instant};

	const WARMUP: u32 = 120;
	const TICKS: u32 = 2_400;
	for trial in 1..=3 {
		for recording in [false, true] {
			let mut fixture = Fixture::new();
			if recording {
				fixture
					.engine
					.arm_playtest_recording(fixture.identity.clone())
					.unwrap();
			}
			fixture.command(Command::StartPlay);
			fixture
				.engine
				.set_game_keyboard_input_from_codes(&HashSet::from([Key::W.physical_code()]))
				.unwrap();
			fixture.advance(WARMUP);
			let start = Instant::now();
			for _ in 0..TICKS {
				black_box(fixture.engine.tick(STEP).unwrap());
			}
			let elapsed = start.elapsed();
			let (records, bytes) = if recording {
				let trace = fixture.engine.finish_playtest_recording().unwrap();
				assert_eq!(trace.summary().unwrap().elapsed_ticks, WARMUP + TICKS);
				(trace.records.len(), trace.to_json().unwrap().len())
			} else {
				(0, 0)
			};
			println!(
				"trial={trial} recording={recording} ticks={TICKS} per_tick_us={:.3} records={records} bytes={bytes}",
				elapsed.as_secs_f64() * 1_000_000.0 / f64::from(TICKS)
			);
		}
	}
}
