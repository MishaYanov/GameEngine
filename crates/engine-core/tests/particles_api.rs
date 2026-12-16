mod support;
#[path="particles_api/contact.rs"]
mod contact;
#[path = "particles_api/sprites.rs"]
mod sprites;

use engine_core::{
	asset_catalog::AssetId,
	command::{EditorCommandDto, EditorCommandRequest},
	components::{
		ComponentId, NO_MESH_PATH, NativeBehaviorComponent, NativeBehaviorSpec,
		ParticleEmissionDirection, ParticleEmitterComponent, ParticleEmitterSettings,
		ParticleLifetimeCurve, ParticleLifetimeKey, ParticleSimulationSpace,
	},
	editor::{EditorSession, PrefabData},
	particles::MAX_PARTICLES,
	project::ProjectData,
	scene_catalog::SceneId,
	scene_data::{EntityData, TransformData},
	simulation_session::{
		ActionWriter, GameModule, GameModuleFactory, InputFrame, SimulationAction,
		SimulationSession,
	},
	world::RuntimeWorld,
};
use std::sync::Arc;
use support::{key, scene};

const STEP: f64 = 1.0 / 60.0;

fn emitter(name: &str, position: [f32; 3], settings: ParticleEmitterSettings) -> EntityData {
	let mut entity = EntityData::new(key(name), name, NO_MESH_PATH)
		.with_renderable(false)
		.with_transform(TransformData {
			position,
			..Default::default()
		});
	entity.particle_emitter = Some(ParticleEmitterComponent {
		id: ComponentId::new("emitter").unwrap(),
		enabled: true,
		settings,
	});
	entity
}

fn simulator(entities: Vec<EntityData>) -> SimulationSession {
	let document = scene(entities);
	let project = ProjectData::for_scene("Particles", "scenes/main.json", &document).unwrap();
	SimulationSession::new(project, Arc::new(document)).unwrap()
}

#[test]
fn saved_lifetime_keys_interpolate_size_color_and_opacity_at_fixed_ticks() {
	let lifetime_curve = ParticleLifetimeCurve::new(vec![
		ParticleLifetimeKey { time: 0.0, size_scale: 0.5, color: [1.0, 0.0, 0.0], opacity: 1.0 },
		ParticleLifetimeKey { time: 0.5, size_scale: 2.0, color: [0.0, 1.0, 0.0], opacity: 0.4 },
		ParticleLifetimeKey { time: 1.0, size_scale: 0.0, color: [0.0, 0.0, 1.0], opacity: 0.0 },
	]).unwrap();
	let settings = ParticleEmitterSettings { rate_per_second: 60.0, lifetime_seconds: 1.0, size: 0.2,
		lifetime_curve: Some(lifetime_curve), ..Default::default() };
	let authored = scene(vec![emitter("effect", [0.0; 3], settings.clone())]);
	let reopened = engine_core::SceneData::from_json(&authored.to_json().unwrap()).unwrap();
	assert_eq!(reopened.entities[0].particle_emitter.as_ref().unwrap().settings, settings);
	let mut play = simulator(reopened.entities);
	for _ in 0..46 { play.tick(STEP).unwrap(); }
	let samples: Vec<_> = play.particles().collect();
	let oldest = &samples[0];
	assert!((oldest.size - 0.2).abs() < 0.0001);
	assert_eq!(oldest.color, [0.0, 0.5, 0.5]);
	assert!((oldest.opacity - 0.2).abs() < 0.0001);
	let birth = samples.last().unwrap();
	assert_eq!((birth.size, birth.color, birth.opacity), (0.1, [1.0, 0.0, 0.0], 1.0));
	let old = serde_json::to_value(ParticleEmitterSettings::default()).unwrap();
	assert!(old.get("lifetime_curve").is_none());
}

#[test]
fn invalid_lifetime_keys_fail_above_budget_and_at_invalid_interpolation_domains() {
	let first = serde_json::json!({"time": 0.0, "size_scale": 1.0, "color": [1, 0, 0], "opacity": 0.5});
	let last = serde_json::json!({"time": 1.0, "size_scale": 1.0, "color": [1, 0, 0], "opacity": 0.0});
	let mut same = first.clone();
	same["opacity"] = serde_json::json!(0.1);
	assert!(serde_json::from_value::<ParticleLifetimeCurve>(serde_json::json!([first, same, last])).unwrap_err().to_string().contains("increase"));
	let mut too_large = last.clone();
	too_large["size_scale"] = serde_json::json!(4.1);
	assert!(serde_json::from_value::<ParticleLifetimeCurve>(serde_json::json!([first, too_large])).is_err());
	assert!(serde_json::from_value::<ParticleLifetimeCurve>(serde_json::json!(vec![first; 9])).unwrap_err().to_string().contains("length"));
}

