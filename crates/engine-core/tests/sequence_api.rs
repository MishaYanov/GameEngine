mod support;

use engine_core::{
	SceneData,
	asset_catalog::AssetId,
	audio_clip::AudioClipRef,
	components::{
		AudioSourceComponent, AudioSourcePlayback, AudioSourceSettings, ComponentId, NO_MESH_PATH,
	},
	game_camera::{CameraComponent, CameraSettings},
	material::MaterialFloat,
	project::{BehaviorSpace, BehaviorSpec, ProjectData},
	scene_audio::AudioOnsetCause,
	scene_data::{ColliderData, ColliderInteraction},
	sequence::{
		SequenceAction, SequenceAsset, SequenceCue, SequenceEvent, SequenceInstance,
		SequenceTrigger,
	},
	simulation_session::SimulationSession,
};
use std::{collections::BTreeMap, sync::Arc};
use support::{entity, key, scene};

fn fixture(fixed_hz: u32, trigger: bool) -> (ProjectData, Arc<SceneData>) {
	let base = scene(vec![]);
	let make_camera = |name: &str, x| {
		let mut camera = entity(name, [x, 1.5, 0.]).with_renderable(false);
		camera.model_path = NO_MESH_PATH.into();
		camera.camera = Some(Box::new(CameraComponent {
			id: ComponentId::generate(),
			enabled: true,
			settings: CameraSettings::from_legacy(&base.camera),
		}));
		camera
	};
	let mut actor = entity("actor", [0.0; 3]);
	actor.collider = Some(ColliderData::Sphere {
		radius: 0.25,
		offset: [0.0; 3],
		interaction: ColliderInteraction::default(),
	});
	let mut sensor = entity("sensor", [0.0; 3]);
	sensor.collider = Some(ColliderData::Box {
		half_extents: [0.5; 3],
		offset: [0.0; 3],
		interaction: ColliderInteraction {
			sensor: true,
			..Default::default()
		},
	});
	let mut source = entity("sound-source", [0.; 3]).with_renderable(false);
	source.audio_source = Some(Box::new(AudioSourceComponent {
		id: ComponentId::generate(),
		enabled: true,
		settings: AudioSourceSettings {
			clip: Some(AudioClipRef {
				asset: AssetId::generate(),
			}),
			playback: AudioSourcePlayback::OnEvent,
			..Default::default()
		},
	}));

	let mut document = scene(vec![
		make_camera("default", 0.),
		make_camera("previous", 3.),
		make_camera("shot", 6.),
		actor,
		sensor,
		source,
	]);
	document.default_game_camera = Some(key("default"));
	let document = Arc::new(document);
	let mut project = ProjectData::for_scene("Sequence", "scenes/main.json", &document).unwrap();
	project.fixed_hz = fixed_hz;
	project.add_behavior(BehaviorSpec::ControlledMove {
		entity: key("actor"),
		speed: 5.,
		space: BehaviorSpace::World,
	});
	project.sequences.assets.push(SequenceAsset {
		id: key("camera-reveal"),
		schema_version: 1,
		duration_ms: 200,
		cues: vec![
			SequenceCue {
				at_ms: 0,
				action: SequenceAction::CameraCut { role: key("shot") },
			},
			SequenceCue {
				at_ms: 30,
				action: SequenceAction::Subtitle {
					text: "The gate is open.".into(),
					duration_ms: 130,
				},
			},
			SequenceCue {
				at_ms: 190,
				action: SequenceAction::Audio { role: key("voice") },
			},
		],
	});
	project.sequences.instances.push(SequenceInstance {
		id: key("reveal"),
		scene_id: project.startup_scene_id.clone(),
		sequence_id: key("camera-reveal"),
		bindings: BTreeMap::from([
			(key("shot"), key("shot")),
			(key("voice"), key("sound-source")),
		]),
		trigger: trigger.then(|| SequenceTrigger {
			sensor: key("sensor"),
			actor: key("actor"),
		}),
		once_per_entry: true,
	});
	(project, document)
}

