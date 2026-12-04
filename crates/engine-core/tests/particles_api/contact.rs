use super::*;
use engine_core::{
	collider::{ColliderData, ColliderInteraction, HeightfieldData},
	components::ParticleCollisionSettings,
};

fn rain(y: f32, mask: u32, sky: bool) -> EntityData {
	emitter(
		"rain",
		[0., y, 0.],
		ParticleEmitterSettings {
			pool_capacity: Some(12),
			collision: Some(ParticleCollisionSettings {
				layers: 8,
				mask,
				require_open_sky: sky,
			}),
			emission_direction: ParticleEmissionDirection::Down,
			simulation_space: Some(ParticleSimulationSpace::World),
			rate_per_second: 60.,
			lifetime_seconds: 2.,
			speed: 30.,
			gravity: 0.,
			spread_degrees: 0.,
			..Default::default()
		},
	)
}
fn surface(layers: u32) -> ColliderInteraction {
	ColliderInteraction {
		layers,
		mask: 8,
		sensor: false,
	}
}
fn roof(y: f32) -> EntityData {
	support::entity("roof", [0., y, 0.]).with_collider(Some(ColliderData::Box {
		half_extents: [2., 0.01, 2.],
		offset: [0.; 3],
		interaction: surface(2),
	}))
}
fn terrain() -> EntityData {
	support::entity("ground", [-2., 0., -2.]).with_collider(Some(ColliderData::Heightfield(
		Box::new(HeightfieldData {
			columns: 2,
			rows: 2,
			heights: vec![0., 2., 0., 2.].into(),
			diagonals: Default::default(),
			cell_size: [4., 4.],
			offset: [0.; 3],
			max_walkable_slope_degrees: 45.,
			interaction: surface(4),
		}),
	)))
}
#[test]
fn rain_hits_the_first_accepted_surface_and_keeps_reusing_the_pool() {
	for (mask, lowest, count) in [(2, 2.5, 4), (4, 1., 6), (0, -100., 12)] {
		let mut s = simulator(vec![rain(4., mask, false), roof(2.4), terrain()]);
		for _ in 0..180 {
			s.tick(STEP).unwrap();
		}
		let samples: Vec<_> = s.particles().collect();
		assert_eq!(samples.len(), count);
		assert!(samples.iter().all(|p| p.position[1] >= lowest));
		if mask != 0 {
			assert_eq!(samples.last().unwrap().position[1], 4.);
		} else {
			assert!(samples.iter().any(|p| p.position[1] < 0.));
		}
	}
}
#[test]
fn rain_does_not_spawn_under_a_roof_even_when_it_could_never_reach_it() {
	let entities = vec![rain(2., 2, true), roof(8.)];
	let mut s = simulator(entities);
	for _ in 0..40 {
		s.tick(STEP).unwrap();
	}
	assert_eq!(s.particles().count(), 0);
	let mut ignored = simulator(vec![rain(2., 4, true), roof(8.)]);
	for _ in 0..40 {
		ignored.tick(STEP).unwrap();
	}
	assert_eq!(ignored.particles().count(), 12);
}

struct MovingCover;
impl GameModuleFactory for MovingCover {
	fn create(&self, _: &ProjectData, _: &SceneId) -> Result<Box<dyn GameModule>, String> {
		Ok(Box::new(Self))
	}
}
impl GameModule for MovingCover {
	fn needs_tick(&self, _: &InputFrame) -> bool {
		true
	}
	fn plan(
		&self,
		world: &RuntimeWorld,
		_: &InputFrame,
		_: f32,
		out: &mut ActionWriter<'_>,
	) -> Result<(), String> {
		let roof = &world.data().entities[world.entity_index(&key("roof")).unwrap()];
		let mut transform = roof.transform.clone();
		transform.position[0] = if transform.position[0] == 0. { 32. } else { 0. };
		out.push(SimulationAction::SetTransform {
			entity: roof.key.clone(),
			transform,
		})
	}
}
#[test]
fn moving_roof_updates_weather_queries_on_the_same_fixed_step() {
	let data = scene(vec![rain(2., 2, true), roof(8.)]);
	let project = ProjectData::for_scene("Moving cover", "scenes/main.json", &data).unwrap();
	let mut s = SimulationSession::with_factory(project, Arc::new(data), &MovingCover).unwrap();
	for expected in [1, 1, 2, 2, 3, 3] {
		s.tick(STEP).unwrap();
		assert_eq!(s.particles().count(), expected);
	}
}

#[test]
fn project_matrix_can_disable_rain_collisions_despite_accepted_raw_masks() {
	let data = scene(vec![rain(2., 2, true), roof(8.)]);
	let mut project = ProjectData::for_scene("Layers", "scenes/main.json", &data).unwrap();
	project.physics_layers = Some(engine_core::project::PhysicsLayers {
		layers: vec![],
		ignored_pairs: vec![[1, 3]],
	});
	let mut s = SimulationSession::new(project, Arc::new(data)).unwrap();
	s.tick(STEP).unwrap();
	assert_eq!(s.particles().count(), 1);
}