#[test]
fn a_saved_two_emitter_prefab_plays_at_each_placement_with_its_own_pool() {
	let root = EntityData::new(key("effect"), "Effect", NO_MESH_PATH).with_renderable(false);
	let prefab = PrefabData {
		schema_version: PrefabData::SCHEMA_VERSION,
		entities: vec![
			root.clone(),
			emitter("top", [0.0, 1.0, 0.0], ParticleEmitterSettings {
				rate_per_second: 60.0, pool_capacity: Some(1), ..Default::default()
			}).with_parent(Some(root.key.clone())),
			emitter("bottom", [0.0, -1.0, 0.0], ParticleEmitterSettings {
				rate_per_second: 60.0, pool_capacity: Some(1), ..Default::default()
			}).with_parent(Some(root.key)),
		],
		gameplay: None, reference_slots: Default::default(), composition: Default::default(),
	};
	let prefab = PrefabData::from_json(&prefab.to_json().unwrap()).unwrap();
	let authored = scene(Vec::new());
	let project = ProjectData::for_scene("Two Emitters", "scenes/main.json", &authored).unwrap();
	let mut editor = EditorSession::for_project(authored, project).unwrap();
	editor.instantiate_prefab_command(prefab.clone(), [1.0, 0.0, 0.0]).unwrap();
	editor.instantiate_prefab_command(prefab, [3.0, 0.0, 0.0]).unwrap();
	editor.execute_command(EditorCommandRequest { expected_revision: editor.revision(), command: EditorCommandDto::StartPlay }).unwrap();
	editor.tick(STEP).unwrap();
	let mut births = editor.particles().map(|sample| sample.position.map(|value| value as i32)).collect::<Vec<_>>();
	births.sort_unstable();
	assert_eq!(births, [[1, -1, 0], [1, 1, 0], [3, -1, 0], [3, 1, 0]]);
	editor.tick(STEP).unwrap();
	assert_eq!(editor.particles().count(), 4);
}

#[test]
fn particle_motion_is_identical_under_different_frame_groupings() {
	let parent = EntityData::new(key("parent"), "Parent", NO_MESH_PATH)
		.with_renderable(false)
		.with_transform(TransformData {
			position: [3., 4., 5.],
			rotation: [0., 0., std::f32::consts::FRAC_PI_2],
			..Default::default()
		});
	let local = emitter(
		"child",
		[1., 0., 0.],
		ParticleEmitterSettings {
			rate_per_second: 30.,
			spread_degrees: 0.,
			..Default::default()
		},
	)
	.with_parent(Some(parent.key.clone()));
	let entities = vec![parent, local];
	let mut single = simulator(entities.clone());
	let mut grouped = simulator(entities);
	for _ in 0..18 {
		single.tick(STEP).unwrap();
	}
	for _ in 0..6 {
		grouped.tick(3.0 * STEP).unwrap();
	}
	let samples: Vec<_> = single.particles().collect();
	assert_eq!(samples, grouped.particles().collect::<Vec<_>>());
	assert_eq!(samples.len(), 9);
	assert!((samples.last().unwrap().position[0] - 3.0).abs() < 0.0001);
	assert!((samples.last().unwrap().position[1] - 5.0).abs() < 0.0001);
	assert!(samples[0].position[0] < 3.0);
	assert!(samples[0].size < samples.last().unwrap().size);
}

