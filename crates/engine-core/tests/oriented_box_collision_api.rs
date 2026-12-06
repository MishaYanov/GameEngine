mod support;

use engine_core::{
	collision::{self, CollisionWorld, DebugShape, OrientedBoxSurface},
	scene_data::{ColliderData, EntityData},
	world::RuntimeWorld,
};
use glam::{Mat4, Quat, Vec3};
use std::{
	f32::consts::{FRAC_1_SQRT_2, FRAC_PI_4, FRAC_PI_6},
	sync::Arc,
};
use support::{close, entity, key, scene};

fn oriented_box(half_extents: [f32; 3]) -> ColliderData {
	ColliderData::OrientedBox {
		half_extents,
		offset: [0.0; 3],
		interaction: Default::default(),
	}
}

fn axis_box(name: &str, position: [f32; 3], half_extents: [f32; 3]) -> EntityData {
	entity(name, position).with_collider(Some(ColliderData::Box {
		half_extents,
		offset: [0.0; 3],
		interaction: Default::default(),
	}))
}

#[test]
fn rotated_box_leaves_its_aabb_corners_open_and_slides_along_the_wall() {
	let mut wall = entity("wall", [0.0; 3]).with_collider(Some(oriented_box([3.0, 1.0, 0.1])));
	wall.transform.rotation[1] = FRAC_PI_4;
	let actor = axis_box("actor", [3.0, 0.0, 1.6], [0.1; 3]);
	let mut world = RuntimeWorld::new(Arc::new(scene(vec![actor.clone(), wall.clone()]))).unwrap();
	let mut collision = CollisionWorld::new(&world).unwrap();
	let clear = collision
		.move_entity(&mut world, &key("actor"), [-2.1, 0.0, 0.0])
		.unwrap();
	assert!(clear.contacts.is_empty());
	close(clear.applied_delta[0], -2.1);
	let slide = collision
		.move_entity(&mut world, &key("actor"), [-4.0, 0.0, 0.0])
		.unwrap();
	assert_eq!(slide.blocked_by, Some(key("wall")));
	assert_eq!(slide.contacts.len(), 1);
	let normal = slide.contacts[0].normal;
	close(normal[0], -FRAC_1_SQRT_2);
	close(normal[1], 0.0);
	close(normal[2], -FRAC_1_SQRT_2);
	assert!(slide.applied_delta[0] < -3.0 && slide.applied_delta[2] > 0.7);
	assert!(collision.query_overlaps().unwrap().is_empty());

	let mut legacy_wall = axis_box("wall", [0.0; 3], [3.0, 1.0, 0.1]);
	legacy_wall.transform = wall.transform;
	let mut legacy = scene(vec![actor, legacy_wall]);
	collision::move_entity(&mut legacy, &key("actor"), [-2.1, 0.0, 0.0]).unwrap();
	assert!(legacy.entities[0].transform.position[0] > 2.0);
}

#[test]
fn sphere_sweep_uses_the_round_corner_and_reports_exact_first_contact() {
	let movement = |y, z| {
		let data = scene(vec![
			entity("actor", [3.0, y, z]).with_collider(Some(ColliderData::Sphere {
				radius: 0.5,
				offset: [0.0; 3],
				interaction: Default::default(),
			})),
			entity("box", [0.0; 3]).with_collider(Some(oriented_box([1.0; 3]))),
		]);
		let mut world = RuntimeWorld::new(Arc::new(data)).unwrap();
		let mut collision = CollisionWorld::new(&world).unwrap();
		collision
			.move_entity(&mut world, &key("actor"), [-6.0, 0.0, 0.0])
			.unwrap()
	};
	let clear = movement(1.4, 1.4);
	assert!(clear.contacts.is_empty());
	close(clear.applied_delta[0], -6.0);
	let hit = movement(1.3, 1.3);
	assert_eq!(hit.blocked_by, Some(key("box")));
	let contact = &hit.contacts[0];
	let x = (0.25_f64 - 2.0 * (f64::from(1.3_f32) - 1.0).powi(2)).sqrt();
	assert!((contact.fraction - (2.0 - x) / 6.0).abs() < 1.0e-6);
	close(contact.normal[0], (-2.0 * x) as f32);
	close(contact.normal[1], -0.6);
	close(contact.normal[2], -0.6);
}

