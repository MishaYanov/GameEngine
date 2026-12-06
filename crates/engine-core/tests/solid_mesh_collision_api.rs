mod support;

use engine_core::{
	Key, SceneData,
	character_controller::{CharacterControllerComponent, CharacterControllerSettings},
	collider::{ColliderData, ConvexHullData, StaticTriMeshData},
	collision::{CollisionWorld, DebugShape, debug_shapes, query_overlaps},
	components::ComponentId,
	input::{GameInputBinding, InputProfile},
	project::ProjectData,
	simulation_session::SimulationSession,
	world::RuntimeWorld,
};
use std::sync::Arc;
use support::{entity, key, scene};

fn prism_points() -> Vec<[f32; 3]> {
	[-1.0, 1.0]
		.into_iter()
		.flat_map(|y| [[0.0, y, 0.0], [4.0, y, 0.0], [0.0, y, 4.0]])
		.collect()
}

fn floor(height: f32) -> StaticTriMeshData {
	StaticTriMeshData::new(
		vec![
			[-5.0, height, -5.0],
			[-5.0, height, 5.0],
			[5.0, height, -5.0],
			[5.0, height, 5.0],
		],
		vec![0, 1, 2, 1, 3, 2],
	)
	.unwrap()
}

fn box_collider(half_extents: [f32; 3]) -> ColliderData {
	ColliderData::Box {
		half_extents,
		offset: [0.0; 3],
		interaction: Default::default(),
	}
}

#[test]
fn convex_hull_sweep_preserves_air_inside_its_axis_aligned_bounds() {
	let mut points = prism_points();
	points.extend([[1.0, 0.0, 1.0], [0.0; 3]]);
	let collider = ConvexHullData::new(points).unwrap();
	assert_eq!(collider.vertices.len(), 6);
	let actor = entity("actor", [3.0, 0.0, 3.0]).with_collider(Some(box_collider([0.1; 3])));
	let hull =
		entity("hull", [0.0; 3]).with_collider(Some(ColliderData::ConvexHull(Box::new(collider))));
	let doc = scene(vec![actor, hull]);
	assert!(query_overlaps(&doc).unwrap().is_empty());
	let mut world = RuntimeWorld::new(Arc::new(doc)).unwrap();
	let mut collisions = CollisionWorld::new(&world).unwrap();
	let clear = collisions
		.move_entity(&mut world, &key("actor"), [-1.2, 0.0, 0.0])
		.unwrap();
	assert!(clear.contacts.is_empty());
	let caught = collisions
		.move_entity(&mut world, &key("actor"), [-4.0, 0.0, 0.0])
		.unwrap();
	assert_eq!(caught.blocked_by, Some(key("hull")));
	assert!(caught.contacts[0].normal[0] < -0.65 && caught.contacts[0].normal[2] < -0.65);
	assert!(collisions.query_overlaps().unwrap().is_empty());
}

#[test]
fn indexed_static_mesh_keeps_the_door_open_and_blocks_thin_walls_from_either_side() {
	let panel = |left, right| {
		[
			[left, 0.0, 0.0],
			[left, 3.0, 0.0],
			[right, 0.0, 0.0],
			[right, 3.0, 0.0],
		]
	};
	let points = panel(-4., -0.8).into_iter().chain(panel(0.8, 4.)).collect();
	let mesh = StaticTriMeshData::new(points, vec![0, 1, 2, 1, 3, 2, 4, 5, 6, 5, 7, 6]).unwrap();
	for (x, start, delta, blocked) in [
		(0.0, -4.0, 8.0, false),
		(2.0, -4.0, 8.0, true),
		(2.0, 4.0, -8.0, true),
	] {
		let actor = entity("actor", [x, 1.0, start]).with_collider(Some(box_collider([0.25; 3])));
		let shell = entity("wall", [0.0; 3])
			.with_collider(Some(ColliderData::StaticTriMesh(Box::new(mesh.clone()))));
		let mut world = RuntimeWorld::new(Arc::new(scene(vec![actor, shell]))).unwrap();
		let mut collisions = CollisionWorld::new(&world).unwrap();
		let motion = collisions
			.move_entity(&mut world, &key("actor"), [0.0, 0.0, delta])
			.unwrap();
		assert_eq!(motion.blocked_by.is_some(), blocked, "{motion:?}");
		if blocked {
			assert!((motion.contacts[0].fraction - 3.75 / 8.0).abs() < 1.0e-5);
			assert!(motion.contacts[0].normal[2] * delta.signum() > 0.99);
		}
		assert!(
			collisions
				.move_entity(&mut world, &key("wall"), [0.0, 0.0, 1.0])
				.is_err()
		);
	}
}