#[test]
fn particle_cone_uses_parent_and_local_rotation_without_scale() {
	let samples = |parent_scale, local_scale, spread_degrees| {
		let parent = EntityData::new(key("parent"), "Parent", NO_MESH_PATH)
			.with_renderable(false)
			.with_transform(TransformData {
				position: [3., 4., 5.],
				rotation: [0., 0., std::f32::consts::FRAC_PI_2],
				scale: parent_scale,
			});
		let local = emitter(
			"child",
			[0.; 3],
			ParticleEmitterSettings {
				rate_per_second: 60.,
				gravity: 0.,
				spread_degrees,
				..Default::default()
			},
		)
		.with_parent(Some(parent.key.clone()))
		.with_transform(TransformData {
			rotation: [std::f32::consts::FRAC_PI_4, 0., 0.],
			scale: local_scale,
			..Default::default()
		});
		let mut run = simulator(vec![parent, local]);
		for _ in 0..16 {
			run.tick(STEP).unwrap();
		}
		run.particles().collect::<Vec<_>>()
	};

	for spread in [0., 30.] {
		let uniform = samples([1.; 3], [1.; 3], spread);
		assert_eq!(uniform.len(), 16);
		assert_eq!(uniform, samples([2., 1., 4.], [3., 0.5, 1.], spread));
		assert_eq!(uniform, samples([2., 1., 4.], [0., 0., 0.], spread));
		assert!(uniform[0].position[0] < 3.);
		assert!(uniform[0].position[2] > 5.);
	}
}

#[test]
fn a_rotated_spawn_disc_fills_its_area_deterministically_without_scaling() {
	let parent = EntityData::new(key("parent"), "Parent", NO_MESH_PATH)
		.with_renderable(false)
		.with_transform(TransformData {
			position: [3.0, 4.0, 5.0],
			rotation: [0.0, 0.0, std::f32::consts::FRAC_PI_2],
			scale: [2.0, 1.0, 7.0],
		});
	let disc = emitter(
		"disc",
		[0.0; 3],
		ParticleEmitterSettings {
			rate_per_second: 60.0,
			lifetime_seconds: 10.0,
			speed: 0.0,
			gravity: 0.0,
			spawn_radius: 8.0,
			..Default::default()
		},
	)
		.with_parent(Some(parent.key.clone()));
	let entities = vec![parent, disc];
	let mut per_step = simulator(entities.clone());
	let mut grouped = simulator(entities);
	for _ in 0..192 {
		per_step.tick(STEP).unwrap();
	}
	for _ in 0..48 {
		grouped.tick(4.0 * STEP).unwrap();
	}
	let samples = per_step.particles().collect::<Vec<_>>();
	assert_eq!(samples.len(), 192);
	assert_eq!(samples, grouped.particles().collect::<Vec<_>>());
	let mut inner = 0;
	let mut outer = 0;
	for sample in samples {
		let [x, y, z] = sample.position;
		assert!(
			(x - 3.0).abs() < 0.0001,
			"disc plane must rotate with the emitter"
		);
		let distance = (y - 4.0).hypot(z - 5.0);
		assert!(distance <= 8.001);
		inner += usize::from(distance < 4.0);
		outer += usize::from(distance > 7.0);
	}
	assert!(
		(31..=66).contains(&inner),
		"{inner} births in the inner quarter of the area"
	);
	assert!(
		(27..=67).contains(&outer),
		"{outer} births in the outer quarter of the area"
	);
}

#[test]
fn world_rain_ignores_emitter_rotation_and_falls_from_a_horizontal_disc() {
	let parent = EntityData::new(key("parent"), "Parent", NO_MESH_PATH)
		.with_renderable(false)
		.with_transform(TransformData {
			position: [3.0, 4.0, 5.0],
			rotation: [0.0, 0.0, std::f32::consts::FRAC_PI_2],
			..Default::default()
		});
	let rain = emitter(
		"rain",
		[0.; 3],
		ParticleEmitterSettings {
			rate_per_second: 60.0,
			spread_degrees: 0.0,
			spawn_radius: 8.0,
			speed: 6.0,
			gravity: 0.0,
			emission_direction: ParticleEmissionDirection::Down,
			simulation_space: Some(ParticleSimulationSpace::World),
			..Default::default()
		},
	)
		.with_parent(Some(parent.key.clone()));
	let mut run = simulator(vec![parent, rain]);
	run.tick(STEP).unwrap();
	let birth = run.particles().next().unwrap();
	let [x, y, z] = birth.position;
	assert_eq!(y, 4.0);
	let radius = (x - 3.0).hypot(z - 5.0);
	assert!(radius > 0.1 && radius <= 8.0);
	assert_eq!(birth.sprite_down, Some([0., -1., 0.]));

	run.tick(STEP).unwrap();
	let aged = run.particles().next().unwrap();
	assert_eq!(aged.position, [x, 3.9, z]);
}

