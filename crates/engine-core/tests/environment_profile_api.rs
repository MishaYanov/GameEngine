mod support;

use engine_core::{
	EngineBuilder, SceneData,
	command::{EditorCommandDto, EditorCommandRequest},
	components::{ComponentId, NO_MESH_PATH, ParticleEmitterComponent, ParticleEmitterSettings},
	environment_profile::{
		ENVIRONMENT_PROFILE_SCHEMA_VERSION, EnvironmentCueStatus, EnvironmentKeyframe,
		EnvironmentMember, EnvironmentProfile, EnvironmentValues,
	},
	game_session::GameSession,
	project::{ProjectData, RegionBounds, SceneRoute, SceneRouteId, WorldRegion},
	scene_catalog::{SceneDescriptor, SceneId},
	scene_data::EntityData,
	sequence::{SequenceAction, SequenceAsset, SequenceCue, SequenceInstance},
	simulation_session::{
		ActionWriter, ConfiguredBehaviorFactory, GameModule, GameModuleFactory, InputFrame,
		SimulationSession,
	},
	world::RuntimeWorld,
};
use std::{collections::BTreeMap, sync::Arc};
use support::{entity, key, scene};

const STEP: f64 = 1.0 / 60.0;

struct Fixture {
	project: ProjectData,
	first: SceneId,
	second: SceneId,
	third: SceneId,
	doc: Arc<SceneData>,
}

impl Fixture {
	fn new() -> Self {
		let first = SceneId::new("first").unwrap();
		let second = SceneId::new("second").unwrap();
		let third = SceneId::new("third").unwrap();
		let mut rain = EntityData::new(key("rain"), "Rain", NO_MESH_PATH).with_renderable(false);
		rain.particle_emitter = Some(ParticleEmitterComponent {
			id: ComponentId::new("rain-emitter").unwrap(),
			enabled: true,
			settings: ParticleEmitterSettings {
				rate_per_second: 60.0,
				..Default::default()
			},
		});
		let doc = Arc::new(scene(vec![
			rain,
			entity("arrive", [0.0; 3]),
			entity("actor", [0.0; 3]),
		]));
		let mut project =
			ProjectData::for_scene_with_id("Environment", first.clone(), "scenes/first.json", &doc)
				.unwrap();
		for scene in [&second, &third] {
			project
				.scenes
				.insert(
					SceneDescriptor::new(scene.clone(), format!("scenes/{}.json", scene.as_str()))
						.unwrap(),
				)
				.unwrap();
		}
		project.sequences.assets.push(SequenceAsset {
			id: key("weather-signal"),
			schema_version: 1,
			duration_ms: 40,
			cues: vec![SequenceCue {
				at_ms: 0,
				action: SequenceAction::Subtitle {
					text: "The rain starts".into(),
					duration_ms: 20,
				},
			}],
		});
		let member = |scene_id: SceneId| EnvironmentMember {
			cue_bindings: BTreeMap::from([(
				key("rain-onset"),
				key(&format!("signal-{}", scene_id.as_str())),
			)]),
			scene_id,
			sun: None,
			precipitation: Some(key("rain")),
		};
		let keyframes = vec![
			EnvironmentKeyframe {
				tick: 0,
				values: values(0.0),
				cue_slot: None,
			},
			EnvironmentKeyframe {
				tick: 2,
				values: values(1.0),
				cue_slot: Some(key("rain-onset")),
			},
			EnvironmentKeyframe {
				tick: 3,
				values: values(1.0),
				cue_slot: Some(key("rain-onset")),
			},
		];
		project.environment.profiles = vec![
			EnvironmentProfile {
				id: key("lowlands"),
				schema_version: ENVIRONMENT_PROFILE_SCHEMA_VERSION,
				duration_ticks: 8,
				start_phase_ticks: 0,
				members: vec![member(first.clone()), member(second.clone())],
				keyframes: keyframes.clone(),
			},
			EnvironmentProfile {
				id: key("mountains"),
				schema_version: ENVIRONMENT_PROFILE_SCHEMA_VERSION,
				duration_ticks: 8,
				start_phase_ticks: 1,
				members: vec![member(third.clone())],
				keyframes,
			},
		];
		for scene in [&first, &second, &third] {
			project.sequences.instances.push(SequenceInstance {
				id: key(&format!("signal-{}", scene.as_str())),
				scene_id: scene.clone(),
				sequence_id: key("weather-signal"),
				bindings: BTreeMap::new(),
				trigger: None,
				once_per_entry: false,
			});
		}
		for scene in [&first, &second, &third] {
			project.validate_scene_for(scene, &doc).unwrap();
		}
		Self {
			project,
			first,
			second,
			third,
			doc,
		}
	}

