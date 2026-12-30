mod support;
use engine_core::{
	collider::{
		ColliderData, ColliderInteraction, ColliderPart, CompoundData, HeightfieldData,
		StaticTriMeshData,
	},
	collision::{CollisionWorld, InteractionMatrix, QueryFilter},
	project::PhysicsLayers,
	scene_data::EntityData,
	world::RuntimeWorld,
};
use std::sync::Arc;
use support::{entity, key, scene};

const ORIGIN: [f32; 3] = [0.; 3];
const AHEAD: [f32; 3] = [0., 0., 8.];

fn cube(name: &str, z: f32, layers: u32, sensor: bool) -> EntityData {
	entity(name, [0., 0., z]).with_collider(Some(ColliderData::Box {
		half_extents: [0.5; 3],
		offset: ORIGIN,
		interaction: ColliderInteraction {
			layers,
			sensor,
			mask: 1,
		},
	}))
}

fn snapshot(objects: Vec<EntityData>) -> CollisionWorld {
	CollisionWorld::new(&RuntimeWorld::new(Arc::new(scene(objects))).unwrap()).unwrap()
}

#[test]
fn nearest_hit_respects_masks_exclusion_sensors_and_inclusive_world_range() {
	let world = snapshot(vec![
		cube("target", 6., 4, false),
		cube("self", 0., 1, false),
		cube("zone", 1., 2, true),
		cube("wall", 3., 2, false),
	]);
	let excluded = key("self");
	let mut filter = QueryFilter {
		exclude: Some(&excluded),
		..Default::default()
	};
	let ray = |f, range| world.raycast(ORIGIN, AHEAD, range, f).unwrap();
	assert!(ray(filter, 2.49).is_none());
	let hit = ray(filter, 2.5).unwrap();
	assert_eq!(hit.entity, key("wall"));
	assert_eq!(hit.distance, 2.5);
	assert_eq!(hit.position, [0., 0., 2.5]);
	assert_eq!(hit.normal, [0., 0., -1.]);
	filter.include_sensors = true;
	assert_eq!(ray(filter, 9.).unwrap().entity, key("zone"));
	filter.mask = 4;
	assert_eq!(ray(filter, 9.).unwrap().entity, key("target"));
	filter.layers = 2;
	assert!(ray(filter, 9.).is_none());
	assert!(world.sphere_clear(ORIGIN, AHEAD, 0.25, filter).unwrap());
}

#[test]
fn matrix_applies_to_rays_clearance_and_stationary_overlap() {
	let matrix = InteractionMatrix::compile(Some(&PhysicsLayers {
		layers: vec![],
		ignored_pairs: vec![[0, 1]],
	}))
	.unwrap();
	let runtime = RuntimeWorld::new(Arc::new(scene(vec![cube("wall", 0., 2, false)]))).unwrap();
	let world = CollisionWorld::with_matrix(&runtime, matrix).unwrap();
	let f = QueryFilter::default();
	assert!(world.raycast(ORIGIN, AHEAD, 8., f).unwrap().is_none());
	assert!(world.sphere_clear(ORIGIN, AHEAD, 0.2, f).unwrap());
	assert!(world.overlap_sphere(ORIGIN, 0.2, f).unwrap().is_empty());
}

#[test]
fn ties_and_initial_overlaps_are_stable_across_scene_order() {
	for (a, b) in [("a", "z"), ("z", "a")] {
		let world = snapshot(vec![cube(a, 0., 1, false), cube(b, 0., 1, false)]);
		let f = QueryFilter::default();
		let hit = world.raycast(ORIGIN, AHEAD, 8., f).unwrap().unwrap();
		assert_eq!(hit.entity, key("a"));
		assert_eq!(hit.distance, 0.);
		assert_eq!(
			world.overlap_sphere(ORIGIN, 0.1, f).unwrap(),
			[key("a"), key("z")]
		);
		assert!(!world.sphere_clear(ORIGIN, AHEAD, 0.1, f).unwrap());
		assert!(!world.sphere_clear(ORIGIN, ORIGIN, 0.1, f).unwrap());
	}
}

#[test]
fn query_uses_actual_shape_and_checks_motion_between_clear_endpoints() {
	let parts = [-1., 1.].map(|x| ColliderPart::Sphere {
		radius: 0.5,
		offset: [x, 0., 0.],
	});
	let obstacle = ColliderData::Compound(Box::new(CompoundData {
		offset: ORIGIN,
		parts: parts.into(),
		interaction: Default::default(),
	}));
	let world = snapshot(vec![
		entity("gap", [0., 0., 4.]).with_collider(Some(obstacle)),
	]);
	let f = QueryFilter::default();
	assert!(world.raycast(ORIGIN, AHEAD, 8., f).unwrap().is_none());
	assert!(world.sphere_clear(ORIGIN, AHEAD, 0.49, f).unwrap());
	assert!(!world.sphere_clear(ORIGIN, AHEAD, 0.51, f).unwrap());
	assert_eq!(
		world.overlap_sphere([0., 0., 4.], 0.51, f).unwrap(),
		[key("gap")]
	);
}

#[test]
fn terrain_is_one_sided_and_stationary_probes_use_the_slope_normal() {
	let ramp = HeightfieldData {
		columns: 2,
		rows: 2,
		cell_size: [2.; 2],
		heights: vec![0., 2., 0., 2.].into(),
		diagonals: Default::default(),
		offset: ORIGIN,
		max_walkable_slope_degrees: 45.,
		interaction: Default::default(),
	};
	let world = snapshot(vec![
		entity("hill", [-1., -1., -1.])
			.with_collider(Some(ColliderData::Heightfield(Box::new(ramp)))),
	]);
	let f = QueryFilter::default();
	let above = [0., 1., 0.];
	let below = [0., -1., 0.];
	let hit = world.raycast(above, below, 3., f).unwrap().unwrap();
	assert_eq!(hit.position, ORIGIN);
	assert!(hit.normal[1] > 0.70 && hit.normal[0] < -0.70);
	assert!(world.raycast(below, above, 3., f).unwrap().is_none());
	assert!(world.sphere_clear(above, above, 0.70, f).unwrap());
	assert!(!world.sphere_clear(above, above, 0.71, f).unwrap());
	assert!(world.sphere_clear(below, above, 0.20, f).unwrap());
}

#[test]
fn mesh_query_returns_triangle_surface_and_validates_arguments() {
	let mesh = StaticTriMeshData::new(
		vec![[-2., 0., -2.], [0., 0., 2.], [2., 0., -2.]],
		vec![0, 1, 2],
	)
	.unwrap();
	let floor = entity("floor", [0., -1., 0.])
		.with_collider(Some(ColliderData::StaticTriMesh(Box::new(mesh))));
	let world = snapshot(vec![floor]);
	let f = QueryFilter::default();
	let down = [0., -2., 0.];
	let hit = world.raycast(ORIGIN, down, 2., f).unwrap().unwrap();
	assert_eq!(hit.normal, [0., 1., 0.]);
	assert_eq!(hit.distance, 1.);
	assert!(!world.sphere_clear(ORIGIN, down, 0.25, f).unwrap());
	assert!(world.raycast(ORIGIN, ORIGIN, 2., f).is_err());
	assert!(world.raycast(ORIGIN, down, f32::NAN, f).is_err());
	assert!(world.raycast(ORIGIN, [f32::INFINITY; 3], 2., f).is_err());
	assert!(world.sphere_clear(ORIGIN, AHEAD, -1., f).is_err());
	assert!(world.overlap_sphere([f32::NAN; 3], 1., f).is_err());
}