#[test]
fn spawn_radius_defaults_to_point_and_round_trips_only_when_nonzero() {
	let original = ParticleEmitterSettings::default();
	let point = serde_json::to_value(&original).unwrap();
	assert!(point.get("spawn_radius").is_none());
	assert!(point.get("simulation_space").is_none());
	assert!(point.get("emission_direction").is_none());
	assert_eq!(
		serde_json::from_value::<ParticleEmitterSettings>(point).unwrap(),
		original
	);
	let mut disc = ParticleEmitterSettings {
		spawn_radius: 12.5,
		simulation_space: Some(ParticleSimulationSpace::Object),
		emission_direction: ParticleEmissionDirection::Down,
		..original
	};
	let serialized = serde_json::to_value(&disc).unwrap();
	assert_eq!(serialized["spawn_radius"], 12.5);
	assert_eq!(serialized["simulation_space"], "object");
	assert_eq!(serialized["emission_direction"], "down");
	assert_eq!(
		serde_json::from_value::<ParticleEmitterSettings>(serde_json::to_value(&disc).unwrap())
			.unwrap(),
		disc
	);
	assert!(disc.validate().is_ok());
	for value in [-0.01, 1000.01, f32::NAN, f32::INFINITY] {
		disc.spawn_radius = value;
		assert!(disc.validate().is_err());
	}
}

#[test]
fn per_emitter_and_scene_limits_drop_excess_births() {
	let settings = ParticleEmitterSettings {
		rate_per_second: 128.,
		lifetime_seconds: 10.0,
		..Default::default()
	};
	let mut single = simulator(vec![emitter("single", [0.; 3], settings.clone())]);
	for _ in 0..180 {
		single.tick(STEP).unwrap();
	}
	assert_eq!(single.particles().count(), 192);

	let mut run = simulator(
		(0..20)
			.map(|index| {
				emitter(
					&format!("emitter-{index:02}"),
					[index as f32 * 10000., 0., 0.],
					settings.clone(),
				)
			})
			.collect(),
	);
	for _ in 0..180 {
		run.tick(STEP).unwrap();
	}
	let samples: Vec<_> = run.particles().collect();
	assert_eq!(samples.len(), MAX_PARTICLES);
	let mut counts = [0; 20];
	for sample in samples {
		let index = (sample.position[0] / 10000.).round() as usize;
		counts[index] += 1;
	}
	assert!(counts.into_iter().all(|count| count <= 192));
}

#[test]
fn a_spawned_emitter_begins_at_its_placement_and_retires_with_its_owner() {
	let mut run = spawn_short_lived_emitter(ParticleEmitterSettings::default());
	assert!(run.tick(STEP).unwrap().particles_changed);
	assert_eq!(run.particles().next().unwrap().position, [2., 3., 4.]);
	let expired = run.tick(STEP).unwrap();
	assert!(expired.particles_changed && expired.changes.topology_changed);
	assert_eq!(run.particles().count(), 0);
}

#[test]
fn an_opted_in_sprite_trail_finishes_after_its_owner_despawns() {
	let sprite = AssetId::generate();
	let mut run = spawn_short_lived_emitter(ParticleEmitterSettings {
		lifetime_seconds: 0.1,
		linger_on_despawn: true,
		sprite_asset_id: Some(sprite.clone()),
		..Default::default()
	});
	run.tick(STEP).unwrap();
	let original = run.particles().next().unwrap();
	assert_eq!(original.position, [2., 3., 4.]);
	assert_eq!(original.sprite_asset_id.as_deref(), Some(&sprite));
	assert!(run.tick(STEP).unwrap().changes.topology_changed);
	let tail: Vec<_> = run.particles().collect();
	assert_eq!(tail.len(), 1);
	assert_eq!(tail[0].sprite_asset_id.as_deref(), Some(&sprite));
	assert!(tail[0].size < original.size);
	for _ in 0..6 {
		run.tick(STEP).unwrap();
	}
	assert_eq!(run.particles().count(), 0);
}

