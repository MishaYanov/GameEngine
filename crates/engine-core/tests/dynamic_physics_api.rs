use engine_core::{
	EntityKey, Transform,
	collider::ColliderInteraction,
	collision::InteractionMatrix,
	dynamic_physics::{
		DynamicPhysics, HingeDescriptor, HingeMotor, RigidBodyDescriptor, RigidBodyKind,
		RigidBodyPose, RigidBodySettings, RigidBodyState, RigidGeometry, RigidShape,
	},
	project::PhysicsLayers,
};
use glam::{Quat, Vec3};

const STEP: f32 = 1.0 / 60.0;

fn key(name: &str) -> EntityKey {
	EntityKey::new(name).unwrap()
}

fn pose(translation: [f32; 3]) -> RigidBodyPose {
	RigidBodyPose {
		translation,
		..RigidBodyPose::IDENTITY
	}
}

fn shape(geometry: RigidGeometry) -> RigidShape {
	RigidShape {
		pose: RigidBodyPose::IDENTITY,
		interaction: ColliderInteraction::default(),
		geometry,
	}
}

fn cuboid(half_extents: [f32; 3]) -> RigidShape {
	shape(RigidGeometry::Box { half_extents })
}

fn body(
	entity: &str,
	translation: [f32; 3],
	settings: RigidBodySettings,
	shapes: Vec<RigidShape>,
) -> RigidBodyDescriptor {
	RigidBodyDescriptor {
		entity: key(entity),
		pose: pose(translation),
		settings,
		shapes,
	}
}

fn fixed(friction: f32) -> RigidBodySettings {
	RigidBodySettings {
		body_type: RigidBodyKind::Fixed,
		friction,
		..RigidBodySettings::default()
	}
}

fn advance(world: &mut DynamicPhysics, steps: usize) {
	for _ in 0..steps {
		world.step(STEP).unwrap();
	}
}

fn sliding_crate(friction: f32) -> RigidBodyState {
	let mut world = DynamicPhysics::new([0.0, -9.81, 0.0]).unwrap();
	world
		.add_body(body(
			"stone-floor",
			[0.0, -0.25, 0.0],
			fixed(friction),
			vec![cuboid([50.0, 0.25, 10.0])],
		))
		.unwrap();
	assert!(!world.needs_step());
	world
		.add_body(body(
			"crate",
			[0.0, 2.0, 0.0],
			RigidBodySettings {
				friction,
				mass: 15.0,
				..RigidBodySettings::default()
			},
			vec![cuboid([0.5; 3])],
		))
		.unwrap();
	assert!(world.needs_step());
	advance(&mut world, 15);
	let falling = world.state(&key("crate")).unwrap();
	assert!(falling.pose.translation[1] < 1.9);
	assert!(falling.linear_velocity[1] < -2.0);
	advance(&mut world, 105);
	world
		.set_linear_velocity(&key("crate"), [4.0, 0.0, 0.0])
		.unwrap();
	advance(&mut world, 120);
	world.state(&key("crate")).unwrap()
}

#[test]
fn crate_falls_and_friction_stops_sliding() {
	let rough = sliding_crate(0.8);
	let smooth = sliding_crate(0.0);
	assert!((rough.pose.translation[1] - 0.5).abs() < 0.02, "{rough:?}");
	assert!(rough.linear_velocity[0].abs() < 0.05, "{rough:?}");
	assert!(rough.pose.translation[0] < 2.0, "{rough:?}");
	assert!(smooth.linear_velocity[0] > 3.9, "{smooth:?}");
	assert!(smooth.pose.translation[0] > 7.5, "{smooth:?}");
}

#[test]
fn convex_hull_and_compound_bodies_stack_on_static_triangle_mesh() {
	let mut world = DynamicPhysics::new([0.0, -9.81, 0.0]).unwrap();
	world
		.add_body(body(
			"floor",
			[0.0; 3],
			fixed(0.8),
			vec![shape(RigidGeometry::StaticTriMesh {
				vertices: vec![
					[-20.0, 0.0, -20.0],
					[20.0, 0.0, -20.0],
					[-20.0, 0.0, 20.0],
					[20.0, 0.0, 20.0],
				],
				triangles: vec![[0, 2, 1], [1, 2, 3]],
			})],
		))
		.unwrap();
	let mut other_half = cuboid([0.25, 0.5, 0.5]);
	other_half.pose = pose([0.5, 0.0, 0.0]);
	world
		.add_body(body(
			"compound-crate",
			[-0.25, 0.52, 0.0],
			RigidBodySettings::default(),
			vec![cuboid([0.25, 0.5, 0.5]), other_half],
		))
		.unwrap();
	let hull_vertices = [0.25, -0.25]
		.into_iter()
		.flat_map(|x| {
			[0.25, -0.25]
				.into_iter()
				.flat_map(move |y| [[x, y, 0.25], [x, y, -0.25]])
		})
		.collect();
	world
		.add_body(body(
			"hull-crate",
			[0.0, 3.0, 0.0],
			RigidBodySettings::default(),
			vec![shape(RigidGeometry::ConvexHull {
				vertices: hull_vertices,
			})],
		))
		.unwrap();
	advance(&mut world, 300);
	let upper = world.state(&key("hull-crate")).unwrap();
	assert!((upper.pose.translation[1] - 1.25).abs() < 0.05, "{upper:?}");
	assert!(upper.linear_velocity[1].abs() < 0.05, "{upper:?}");
	let lower = world.state(&key("compound-crate")).unwrap();
	assert!((lower.pose.translation[1] - 0.5).abs() < 0.03, "{lower:?}");
}

