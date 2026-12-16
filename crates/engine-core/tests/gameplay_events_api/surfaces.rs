use super::*;
use engine_core::{
	dynamic_physics::{RigidBodyKind, RigidBodySettings},
	npc_navigation::{
		NAVIGATION_SCHEMA_VERSION, NavigationAgent, NavigationBake, SceneNavigation, WalkableCell,
	},
	rigid_body_scene::{ScenePhysics, SceneRigidBody},
	scene_data::ColliderData,
	simulation_session::GameplayContext,
};

fn resize(height: f32) -> MachineAction {
	MachineAction::SetSurfaceHeight {
		entity: key("floor"),
		height,
	}
}

fn floor_navigation(max_x: f32) -> SceneNavigation {
	SceneNavigation::new(NavigationBake {
		schema_version: NAVIGATION_SCHEMA_VERSION,
		cells: vec![WalkableCell {
			id: key("top"),
			min: [-2.; 2],
			max: [max_x, 2.],
			floor_y: 1.,
			ceiling_y: 5.,
			surface: None,
		}],
		gates: vec![],
		followers: vec![],
	})
	.unwrap()
}

fn surface(height: f32) -> SceneData {
	// The mesh origin is offset from the box center. The base starts at zero.
	let mut floor = entity("floor", [0., 0.25, 0.]);
	floor.collider = Some(ColliderData::Box {
		half_extents: [2., 0.5, 2.],
		offset: [0., 0.25, 0.],
		interaction: Default::default(),
	});
	floor
		.native_behaviors
		.push(machine("resize", vec![resize(height)]));
	let mut walker = entity("walker", [0., 3., 0.]);
	walker.collider = Some(ColliderData::Box {
		half_extents: [0.2, 0.5, 0.2],
		offset: [0.; 3],
		interaction: Default::default(),
	});
	let mut data = scene(vec![floor, walker, entity("marker", [0., 1.5, 0.])]);
	data.navigation = Some(floor_navigation(2.));
	data
}

fn floor_at(run: &SimulationSession, y: f32) -> bool {
	let agent = NavigationAgent {
		radius: 0.2,
		height: 1.,
		max_step: 0.25,
		max_snap_distance: 0.01,
	};
	run.find_navigation_path([-0.75, y, 0.], [0.75, y, 0.], agent)
		.unwrap()
		.is_some_and(|path| path.waypoints.iter().all(|point| point[1] == y))
}

struct Walk;

impl GameModuleFactory for Walk {
	fn create(&self, _: &ProjectData, _: &SceneId) -> Result<Box<dyn GameModule>, String> {
		Ok(Box::new(Self))
	}
}

impl GameModule for Walk {
	fn needs_tick(&self, _: &InputFrame) -> bool {
		true
	}

	fn plan_with_progress(
		&self,
		context: GameplayContext<'_>,
		output: &mut ActionWriter<'_>,
	) -> Result<(), String> {
		let clear = context.collisions.interaction_segment_clear(
			context.world,
			&key("walker"),
			&key("marker"),
		);
		assert_eq!(
			clear,
			context.world.data().entities[0].transform.scale[1] == 1.
		);
		self.plan(context.world, context.input, context.step_seconds, output)
	}

	fn plan(
		&self,
		world: &RuntimeWorld,
		_: &InputFrame,
		_: f32,
		output: &mut ActionWriter<'_>,
	) -> Result<(), String> {
		if world.data().entities[0].transform.scale[1] == 2. {
			output.push(SimulationAction::Move {
				entity: key("walker"),
				world_delta: [0.5, -4., 0.],
			})?;
		}
		Ok(())
	}
}

#[test]
fn raising_an_offset_solid_keeps_its_base_and_moves_render_collision_and_navigation_together() {
	let data = surface(2.);
	assert_eq!(
		serde_json::to_value(resize(2.)).unwrap(),
		serde_json::json!({"kind":"set_surface_height","entity":"floor","height":2.0})
	);
	let authored = Arc::new(SceneData::from_json(&data.to_json().unwrap()).unwrap());
	let project = ProjectData::for_scene("Height", "main.json", &authored).unwrap();
	let dt = 1. / f64::from(project.fixed_hz);
	let mut run = SimulationSession::with_factory(project, authored.clone(), &Walk).unwrap();
	assert!(floor_at(&run, 1.));
	let changed = run.tick(dt).unwrap().changes;
	assert!(changed.navigation_changed);
	assert!(changed.changed_entities.contains(&key("floor")));
	let matrix = run.world().world_matrices()[0];
	assert_eq!(matrix.transform_point3(glam::Vec3::Y * -0.25).y, 0.);
	assert_eq!(matrix.transform_point3(glam::Vec3::Y * 0.75).y, 2.);
	assert!(floor_at(&run, 2.));
	assert!(!floor_at(&run, 1.));
	step(&mut run);
	let position = run.world().data().entities[1].transform.position;
	assert!((position[1] - 2.5).abs() < 0.002, "{position:?}");
	assert!(position[0] > 0.45);
	assert_eq!(
		authored.navigation.as_ref().unwrap().source().cells[0].floor_y,
		1.
	);
	assert_eq!(authored.entities[0].transform.scale, [1.; 3]);
}