#[test]
fn baked_shapes_roundtrip_and_emit_actual_bounded_outline_geometry() {
	assert!(
		ConvexHullData::new(vec![[0., 0., 0.], [0., 0., 1.], [1., 0., 1.], [1., 0., 0.]]).is_err()
	);
	assert!(
		StaticTriMeshData::new(
			vec![[0., 0., 0.], [0., 0., 1.], [1., 0., 1.]],
			vec![0, 1, 4]
		)
		.is_err()
	);
	assert!(
		StaticTriMeshData::new(
			vec![[0., 0., 0.], [0., 0., 1.], [0., 0., 2.]],
			vec![0, 1, 2]
		)
		.is_err()
	);
	let mut hull = entity("hull", [2., 0., 0.]).with_collider(Some(ColliderData::ConvexHull(
		Box::new(ConvexHullData::new(prism_points()).unwrap()),
	)));
	hull.transform.rotation[1] = std::f32::consts::FRAC_PI_4;
	let ground = entity("floor", [0.; 3])
		.with_collider(Some(ColliderData::StaticTriMesh(Box::new(floor(-1.)))));
	let scene = scene(vec![hull, ground]);
	let reopened = SceneData::from_json(&scene.to_json().unwrap()).unwrap();
	assert_eq!(reopened.entities[0].collider, scene.entities[0].collider);
	assert_eq!(reopened.entities[1].collider, scene.entities[1].collider);
	match debug_shapes(&reopened).unwrap().as_slice() {
		[
			DebugShape::ConvexHull { edges: hull, .. },
			DebugShape::StaticTriMesh { edges: mesh, .. },
		] => {
			assert_eq!(hull.len(), 9);
			assert_eq!(mesh.len(), 5);
			assert!(mesh.iter().flatten().all(|point| point[1] == -1.0));
		}
		other => panic!("Unexpected debug outlines: {other:?}"),
	}
}

#[test]
fn character_stays_grounded_across_triangle_seams_and_climbs_a_supported_grade() {
	let position = walk_mesh_ramp(4.0);
	assert!(position[0] > 3.0 && position[1] > 2.0, "{position:?}");
}

#[test]
fn character_does_not_climb_a_mesh_grade_over_45_degrees() {
	let position = walk_mesh_ramp(12.0);
	assert!(position[0] < 0.1 && position[1] < 1.05, "{position:?}");
}

fn walk_mesh_ramp(rise: f32) -> [f32; 3] {
	let mut actor =
		entity("actor", [-2.0, 0.901, 0.0]).with_collider(Some(box_collider([0.25, 0.9, 0.25])));
	actor.character_controller = Some(CharacterControllerComponent {
		id: ComponentId::new("character").unwrap(),
		enabled: true,
		settings: CharacterControllerSettings::default(),
	});
	let ground = StaticTriMeshData::new(
		vec![
			[-8., 0., -3.],
			[-8., 0., 3.],
			[0., 0., -3.],
			[0., 0., 3.],
			[8., rise, -3.],
			[8., rise, 3.],
		],
		vec![0, 1, 2, 1, 3, 2, 2, 3, 4, 3, 5, 4],
	)
	.unwrap();
	let ground = entity("ground", [0.; 3])
		.with_collider(Some(ColliderData::StaticTriMesh(Box::new(ground))));
	let authored = Arc::new(scene(vec![actor, ground]));
	let mut project = ProjectData::for_scene("Mesh ramp", "scenes/main.json", &authored).unwrap();
	project.input_profile = Some(InputProfile {
		actions: vec![GameInputBinding {
			id: "jump".into(),
			key: Key::Space,
			animation_parameter: None,
		}],
		..Default::default()
	});
	let mut session = SimulationSession::new(project, Arc::clone(&authored)).unwrap();
	let actor = key("actor");
	for tick in 0..110 {
		session
			.set_character_input(&actor, [1.0, 0.0], false)
			.unwrap();
		session
			.tick(1.0 / 60.0)
			.unwrap_or_else(|error| panic!("Tick {tick}: {error}"));
		if rise <= 8.0 {
			assert!(
				session
					.character_motion()
					.iter()
					.any(|state| state.grounded),
				"Lost ground at tick {tick}"
			);
		}
	}
	assert_eq!(authored.entities[0].transform.position, [-2.0, 0.901, 0.0]);
	session.world().data().entities[0].transform.position
}