	fn play(&self) -> GameSession {
		GameSession::with_factory_for_scene(
			Arc::new(self.project.clone()),
			self.first.clone(),
			Arc::clone(&self.doc),
			Arc::new(ConfiguredBehaviorFactory),
		)
		.unwrap()
	}
}

fn values(rain: f32) -> EnvironmentValues {
	EnvironmentValues {
		sun_direction: [0.0, -1.0, 0.0],
		sun_color: [1.0; 3],
		sun_intensity: 2.0,
		sky_zenith: [0.3; 3],
		sky_horizon: [0.5; 3],
		sky_exposure_ev: 0.0,
		ambient_linear: [0.2; 3],
		fog_density: rain / 3.0,
		precipitation_scale: rain,
		wet_intensity: rain,
	}
}

#[test]
#[ignore = "matched fixed-step environment profile performance measurement"]
fn measure_environment_profile_over_idle_and_moving_ticks() {
	use std::{hint::black_box, time::Instant};
	let fixture = Fixture::new();
	let mut inactive = fixture.project.clone();
	inactive.environment = Default::default();
	for moving in [false, true] {
		for profile_enabled in [false, true] {
			let mut project = if profile_enabled {
				fixture.project.clone()
			} else {
				inactive.clone()
			};
			if moving {
				project.behaviors.push(engine_core::project::SceneBehavior {
					scene_id: fixture.first.clone(),
					behavior: engine_core::project::BehaviorSpec::Spin {
						entity: key("actor"),
						angular_velocity: [0.0, 0.05, 0.0],
					},
				});
			}
			let mut session = GameSession::with_factory_for_scene(
				Arc::new(project),
				fixture.first.clone(),
				Arc::clone(&fixture.doc),
				Arc::new(ConfiguredBehaviorFactory),
			)
			.unwrap();
			for _ in 0..256 {
				black_box(session.tick(STEP).unwrap());
			}
			let mut samples = Vec::with_capacity(4_096);
			let mut cues = 0usize;
			for _ in 0..4_096 {
				let started = Instant::now();
				let outcome = black_box(session.tick(STEP).unwrap());
				samples.push(started.elapsed().as_nanos());
				cues += outcome.environment_cues.len();
			}
			assert_eq!(cues, if profile_enabled { 1024 } else { 0 });
			samples.sort_unstable();
			eprintln!(
				"ENVIRONMENT_PROFILE_TIMING moving={moving} profile={profile_enabled} median_ns={} p95_ns={} committed_cues={cues}",
				samples[2047], samples[3891]
			);
		}
	}
}

#[test]
fn fixed_tick_drives_weather_cues_and_particles_consistently_across_frame_groups() {
	let fixture = Fixture::new();
	let mut single = fixture.play();
	let mut grouped = fixture.play();
	let mut cues = Vec::new();
	assert!(single.needs_tick());
	assert_eq!(single.environment().unwrap().phase_ticks, 0);
	single.active_mut().set_paused(true);
	assert!(!single.needs_tick());
	assert_eq!(single.tick(STEP * 7.0).unwrap().steps, 0);
	assert_eq!(single.environment().unwrap().phase_ticks, 0);
	single.active_mut().set_paused(false);
	for _ in 0..8 {
		cues.extend(single.tick(STEP).unwrap().environment_cues);
	}
	let grouped_result = grouped.tick(8.0 * STEP).unwrap();
	assert_eq!(grouped_result.steps, 8);
	assert_eq!(grouped_result.environment_cues, cues);
	assert_eq!(cues.len(), 2);
	assert_eq!(cues[0].status, EnvironmentCueStatus::Started);
	assert_eq!(cues[1].status, EnvironmentCueStatus::Busy);
	assert_eq!(cues[0].sequence_instance, key("signal-first"));
	assert_eq!(single.environment(), grouped.environment());
	assert_eq!(single.environment().unwrap().phase_ticks, 0);
	let single_particles: Vec<_> = single.active().particles().collect();
	let grouped_particles: Vec<_> = grouped.active().particles().collect();
	assert_eq!(single_particles, grouped_particles);
	assert!(!single_particles.is_empty() && single_particles.len() < 8);
	assert_eq!(
		single.active().native_replay_state()["environment"],
		grouped.active().native_replay_state()["environment"]
	);
	assert_eq!(
		single.active().native_replay_state()["environment"]["cue_count"],
		2
	);
	assert_eq!(single.active().document(), fixture.doc);
}