#[test]
fn a_rejected_later_step_restores_the_original_height_and_navigation_before_retry() {
	let data = Arc::new(surface(2.));
	let project = ProjectData::for_scene("Height", "main.json", &data).unwrap();
	let dt = 1. / f64::from(project.fixed_hz);
	let mut run = SimulationSession::with_factory(
		project,
		data.clone(),
		&FailLate {
			calls: Arc::new(AtomicUsize::new(0)),
			fail_at: 2,
		},
	)
	.unwrap();
	let matrices = run.world().matrix_updates();
	assert!(run.tick(dt * 2.).is_err());
	assert_eq!(run.tick_index(), 0);
	assert_eq!(run.world().data(), data.as_ref());
	assert_eq!(run.world().matrix_updates(), matrices);
	assert!(floor_at(&run, 1.));
	assert!(!floor_at(&run, 2.));
	run.set_paused(false);
	step(&mut run);
	assert!(floor_at(&run, 2.));
}

#[test]
fn unsupported_mesh_scales_sensors_and_invalid_heights_fail_before_play() {
	for height in [0., -1., 10_001., f32::NAN, f32::INFINITY] {
		assert!(surface(height).validate().is_err());
	}
	let mut invalid = surface(2.);
	invalid.entities[0].transform.rotation[1] = 0.3;
	assert!(invalid.validate().is_err());
	invalid.entities[0].transform.rotation[1] = 0.;
	invalid.entities[0].transform.scale[1] = -1.;
	assert!(invalid.validate().is_err());
	invalid.entities[0].transform.scale[1] = 1.;
	let Some(ColliderData::Box { interaction, .. }) = &mut invalid.entities[0].collider else {
		unreachable!()
	};
	interaction.sensor = true;
	assert!(invalid.validate().is_err());
}

#[test]
fn partial_or_blocked_navigation_prevents_unsafe_height_changes() {
	for (height, max_x) in [(2., 3.), (5., 2.)] {
		let mut data = surface(height);
		data.navigation = Some(floor_navigation(max_x));
		let mut run = session(data.clone());
		assert!(run.tick(0.1).unwrap_err().contains("navigation cell"));
		assert_eq!(run.world().data(), &data);
		assert!(floor_at(&run, 1.));
	}
}

#[test]
fn rigid_body_bindings_cannot_be_rescaled_by_height_actions() {
	let data = Arc::new(surface(2.));
	let mut project = ProjectData::for_scene("Height", "main.json", &data).unwrap();
	project.rigid_body_scenes.push(ScenePhysics {
		scene_id: project.startup_scene_id.clone(),
		gravity: [0., -9.81, 0.],
		bodies: vec![SceneRigidBody {
			entity: key("floor"),
			settings: RigidBodySettings {
				body_type: RigidBodyKind::Fixed,
				..Default::default()
			},
		}],
		hinges: vec![],
	});
	let dt = 1. / f64::from(project.fixed_hz);
	let mut run = SimulationSession::new(project, data.clone()).unwrap();
	assert!(run.tick(dt).unwrap_err().contains("bound rigid body"));
	assert_eq!(run.world().data(), data.as_ref());
	assert!(floor_at(&run, 1.));
}

#[test]
fn world_bounds_contain_both_displacement_extremes_after_nonuniform_scale() {
	let local = engine_core::Bounds3::new([-1.; 3], [1.; 3]).unwrap();
	let matrix = glam::Mat4::from_translation(glam::Vec3::Y * 8.)
		* glam::Mat4::from_scale(glam::vec3(0.5, 3., 2.));
	let world = local.transformed(matrix).unwrap();
	assert_eq!(world.with_vertical_displacement(0.).unwrap(), world);
	let envelope = world.with_vertical_displacement(2.).unwrap();
	assert_eq!(envelope.min(), [-0.5, 3., -2.]);
	assert_eq!(envelope.max(), [0.5, 13., 2.]);
	for invalid in [f32::NAN, f32::INFINITY, -0.1] {
		assert!(world.with_vertical_displacement(invalid).is_err());
	}
}