fn fast_body(
	continuous: bool,
	wall_type: RigidBodyKind,
	matrix: InteractionMatrix,
	sensor: bool,
) -> f32 {
	let mut world = DynamicPhysics::with_interaction_matrix([0.0; 3], matrix).unwrap();
	let mut wall = cuboid([0.025, 10.0, 10.0]);
	wall.interaction.layers = 1 << 1;
	wall.interaction.sensor = sensor;
	world
		.add_body(body(
			"wall",
			[0.0; 3],
			RigidBodySettings {
				body_type: wall_type,
				..RigidBodySettings::default()
			},
			vec![wall],
		))
		.unwrap();
	world
		.add_body(body(
			"fast-body",
			[-5.0, 0.0, 0.0],
			RigidBodySettings {
				initial_linear_velocity: [600.0, 0.0, 0.0],
				continuous_collision: continuous,
				..RigidBodySettings::default()
			},
			vec![shape(RigidGeometry::Sphere { radius: 0.1 })],
		))
		.unwrap();
	advance(&mut world, 12);
	world.state(&key("fast-body")).unwrap().pose.translation[0]
}

#[test]
fn continuous_collision_stops_fast_motion_against_a_thin_wall() {
	let fixed = fast_body(
		false,
		RigidBodyKind::Fixed,
		InteractionMatrix::ALLOW_ALL,
		false,
	);
	let discrete = fast_body(
		false,
		RigidBodyKind::Kinematic,
		InteractionMatrix::ALLOW_ALL,
		false,
	);
	let continuous = fast_body(
		true,
		RigidBodyKind::Kinematic,
		InteractionMatrix::ALLOW_ALL,
		false,
	);
	assert!((-0.3..=-0.06).contains(&fixed), "{fixed}");
	assert!(discrete > 5.0, "{discrete}");
	assert!((-0.3..=-0.06).contains(&continuous), "{continuous}");
}

#[test]
fn sensors_and_project_layer_filters_do_not_block_continuous_motion() {
	let policy = PhysicsLayers {
		ignored_pairs: vec![[0, 1]],
		..PhysicsLayers::default()
	};
	let ignores_wall = InteractionMatrix::compile(Some(&policy)).unwrap();
	assert!(fast_body(true, RigidBodyKind::Fixed, ignores_wall, false) > 5.0);
	assert!(
		fast_body(
			true,
			RigidBodyKind::Fixed,
			InteractionMatrix::ALLOW_ALL,
			true
		) > 5.0
	);
}

#[test]
fn motorized_hinge_rotates_door_and_preserves_pivot() {
	let mut world = DynamicPhysics::new([0.0, -9.81, 0.0]).unwrap();
	world
		.add_body(body("frame", [0.0; 3], fixed(0.6), vec![]))
		.unwrap();
	world
		.add_body(body(
			"door",
			[1.0, 0.0, 0.0],
			RigidBodySettings {
				mass: 20.0,
				..RigidBodySettings::default()
			},
			vec![cuboid([1.0, 1.0, 0.075])],
		))
		.unwrap();
	let door = key("door");
	let frame = key("frame");
	let mut hinge = HingeDescriptor {
		body1: frame.clone(),
		body2: door.clone(),
		local_anchor1: [0.0; 3],
		local_anchor2: [-1.0, 0.0, 0.0],
		local_axis: [0.0, 1.0, 0.0],
		limits: Some([0.0, 1.2]),
		motor: Some(HingeMotor {
			target_angle: 0.9,
			stiffness: 100.0,
			damping: 20.0,
			max_force: 1_000.0,
		}),
	};
	hinge.local_anchor2[1] = 0.5;
	assert!(world.add_hinge(hinge.clone()).is_err());
	hinge.local_anchor2[1] = 0.0;
	world.add_hinge(hinge).unwrap();
	advance(&mut world, 300);
	let state = world.state(&door).unwrap();
	let rotation = Quat::from_array(state.pose.rotation);
	let center = Vec3::from_array(state.pose.translation);
	assert!(
		(center + rotation * Vec3::NEG_X).length() < 0.03,
		"{state:?}"
	);
	assert!(center.x < 0.8 && center.z < -0.6, "{state:?}");
	assert!(
		(rotation.angle_between(Quat::IDENTITY) - 0.9).abs() < 0.05,
		"{state:?}"
	);
	assert!(world.remove_hinge(&frame, &door));
	assert!(!world.remove_hinge(&door, &frame));
}