#[test]
fn sensor_starts_and_finishes_a_timeline_in_place() {
	let (project, document) = fixture(20, true);
	project.validate().unwrap();
	let mut simulation = SimulationSession::new(project, document).unwrap();
	simulation
		.set_runtime_camera(simulation.runtime_handle(&key("previous")))
		.unwrap();
	simulation.set_controlled_input([1., 0., 0.]).unwrap();

	let entered = simulation.tick(0.05).unwrap();
	assert_eq!(
		entered.sequence_events,
		[SequenceEvent::Started {
			instance: key("reveal"),
			tick: 1
		}]
	);
	assert_eq!(simulation.active_camera_object().unwrap().key, key("shot"));
	assert_eq!(simulation.active_sequence(), Some(&key("reveal")));
	assert_eq!(
		simulation.world().data().entities[3].transform.position,
		[0.; 3]
	);

	simulation.set_paused(true);
	assert!(simulation.tick(0.5).unwrap().sequence_events.is_empty());
	assert_eq!(simulation.tick_index(), 1);
	simulation.set_paused(false);
	let speaking = simulation.tick(0.05).unwrap();
	assert!(
		matches!(speaking.sequence_events.as_slice(), [SequenceEvent::Subtitle {tick: 2, text, ..}] if text == "The gate is open.")
	);

	let end = simulation.tick(0.15).unwrap();
	assert!(matches!(
		end.sequence_events.as_slice(),
		[SequenceEvent::Finished { tick: 5, .. }]
	));
	assert!(matches!(
		&end.audio_onsets[0].cause,
		AudioOnsetCause::Sequence { cue: 2, .. }
	));
	assert_eq!(
		simulation.active_camera_object().unwrap().key,
		key("previous")
	);
	assert!(simulation.active_sequence().is_none());
	assert!(simulation.queue_sequence(&key("reveal")).is_err());
	assert!(simulation.tick(0.05).unwrap().sequence_events.is_empty());
	assert_eq!(
		simulation.world().data().entities[3].transform.position,
		[0.; 3]
	);
}

#[test]
fn skip_and_cancel_have_distinct_completion_and_cue_behavior() {
	let (project, document) = fixture(60, false);
	let mut simulation = SimulationSession::new(project, document).unwrap();
	let step = 1. / 60.;
	simulation.queue_sequence(&key("reveal")).unwrap();
	assert!(simulation.cancel_sequence());
	let aborted = simulation.tick(step).unwrap();
	assert!(matches!(
		aborted.sequence_events.as_slice(),
		[
			SequenceEvent::Started { .. },
			SequenceEvent::Cancelled { .. }
		]
	));
	simulation.queue_sequence(&key("reveal")).unwrap();
	assert!(simulation.skip_sequence());
	let skipped = simulation.tick(step).unwrap();
	assert!(matches!(
		skipped.sequence_events.as_slice(),
		[SequenceEvent::Started { .. }, SequenceEvent::Skipped { .. }]
	));
	assert!(skipped.audio_onsets.is_empty());
	assert_eq!(
		simulation.active_camera_object().unwrap().key,
		key("default")
	);
	assert!(simulation.queue_sequence(&key("reveal")).is_err());
}

#[test]
fn bindings_are_checked_and_sequence_time_uses_milliseconds() {
	let (mut project, document) = fixture(100, false);
	let mut invalid = project.clone();
	invalid.sequences.instances[0]
		.bindings
		.insert(key("shot"), key("actor"));
	assert!(
		invalid
			.sequences
			.validate_scene(&invalid.startup_scene_id, &document)
			.is_err()
	);
	project.sequences.assets[0].cues.swap(0, 1);
	assert!(project.validate().is_err());
	project.sequences.assets[0].cues.swap(0, 1);
	let mut simulation = SimulationSession::new(project, document).unwrap();
	simulation.queue_sequence(&key("reveal")).unwrap();
	for i in 1..=21 {
		let outcome = simulation.tick(0.01).unwrap();
		let terminal = outcome
			.sequence_events
			.iter()
			.any(|event| matches!(event, SequenceEvent::Finished { .. }));
		assert_eq!(terminal, i == 21);
	}
}

fn material_fixture(value: f32, duration_ms: u32) -> (ProjectData, Arc<SceneData>) {
	let (mut project, document) = fixture(20, false);
	project.sequences.assets[0].cues = vec![SequenceCue {
		at_ms: 25,
		action: SequenceAction::SetMaterialFloat {
			role: key("surface"),
			parameter: MaterialFloat::Saturation,
			value,
			duration_ms,
		},
	}];
	project.sequences.instances[0].bindings = BTreeMap::from([(key("surface"), key("actor"))]);
	(project, document)
}

#[test]
fn material_cues_quantize_the_end_time_and_affect_only_the_bound_mesh() {
	let (project, document) = material_fixture(0., 175);
	project.validate().unwrap();
	let action = &project.sequences.assets[0].cues[0].action;
	let json = serde_json::json!({
		"kind": "set_material_float", "role": "surface", "parameter": "saturation",
		"value": 0.0, "duration_ms": 175,
	});
	assert_eq!(serde_json::to_value(action).unwrap(), json);
	assert_eq!(
		&serde_json::from_value::<SequenceAction>(json).unwrap(),
		action
	);

	let mut game = SimulationSession::new(project, document.clone()).unwrap();
	game.queue_sequence(&key("reveal")).unwrap();
	game.tick(0.05).unwrap();
	assert!(game.materials().is_empty());
	// A 25 ms cue at 20 Hz starts at 50 ms and still ends exactly at 200 ms.
	game.tick(0.05).unwrap();
	assert_eq!(game.materials()[&key("actor")].saturation, Some(1.));
	game.tick(0.05).unwrap();
	assert!((game.materials()[&key("actor")].saturation.unwrap() - 2. / 3.).abs() < 1e-6);
	game.tick(0.10).unwrap();
	assert!(game.active_sequence().is_none());
	assert_eq!(game.materials()[&key("actor")].saturation, Some(0.));
	assert_eq!(game.materials().len(), 1);
	assert_eq!(game.world().data().entities, document.entities);
}