#[test]
fn committed_transitions_preserve_phase_only_across_matching_profiles_and_restart_resets() {
	let fixture = Fixture::new();
	let mut game = fixture.play();
	let prepared = game
		.prepare_scene(fixture.second.clone(), Arc::clone(&fixture.doc))
		.unwrap();
	let stale = game
		.prepare_scene(fixture.second.clone(), Arc::clone(&fixture.doc))
		.unwrap();
	game.tick(STEP).unwrap();
	assert_eq!(game.environment().unwrap().phase_ticks, 1);
	game.commit_scene(prepared).unwrap();
	assert_eq!(
		game.environment().unwrap().phase_ticks,
		1,
		"commit uses current phase, not the prepared phase"
	);
	assert!(game.commit_scene(stale).is_err());
	let outcome = game.tick(STEP).unwrap();
	assert_eq!(
		outcome.environment_cues[0].sequence_instance,
		key("signal-second")
	);
	let next = game
		.prepare_scene(fixture.third.clone(), Arc::clone(&fixture.doc))
		.unwrap();
	game.commit_scene(next).unwrap();
	assert_eq!(game.environment().unwrap().profile_id, key("mountains"));
	assert_eq!(game.environment().unwrap().phase_ticks, 1);
	assert_eq!(
		game.active().native_replay_state()["environment"]["cue_count"],
		1
	);
	game.tick(STEP).unwrap();
	let restarted = game
		.prepare_new_game(fixture.third, Arc::clone(&fixture.doc))
		.unwrap();
	game.commit_scene(restarted).unwrap();
	assert_eq!(game.environment().unwrap().phase_ticks, 1);
	assert_eq!(
		game.active().native_replay_state()["environment"]["cue_count"],
		0
	);
}

#[test]
fn failed_and_cancelled_route_attempts_leave_the_source_phase() {
	let mut fixture = Fixture::new();
	let route = SceneRouteId::new("to-second").unwrap();
	fixture.project.scene_routes.push(
		serde_json::from_value::<SceneRoute>(serde_json::json!({
			"id": route,
			"from": fixture.first,
			"to": fixture.second,
			"activate": {"kind": "manual"},
			"arrival": "arrive",
			"arrival_actor": "actor",
		}))
		.unwrap(),
	);
	let mut game = fixture.play();
	game.tick(STEP).unwrap();
	let first = game.request_route(&route).unwrap();
	game.fail_transition(&first).unwrap();
	assert_eq!(game.environment().unwrap().phase_ticks, 1);
	let retry = game.retry_transition(&first).unwrap();
	let abandoned = game
		.prepare_transition(&retry, Arc::clone(&fixture.doc))
		.unwrap();
	game.cancel_transition(&retry).unwrap();
	assert!(game.commit_scene(abandoned).is_err());
	assert_eq!(game.environment().unwrap().phase_ticks, 1);
	assert_eq!(game.active().scene_id(), &fixture.first);
}

#[test]
fn rejected_steps_preserve_phase_and_deliver_no_cue_evidence() {
	struct FailingFactory;
	struct FailingModule;
	impl GameModuleFactory for FailingFactory {
		fn create(&self, _: &ProjectData, _: &SceneId) -> Result<Box<dyn GameModule>, String> {
			Ok(Box::new(FailingModule))
		}
	}
	impl GameModule for FailingModule {
		fn needs_tick(&self, _: &InputFrame) -> bool {
			false
		}

		fn plan(
			&self,
			_: &RuntimeWorld,
			_: &InputFrame,
			_: f32,
			_: &mut ActionWriter<'_>,
		) -> Result<(), String> {
			Err("intentional rollback".into())
		}
	}

	let mut fixture = Fixture::new();
	fixture.project.environment.profiles[0].start_phase_ticks = 1;
	let mut simulation =
		SimulationSession::with_factory(fixture.project, fixture.doc, &FailingFactory).unwrap();
	assert!(simulation.tick(STEP).is_err());
	assert_eq!(simulation.tick_index(), 0);
	assert_eq!(simulation.environment().unwrap().phase_ticks, 1);
	assert_eq!(simulation.active_sequence(), None);
	assert_eq!(
		simulation.native_replay_state()["environment"]["cue_count"],
		0
	);
	assert_eq!(simulation.particles().count(), 0);
}