fn spawn_short_lived_emitter(settings: ParticleEmitterSettings) -> SimulationSession {
	let mut spawner =
		EntityData::new(key("spawner"), "Spawner", NO_MESH_PATH).with_renderable(false);
	spawner.native_behaviors.push(NativeBehaviorComponent {
		id: ComponentId::new("timed-spawner").unwrap(),
		enabled: true,
		behavior: NativeBehaviorSpec::TimedSpawner {
			prefab_path: "prefabs/spark.json".into(),
			interval_ticks: 2,
			max_alive: 1,
			lifetime_ticks: 2,
			spawn_offset: [2., 3., 4.],
			bindings: Default::default(),
		},
	});
	let mut run = simulator(vec![spawner]);
	run.tick(STEP * 2.0).unwrap();
	let request = run.pending_runtime_spawns().into_iter().next().unwrap();
	let prefab = PrefabData {
		schema_version: PrefabData::SCHEMA_VERSION,
		entities: vec![emitter(
			"spark",
			[0.; 3],
			ParticleEmitterSettings {
				rate_per_second: 60.,
				..settings
			},
		)],
		gameplay: None,
		reference_slots: Default::default(),
		composition: Default::default(),
	};
	let prepared = run
		.prepare_runtime_spawn(&prefab, &"a".repeat(64), request.position, Some(request.id))
		.unwrap();
	run.commit_runtime_spawn(prepared).unwrap();
	run
}

#[test]
fn play_restart_clears_particles_and_restarts_the_seed() {
	let entities = vec![emitter(
		"test",
		[0.; 3],
		ParticleEmitterSettings {
			rate_per_second: 60.,
			..Default::default()
		},
	)];
	let document = scene(entities);
	let project = ProjectData::for_scene("Particles", "scenes/main.json", &document).unwrap();
	let mut editor = EditorSession::for_project(document, project).unwrap();
	let authored = editor.authored_document();
	let execute = |editor: &mut EditorSession, command: EditorCommandDto| {
		editor
			.execute_command(EditorCommandRequest {
				expected_revision: editor.revision(),
				command,
			})
			.unwrap();
	};
	execute(&mut editor, EditorCommandDto::StartPlay);
	let revision = editor.scene_revision();
	let outcome = editor.tick(STEP * 3.0).unwrap();
	assert!(outcome.particles_changed);
	assert!(outcome.changes.is_empty());
	assert_eq!(editor.scene_revision(), revision);
	let samples = editor.particles().collect::<Vec<_>>();
	assert_eq!(samples.len(), 3);
	execute(&mut editor, EditorCommandDto::StopPlay);
	assert_eq!(editor.particles().count(), 0);
	assert_eq!(editor.authored_document(), authored);
	execute(&mut editor, EditorCommandDto::StartPlay);
	editor.tick(STEP * 3.0).unwrap();
	assert_eq!(editor.particles().collect::<Vec<_>>(), samples);
}

struct RejectedSecondStep;

impl GameModuleFactory for RejectedSecondStep {
	fn create(&self, _: &ProjectData, _: &SceneId) -> Result<Box<dyn GameModule>, String> {
		Ok(Box::new(Self))
	}
}

impl GameModule for RejectedSecondStep {
	fn needs_tick(&self, _: &InputFrame) -> bool {
		false
	}

	fn plan(
		&self,
		world: &RuntimeWorld,
		_: &InputFrame,
		_: f32,
		out: &mut ActionWriter<'_>,
	) -> Result<(), String> {
		let object = &world.data().entities[0];
		if object.transform.position[0] > 0.0 {
			return Err("particle rollback test rejects the second step".into());
		}
		out.push(SimulationAction::SetTransform {
			entity: object.key.clone(),
			transform: TransformData {
				position: [1., 0., 0.],
				..Default::default()
			},
		})
	}
}

#[test]
fn rejected_catch_up_does_not_commit_particle_births() {
	let document = scene(vec![emitter(
		"test",
		[0.; 3],
		ParticleEmitterSettings {
			rate_per_second: 60.,
			..Default::default()
		},
	)]);
	let project = ProjectData::for_scene("Particles", "scenes/main.json", &document).unwrap();
	let mut run =
		SimulationSession::with_factory(project, Arc::new(document), &RejectedSecondStep).unwrap();
	assert!(run.tick(STEP * 2.0).is_err());
	assert_eq!(run.particles().count(), 0);
	run.set_paused(false);
	assert!(run.tick(STEP).unwrap().particles_changed);
	let samples = run.particles().collect::<Vec<_>>();
	assert_eq!(samples[0].position, [1., 0., 0.]);
	assert!(run.tick(STEP).is_err());
	assert_eq!(run.particles().collect::<Vec<_>>(), samples);
}
