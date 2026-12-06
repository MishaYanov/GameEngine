mod support;

use engine_core::{
	collider::{ColliderData, ColliderInteraction, ColliderPart, CompoundData, MAX_COMPOUND_PARTS},
	collision::{self, CollisionWorld, DebugShape},
	scene_data::EntityData,
	world::RuntimeWorld,
};
use glam::Mat4;
use std::sync::Arc;
use support::{close, entity, key, scene};

fn part(half_extents: [f32; 3], offset: [f32; 3]) -> ColliderPart {
	ColliderPart::OrientedBox {
		half_extents,
		offset,
		rotation: [0.0; 3],
	}
}

fn arch() -> CompoundData {
	CompoundData {
		offset: [0.25, 0.0, 0.0],
		parts: vec![
			part([0.25, 1.1, 0.4], [-1.25, 0.0, 0.0]),
			part([0.25, 1.1, 0.4], [1.25, 0.0, 0.0]),
			part([1.5, 0.3, 0.4], [0.0, 2.3, 0.0]),
			ColliderPart::Sphere {
				radius: 0.4,
				offset: [0.0, 2.7, 0.0],
			},
		],
		interaction: ColliderInteraction::default(),
	}
}

fn actor(position: [f32; 3]) -> EntityData {
	entity("actor", position).with_collider(Some(ColliderData::Box {
		half_extents: [0.2; 3],
		offset: [0.0; 3],
		interaction: Default::default(),
	}))
}

fn arch_entity() -> EntityData {
	entity("arch", [0.0; 3]).with_collider(Some(ColliderData::Compound(Box::new(arch()))))
}

#[test]
fn arch_gap_is_traversable_and_stone_jamb_stops_motion() {
	let probe = |x| {
		let data = scene(vec![actor([x, 0.0, -3.0]), arch_entity()]);
		let mut world = RuntimeWorld::new(Arc::new(data)).unwrap();
		let mut collision = CollisionWorld::new(&world).unwrap();
		collision
			.move_entity(&mut world, &key("actor"), [0.0, 0.0, 6.0])
			.unwrap()
	};
	let open = probe(0.25);
	assert!(open.contacts.is_empty());
	close(open.applied_delta[2], 6.0);
	let closed = probe(1.5);
	assert_eq!(closed.blocked_by, Some(key("arch")));
	assert_eq!(closed.contacts[0].normal, [0.0, 0.0, 1.0]);
	assert!((closed.contacts[0].fraction - 0.4).abs() < 1.0e-6);

	let mut world = RuntimeWorld::new(Arc::new(scene(vec![
		actor([0.25, 0.0, 3.0]),
		arch_entity(),
	])))
	.unwrap();
	let mut collision = CollisionWorld::new(&world).unwrap();
	let moving_arch = collision
		.move_entity(&mut world, &key("arch"), [0.0, 0.0, 6.0])
		.unwrap();
	assert!(moving_arch.contacts.is_empty());
	close(moving_arch.applied_delta[2], 6.0);
}

#[test]
fn overlap_sensor_and_budget_apply_to_real_parts() {
	let mut sensor = arch();
	sensor.interaction.sensor = true;
	let sensor =
		entity("arch", [0.0; 3]).with_collider(Some(ColliderData::Compound(Box::new(sensor))));
	let hole = scene(vec![actor([0.25, 0.0, 0.0]), sensor.clone()]);
	assert!(collision::query_overlaps(&hole).unwrap().is_empty());
	let stone = scene(vec![actor([1.5, 0.0, 0.0]), sensor]);
	let world = RuntimeWorld::new(Arc::new(stone)).unwrap();
	let mut collision = CollisionWorld::new(&world).unwrap();
	assert!(collision.query_sensor_overlaps_with_budget(&mut 2).is_err());
	let contacts = collision
		.query_sensor_overlaps_with_budget(&mut 10)
		.unwrap();
	assert_eq!(contacts.len(), 1);
	assert!(contacts[0].sensor);

	let data = scene(vec![actor([1.5, 0.0, -3.0]), arch_entity()]);
	let mut world = RuntimeWorld::new(Arc::new(data.clone())).unwrap();
	let mut collision = CollisionWorld::new(&world).unwrap();
	let mut budget = 3;
	assert!(
		collision
			.move_entity_with_budget(&mut world, &key("actor"), [0.0, 0.0, 6.0], &mut budget)
			.is_err()
	);
	assert_eq!(budget, 0);
	assert_eq!(world.data(), &data);
}

#[test]
fn roundtrip_retains_offsets_and_debug_parts_and_rejects_invalid_part_lists() {
	let mut source = arch();
	source.interaction = ColliderInteraction {
		sensor: true,
		layers: 4,
		mask: 7,
	};
	let mut collider = ColliderData::Compound(Box::new(source.clone()));
	let json = serde_json::to_value(&collider).unwrap();
	assert_eq!(json["kind"], "compound");
	assert_eq!(json["parts"][0]["kind"], "oriented_box");
	assert_eq!(json["interaction"]["layers"], 4);
	assert_eq!(
		serde_json::from_value::<ColliderData>(json.clone()).unwrap(),
		collider
	);
	let DebugShape::Compound {
		parts, min, max, ..
	} = collision::debug_shape(&key("arch"), &collider, Mat4::IDENTITY).unwrap()
	else {
		panic!("Expected compound debug geometry");
	};
	assert_eq!(parts.len(), 4);
	assert!(matches!(&parts[0], DebugShape::OrientedBox { .. }));
	assert!(matches!(&parts[3], DebugShape::Sphere { center, .. } if center[0] == 0.25));
	assert_eq!(source.local_bounds().unwrap().min(), min);
	assert_eq!(source.local_bounds().unwrap().max(), max);

	let mut oversized = json.clone();
	oversized["parts"] =
		serde_json::Value::Array(vec![json["parts"][0].clone(); MAX_COMPOUND_PARTS + 1]);
	assert!(serde_json::from_value::<ColliderData>(oversized).is_err());
	let mut nested = json.clone();
	nested["parts"] = serde_json::json!([json.clone()]);
	assert!(serde_json::from_value::<ColliderData>(nested).is_err());
	let mut part_layer = json;
	part_layer["parts"][0]["interaction"] = serde_json::json!({"layers": 4});
	assert!(serde_json::from_value::<ColliderData>(part_layer).is_err());
	let ColliderData::Compound(data) = &mut collider else {
		unreachable!()
	};
	data.parts.clear();
	assert!(collider.validate().is_err());
}

#[test]
fn inherited_nonuniform_scale_is_allowed_until_a_part_transform_introduces_shear() {
	let mut parent = entity("parent", [0.0; 3]);
	parent.transform.scale = [2.0, 1.0, 1.0];
	let mut child = arch_entity();
	child.parent = Some(key("parent"));
	let aligned = RuntimeWorld::new(Arc::new(scene(vec![parent.clone(), child.clone()]))).unwrap();
	assert!(CollisionWorld::new(&aligned).is_ok());
	let Some(ColliderData::Compound(compound)) = &mut child.collider else {
		unreachable!()
	};
	let ColliderPart::OrientedBox { rotation, .. } = &mut compound.parts[0] else {
		unreachable!()
	};
	rotation[1] = std::f32::consts::FRAC_PI_4;
	let sheared = RuntimeWorld::new(Arc::new(scene(vec![parent, child]))).unwrap();
	let error = CollisionWorld::new(&sheared)
		.err()
		.expect("Sheared part must be rejected");
	assert!(
		error.contains("Compound part 1") && error.contains("sheared"),
		"{error}"
	);
}