#[test]
fn a_fork_continues_live_contacts_identically_and_can_diverge_independently() {
	let mut world = DynamicPhysics::new([0.0, -9.81, 0.0]).unwrap();
	world
		.add_body(body(
			"floor",
			[0.0, -0.5, 0.0],
			fixed(0.4),
			vec![cuboid([10.0, 0.5, 10.0])],
		))
		.unwrap();
	world
		.add_body(body(
			"crate",
			[0.0, 0.6, 0.0],
			RigidBodySettings {
				initial_linear_velocity: [5.0, 0.0, 0.0],
				..RigidBodySettings::default()
			},
			vec![cuboid([0.5; 3])],
		))
		.unwrap();
	advance(&mut world, 20);
	let crate_entity = key("crate");
	let mut snapshot = world.clone();
	for _ in 0..60 {
		advance(&mut world, 1);
		advance(&mut snapshot, 1);
		assert_eq!(world.state(&crate_entity), snapshot.state(&crate_entity));
	}
	snapshot
		.apply_impulse(&crate_entity, [0.0, 4.0, 0.0])
		.unwrap();
	advance(&mut snapshot, 5);
	assert_ne!(world.state(&crate_entity), snapshot.state(&crate_entity));
}

#[test]
fn invalid_inputs_leave_existing_world_state_unchanged() {
	let mut world = DynamicPhysics::new([0.0, -9.81, 0.0]).unwrap();
	let entity = key("crate");
	let valid = body(
		"crate",
		[0.0; 3],
		RigidBodySettings::default(),
		vec![cuboid([0.5; 3])],
	);
	let mut invalid = valid.clone();
	invalid
		.shapes
		.push(shape(RigidGeometry::Sphere { radius: f32::NAN }));
	assert!(world.add_body(invalid).is_err());
	assert!(world.state(&entity).is_none());
	world.add_body(valid.clone()).unwrap();
	let before = world.state(&entity);
	assert!(world.add_body(valid).is_err());
	assert!(world.step(f32::NAN).is_err());
	assert!(world.step(1.1).is_err());
	assert!(
		world
			.set_linear_velocity(&entity, [f32::INFINITY; 3])
			.is_err()
	);
	assert_eq!(before, world.state(&entity));
	assert!(world.remove_body(&entity));
	assert!(!world.remove_body(&entity));
	assert!(!world.needs_step());
}

#[test]
fn kinematic_path_uses_fixed_substeps_and_preserves_authored_scale() {
	let entity = key("lift");
	let mut world = DynamicPhysics::new([0.0, -9.81, 0.0]).unwrap();
	world
		.add_body(body(
			"lift",
			[0.0; 3],
			RigidBodySettings {
				body_type: RigidBodyKind::Kinematic,
				..RigidBodySettings::default()
			},
			vec![cuboid([1.0, 0.1, 1.0])],
		))
		.unwrap();
	let transform = Transform {
		position: [0.0, 1.5, 0.0],
		rotation: [0.0, 0.4, 0.0],
		scale: [2.0, 3.0, 4.0],
	};
	assert!(!world.needs_step());
	world
		.set_kinematic_pose(&entity, RigidBodyPose::from_transform(&transform))
		.unwrap();
	assert!(world.needs_step());
	world.step(0.25).unwrap();
	assert!(!world.needs_step());
	let state = world.state(&entity).unwrap();
	let mut resolved = Transform {
		scale: transform.scale,
		..Transform::default()
	};
	state.pose.write_transform(&mut resolved);
	assert!((resolved.position[1] - 1.5).abs() < 0.001);
	assert!((resolved.rotation[1] - 0.4).abs() < 0.001);
	assert_eq!(resolved.scale, transform.scale);
	advance(&mut world, 1);
	assert_eq!(world.state(&entity).unwrap().pose, state.pose);
}