#[test]
fn interaction_segments_cross_solid_geometry_only() {
	let mut wall = entity("wall", [0.0; 3]).with_collider(Some(oriented_box([3.0, 1.0, 0.1])));
	wall.transform.rotation[1] = FRAC_PI_4;
	let data = scene(vec![
		axis_box("actor", [3.0, 0.0, 1.6], [0.1; 3]),
		entity("clear", [0.9, 0.0, 1.6]),
		entity("blocked", [-3.0, 0.0, 1.6]),
		wall,
	]);
	let world = RuntimeWorld::new(Arc::new(data)).unwrap();
	let collision = CollisionWorld::new(&world).unwrap();
	assert!(collision.interaction_segment_clear(&world, &key("actor"), &key("clear")));
	assert!(!collision.interaction_segment_clear(&world, &key("actor"), &key("blocked")));
}

#[test]
fn debug_corners_and_serialization_preserve_rotation_offset_and_nonuniform_scale() {
	let collider = ColliderData::OrientedBox {
		half_extents: [2.0, 0.5, 0.4],
		offset: [0.5, 0.25, -0.25],
		interaction: Default::default(),
	};
	let json = serde_json::to_value(&collider).unwrap();
	assert_eq!(json["kind"], "oriented_box");
	assert!(json.get("interaction").is_none());
	assert_eq!(
		serde_json::from_value::<ColliderData>(json).unwrap(),
		collider
	);
	let matrix = Mat4::from_scale_rotation_translation(
		Vec3::new(-2.0, 3.0, 0.5),
		Quat::from_rotation_y(FRAC_PI_4),
		Vec3::new(4.0, 3.0, -2.0),
	);
	let DebugShape::OrientedBox {
		corners, min, max, ..
	} = collision::debug_shape(&key("rotated"), &collider, matrix).unwrap()
	else {
		panic!("Expected oriented debug geometry");
	};
	for (i, corner) in corners.into_iter().enumerate() {
		let half = [2.0, 0.5, 0.4];
		let offset = [0.5, 0.25, -0.25];
		let local = std::array::from_fn(|axis| {
			if i & (1 << axis) == 0 {
				offset[axis] - half[axis]
			} else {
				offset[axis] + half[axis]
			}
		});
		let expected = matrix.transform_point3(Vec3::from_array(local));
		for axis in 0..3 {
			close(corner[axis], expected[axis]);
			assert!((min[axis]..=max[axis]).contains(&corner[axis]));
		}
	}
	let mut sheared = matrix;
	sheared.y_axis += sheared.x_axis * 0.25;
	assert!(
		collision::debug_shape(&key("sheared"), &collider, sheared)
			.unwrap_err()
			.contains("sheared")
	);
}

#[test]
fn sample_uses_the_rotated_footprint_and_local_top_slope() {
	let collider = oriented_box([3.0, 0.1, 0.1]);
	let yawed = OrientedBoxSurface::new(&collider, Mat4::from_rotation_y(FRAC_PI_4)).unwrap();
	assert!(yawed.height_and_slope(1.5, 1.5).is_none());
	let (height, slope) = yawed.height_and_slope(1.5, -1.5).unwrap();
	close(height, 0.1);
	close(slope, 0.0);
	let tipped = OrientedBoxSurface::new(&collider, Mat4::from_rotation_z(FRAC_PI_6)).unwrap();
	let (height, slope) = tipped.height_and_slope(0.0, 0.0).unwrap();
	close(height, 0.1 / FRAC_PI_6.cos());
	assert!((slope - 30.0).abs() < 0.001);
}
