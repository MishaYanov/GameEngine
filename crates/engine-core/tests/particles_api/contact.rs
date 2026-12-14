use super::*;
use engine_core::{
	collider::{ColliderData, ColliderInteraction, HeightfieldData, StaticTriMeshData},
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

#[test]
fn edit_preview_reuses_collision_and_seed_without_mutating_scene() {
	let entity = rain(4., 2, false);
	let settings = entity.particle_emitter.as_ref().unwrap().settings.clone();
	let document = scene(vec![entity, roof(2.4), terrain()]);
	let session = EditorSession::new(document).unwrap();
	let mut preview = session.prepare_particle_preview(&key("rain"), &settings).unwrap();
	let scene_before = session.authored_document().to_json().unwrap();
	let mut play = simulator(session.authored_document().entities.clone());
	for _ in 0..24 {
		preview.step();
		play.tick(STEP).unwrap();
	}
	let visible: Vec<_> = preview.samples().collect();
	assert_eq!(visible, play.particles().collect::<Vec<_>>());
	assert_eq!(visible.len(), 4);
	assert!(visible.iter().all(|particle| particle.position[1] >= 2.5));

	preview.restart(&settings).unwrap();
	for _ in 0..24 {
		preview.step();
	}
	assert_eq!(preview.samples().collect::<Vec<_>>(), visible);
	assert_eq!(session.authored_document().to_json().unwrap(), scene_before);
	assert!(!session.is_playing());
}

#[test]
fn static_triangle_roof_suppresses_rain_inside_its_actual_footprint_and_keeps_a_gap() {
	// A triangle leaves its lower-right AABB corner open after a quarter turn.
	let mut mesh = StaticTriMeshData::new(
		vec![[0.0, 0.0, 0.0], [0.0, 0.0, 3.0], [3.0, 0.0, 0.0]], vec![0, 1, 2]
	).unwrap();
	mesh.interaction = surface(2);
	let mut roof = support::entity("roof", [0.0, 3.0, 0.0])
		.with_collider(Some(ColliderData::StaticTriMesh(Box::new(mesh))));
	roof.transform.rotation[1] = std::f32::consts::FRAC_PI_2;
	for (x, z, blocked) in [(0.7, -0.7, true), (2.5, -2.5, false)] {
		let mut below = rain(2., 2, true);
		below.transform.position = [x, 2.0, z];
		let mut sim = simulator(vec![below, roof.clone()]);
		for _ in 0..20 { sim.tick(STEP).unwrap(); }
		assert_eq!(sim.particles().count(), if blocked { 0 } else { 12 });

		let mut above = rain(4.25, 2, false);
		above.transform.position = [x, 4.25, z];
		let mut sim = simulator(vec![above, roof.clone()]);
		for _ in 0..20 { sim.tick(STEP).unwrap(); }
		assert_eq!(sim.particles().any(|drop| drop.position[1] < 3.0), !blocked);
	}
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
