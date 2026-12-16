use super::*;
use crate::{
	SceneData,
	collision::CollisionWorld,
	components::{ComponentId, NO_MESH_PATH, ParticleEmitterComponent},
	scene_data::CURRENT_SCHEMA_VERSION,
};

fn world(emitters: &[(&str, bool, bool)]) -> RuntimeWorld {
	let entities = emitters
		.iter()
		.map(|&(name, environment_time, linger_on_despawn)| {
			let key = EntityKey::new(name).unwrap();
			let mut entity = EntityData::new(key, name, NO_MESH_PATH).with_renderable(false);
			entity.particle_emitter = Some(ParticleEmitterComponent {
				id: ComponentId::new("emitter").unwrap(),
				enabled: true,
				settings: ParticleEmitterSettings {
					rate_per_second: 90.0,
					spawn_radius: 0.5,
					environment_time,
					linger_on_despawn,
					..Default::default()
				},
			});
			entity
		})
		.collect();
	RuntimeWorld::new(Arc::new(SceneData {
		schema_version: CURRENT_SCHEMA_VERSION,
		entities,
		bindings: Default::default(),
		camera: Default::default(),
		default_game_camera: None,
		environment: Default::default(),
		lights: Vec::new(),
		organization: Default::default(),
		navigation: None,
	}))
	.unwrap()
}

fn step(bank: &mut ParticleBank, world: &RuntimeWorld, advance: bool) -> bool {
	let collisions = CollisionWorld::new(world).unwrap();
	let rain = EntityKey::new("rain").unwrap();
	bank.step_with_environment(
		world,
		60,
		&mut ParticleQueries::new(&collisions),
		Some((&rain, 0.5)),
		advance,
	)
}

#[test]
fn environment_flag_is_absent_from_legacy_emitters() {
	let mut settings = ParticleEmitterSettings::default();
	let legacy = serde_json::to_value(&settings).unwrap();
	assert!(legacy.get("environment_time").is_none());
	assert_eq!(
		serde_json::from_value::<ParticleEmitterSettings>(legacy).unwrap(),
		settings
	);
	settings.environment_time = true;
	let authored = serde_json::to_value(&settings).unwrap();
	assert_eq!(authored["environment_time"], true);
	assert_eq!(
		serde_json::from_value::<ParticleEmitterSettings>(authored).unwrap(),
		settings
	);
}

#[test]
fn precipitation_and_opted_emitters_hold_birth_credit_motion_and_seed_while_gameplay_runs() {
	let world = world(&[
		("rain", false, false),
		("snow", true, false),
		("spell", false, false),
	]);
	let mut bank = ParticleBank::new(&world);
	for _ in 0..3 {
		assert!(step(&mut bank, &world, true));
	}
	let mut control = bank.clone();
	let samples = |bank: &ParticleBank, name: &str| {
		let emitter = &bank.emitters[&EntityKey::new(name).unwrap()];
		emitter
			.particles
			.iter()
			.map(|particle| particle.sample(emitter, 60))
			.collect::<Vec<_>>()
	};
	assert_eq!(samples(&bank, "rain").len(), 2);
	assert_eq!(samples(&bank, "snow").len(), 4);
	for _ in 0..12 {
		assert!(step(&mut bank, &world, false));
	}
	assert_ne!(samples(&bank, "spell"), samples(&control, "spell"));
	for _ in 0..4 {
		for name in ["rain", "snow"] {
			assert_eq!(samples(&bank, name), samples(&control, name));
		}
		assert!(step(&mut bank, &world, true));
		assert!(step(&mut control, &world, true));
	}
}

#[test]
fn held_particles_report_no_motion_and_despawned_trails_keep_their_clock() {
	let live = world(&[("rain", false, true), ("snow", true, true)]);
	let empty = world(&[]);
	let mut bank = ParticleBank::new(&live);
	assert!(!step(&mut bank, &live, false));
	assert_eq!(bank.particle_count(), 0);
	assert!(step(&mut bank, &live, true));
	assert!(step(&mut bank, &live, true));
	let frozen = bank.samples(60).collect::<Vec<_>>();
	assert!(!step(&mut bank, &live, false));
	assert!(!step(&mut bank, &empty, false));
	assert_eq!(bank.retired.len(), 2);
	for _ in 0..120 {
		assert!(!step(&mut bank, &empty, false));
	}
	assert_eq!(bank.samples(60).collect::<Vec<_>>(), frozen);
	assert!(step(&mut bank, &empty, true));
	assert_ne!(bank.samples(60).collect::<Vec<_>>(), frozen);
	for _ in 0..120 {
		step(&mut bank, &empty, true);
	}
	assert!(bank.retired.is_empty());
}