#[test]
fn immediate_material_cues_wait_for_playback_and_skipping_suppresses_them() {
	let (project, document) = material_fixture(0.5, 0);
	for skip in [true, false] {
		let mut game = SimulationSession::new(project.clone(), document.clone()).unwrap();
		game.queue_sequence(&key("reveal")).unwrap();
		game.tick(0.05).unwrap();
		assert!(game.materials().is_empty());
		if skip {
			assert!(game.skip_sequence());
		}
		game.tick(0.05).unwrap();
		assert_eq!(
			game.materials()
				.get(&key("actor"))
				.and_then(|v| v.saturation),
			(!skip).then_some(0.5)
		);
	}
}

#[test]
fn material_cues_reject_bad_values_out_of_range_times_and_incompatible_roles() {
	for (value, duration_ms) in [(f32::NAN, 0), (-0.01, 0), (1.01, 0), (1., 176)] {
		assert!(material_fixture(value, duration_ms).0.validate().is_err());
	}
	let (mut project, document) = material_fixture(1., 175);
	project.sequences.instances[0]
		.bindings
		.insert(key("surface"), key("shot"));
	assert!(
		project
			.sequences
			.validate_scene(&project.startup_scene_id, &document)
			.is_err()
	);
}

#[test]
fn simultaneous_material_cues_use_each_channels_own_range_and_duration() {
	let (mut project, document) = material_fixture(0., 175);
	let cue = |parameter, value, duration_ms| SequenceCue {
		at_ms: 25,
		action: SequenceAction::SetMaterialFloat {
			role: key("surface"),
			parameter,
			value,
			duration_ms,
		},
	};
	project.sequences.assets[0].cues.extend([
		cue(MaterialFloat::EmissionIntensity, 9., 125),
		cue(MaterialFloat::Transparency, 0.75, 0),
	]);
	project.validate().unwrap();
	let mut invalid = project.clone();
	invalid.sequences.assets[0]
		.cues
		.push(cue(MaterialFloat::Dissolve, 1.01, 0));
	assert!(invalid.validate().is_err());
	let mut game = SimulationSession::new(project, document).unwrap();
	game.queue_sequence(&key("reveal")).unwrap();
	assert_eq!(game.tick(0.15).unwrap().steps, 3);
	let values = game.materials()[&key("actor")];
	assert!((values.saturation.unwrap() - 2. / 3.).abs() < 1e-6);
	assert_eq!(values.emission_intensity, Some(5.));
	assert_eq!(values.transparency, Some(0.75));
	assert_eq!(values.normal_strength, None);
}

fn environment_cue(at_ms: u32, scale_milli: u16) -> SequenceCue {
	SequenceCue {
		at_ms,
		action: SequenceAction::SetEnvironmentScale { scale_milli },
	}
}

#[test]
fn environment_cues_require_a_bounded_integer_and_no_role() {
	let (mut project, _) = fixture(20, false);
	project.sequences.instances[0].bindings.clear();
	project.sequences.assets[0].cues = vec![environment_cue(0, 1001)];
	assert!(project.validate().is_err());
	let action = environment_cue(0, 500).action;
	let mut wire = serde_json::json!({"kind": "set_environment_scale", "scale_milli": 500});
	assert_eq!(serde_json::to_value(&action).unwrap(), wire);
	assert_eq!(
		serde_json::from_value::<SequenceAction>(wire.clone()).unwrap(),
		action
	);
	for invalid in [-1., 0.5, 65536.] {
		wire["scale_milli"] = serde_json::json!(invalid);
		assert!(serde_json::from_value::<SequenceAction>(wire.clone()).is_err());
	}
	wire["scale_milli"] = serde_json::json!(500);
	wire["role"] = serde_json::json!("shot");
	assert!(serde_json::from_value::<SequenceAction>(wire).is_err());
}

#[test]
fn timeline_keeps_running_while_the_environment_is_held_and_resumes_in_order() {
	let (mut project, document) = fixture(20, false);
	project.sequences.instances[0].bindings.clear();
	project.sequences.assets[0].cues = vec![
		environment_cue(0, 0),
		environment_cue(100, 500),
		environment_cue(150, 1000),
	];
	project.validate().unwrap();
	let mut game = SimulationSession::new(project, document).unwrap();
	game.queue_sequence(&key("reveal")).unwrap();
	for (scale, ticks) in [(0, 1), (0, 1), (500, 1), (1000, 1), (1000, 2)] {
		game.tick(0.05).unwrap();
		assert_eq!(game.environment_clock().scale_milli(), scale);
		assert_eq!(game.environment_clock().ticks(), ticks);
	}
	assert!(game.active_sequence().is_none());
	assert_eq!(game.tick_index(), 5);
	assert_eq!(game.environment_clock().elapsed_seconds(20), 0.125);
}