#[test]
fn project_roundtrip_edit_undo_and_streamed_cell_policy_are_preserved() {
	let fixture = Fixture::new();
	let mut legacy = fixture.project.clone();
	legacy.environment = Default::default();
	assert!(!legacy.to_json().unwrap().contains("\"environment\""));
	let project = ProjectData::from_json(&fixture.project.to_json().unwrap()).unwrap();
	assert_eq!(project, fixture.project);
	let mut unloaded = EngineBuilder::new((*fixture.doc).clone(), legacy.clone())
		.build()
		.unwrap();
	let result = unloaded.execute(EditorCommandRequest {
		expected_revision: unloaded.session().revision(),
		command: EditorCommandDto::SetProject {
			project: project.clone(),
		},
	});
	assert!(matches!(result, Err(error) if error.to_string().contains("environment bindings")));
	assert!(unloaded.session().project().environment.is_empty());
	let mut engine = EngineBuilder::new((*fixture.doc).clone(), legacy)
		.with_scenes(vec![
			(fixture.second.clone(), (*fixture.doc).clone()),
			(fixture.third.clone(), (*fixture.doc).clone()),
		])
		.build()
		.unwrap();
	for command in [
		EditorCommandDto::SetProject {
			project: project.clone(),
		},
		EditorCommandDto::Undo,
		EditorCommandDto::Redo,
	] {
		let expected_revision = engine.session().revision();
		engine
			.execute(EditorCommandRequest {
				expected_revision,
				command,
			})
			.unwrap();
	}
	assert_eq!(engine.session().project().environment, project.environment);

	let cell = SceneId::new("cell").unwrap();
	let mut region_project = project;
	region_project
		.scenes
		.insert(SceneDescriptor::new(cell.clone(), "scenes/cell.json").unwrap())
		.unwrap();
	region_project.world_regions.push(WorldRegion {
		world: fixture.first,
		scene: cell.clone(),
		bounds: RegionBounds {
			min: [0.0; 3],
			max: [4.0; 3],
		},
		preload_distance: 10.0,
		release_distance: 20.0,
	});
	assert_eq!(
		region_project.environment_profile_for(&cell).unwrap().id,
		key("lowlands")
	);
	region_project.environment.profiles[0]
		.members
		.push(EnvironmentMember {
			scene_id: cell,
			sun: None,
			precipitation: None,
			cue_bindings: BTreeMap::new(),
		});
	assert!(matches!(region_project.validate(), Err(error) if error.contains("inherit")));
}

#[test]
fn idle_profile_demands_ticks_and_legacy_projects_omit_replay_evidence() {
	let doc = Arc::new(scene(vec![]));
	let mut project = ProjectData::for_scene("Idle", "scenes/idle.json", &doc).unwrap();
	let mut legacy = SimulationSession::new(project.clone(), Arc::clone(&doc)).unwrap();
	assert!(!legacy.needs_tick());
	assert_eq!(legacy.tick(STEP).unwrap().steps, 0);
	assert!(legacy.native_replay_state().get("environment").is_none());

	project.environment.profiles.push(EnvironmentProfile {
		id: key("idle"),
		schema_version: ENVIRONMENT_PROFILE_SCHEMA_VERSION,
		duration_ticks: 7,
		start_phase_ticks: 0,
		members: vec![EnvironmentMember {
			scene_id: project.startup_scene_id.clone(),
			sun: None,
			precipitation: None,
			cue_bindings: BTreeMap::new(),
		}],
		keyframes: vec![EnvironmentKeyframe {
			tick: 0,
			values: values(0.0),
			cue_slot: None,
		}],
	});
	let mut live = SimulationSession::new(project, doc).unwrap();
	assert!(live.needs_tick());
	let outcome = live.tick(STEP).unwrap();
	assert_eq!(outcome.steps, 1);
	assert!(!outcome.environment_changed);
	assert_eq!(live.environment().unwrap().phase_ticks, 1);
}
