mod support;

use engine_core::{
	dynamic_physics::{RigidBodyKind, RigidBodySettings},
	project::ProjectData,
	rigid_body_scene::{ScenePhysics, SceneRigidBody},
	scene_catalog::SceneId,
	scene_data::ColliderData,
	simulation_session::{
		ActionWriter, GameModule, GameModuleFactory, InputFrame, SimulationAction,
		SimulationSession,
	},
	world::RuntimeWorld,
};
use std::sync::Arc;
use support::{entity, key, scene};

fn crate_scene() -> (ProjectData, Arc<engine_core::SceneData>) {
	let mut floor = entity("floor", [0.0, -0.5, 0.0]);
	floor.collider = Some(ColliderData::Box {
		half_extents: [8.0, 0.5, 8.0],
		offset: [0.0; 3],
		interaction: Default::default(),
	});
	let mut falling_crate = entity("crate", [0.0, 2.0, 0.0]);
	falling_crate.collider = Some(ColliderData::OrientedBox {
		half_extents: [0.5; 3],
		offset: [0.0; 3],
		interaction: Default::default(),
	});
	let document = Arc::new(scene(vec![floor, falling_crate]));
	let mut project =
		ProjectData::for_scene("Rigid Body Fixture", "scenes/main.json", &document).unwrap();
	project.rigid_body_scenes.push(ScenePhysics {
		scene_id: project.startup_scene_id.clone(),
		gravity: [0.0, -9.81, 0.0],
		bodies: vec![
			SceneRigidBody {
				entity: key("floor"),
				settings: RigidBodySettings {
					body_type: RigidBodyKind::Fixed,
					..Default::default()
				},
			},
			SceneRigidBody {
				entity: key("crate"),
				settings: Default::default(),
			},
		],
		hinges: Vec::new(),
	});
	(project, document)
}

#[test]
fn authored_rigid_body_falls_and_settles_in_shared_play_without_editing_the_scene() {
	let (project, authored) = crate_scene();
	let saved = project.to_json().unwrap();
	let reopened = ProjectData::from_json(&saved).unwrap();
	assert_eq!(reopened, project);
	reopened.validate_scene(&authored).unwrap();
	let mut session = SimulationSession::new(reopened, Arc::clone(&authored)).unwrap();
	let key = key("crate");
	assert!(session.needs_tick());
	assert_eq!(
		session.rigid_body_state(&key).unwrap().pose.translation[1],
		2.0
	);
	let outcome = session.tick(1.0 / 60.0).unwrap();
	assert!(outcome.changes.changed_entities.contains(&key));
	for _ in 0..240 {
		session.tick(1.0 / 60.0).unwrap();
	}
	let state = session.rigid_body_state(&key).unwrap();
	assert!((state.pose.translation[1] - 0.5).abs() < 0.03, "{state:?}");
	assert!(state.linear_velocity.iter().all(|axis| axis.abs() < 0.01));
	assert_eq!(
		session.document().entities[1].transform.position,
		state.pose.translation
	);
	assert_eq!(authored.entities[1].transform.position, [0.0, 2.0, 0.0]);
}

#[test]
fn absent_rigid_body_is_rejected_by_project_preflight_and_shared_play() {
	let (project, document) = crate_scene();
	let mut incomplete = (*document).clone();
	incomplete.entities.pop();
	assert!(
		project
			.validate_scene(&incomplete)
			.unwrap_err()
			.contains("crate does not exist")
	);
	let result = SimulationSession::new(project, Arc::new(incomplete));
	assert!(result.err().unwrap().contains("crate does not exist"));
}

#[test]
fn a_conflicting_world_action_rolls_back_the_document_and_the_solver() {
	let (project, authored) = crate_scene();
	let mut session =
		SimulationSession::with_factory(project, Arc::clone(&authored), &ConflictingBodyModule)
			.unwrap();
	let key = key("crate");
	let before = session.rigid_body_state(&key);
	assert!(
		session
			.tick(1.0 / 60.0)
			.unwrap_err()
			.contains("Only the rigid body solver may move crate")
	);
	assert_eq!(session.document(), authored);
	assert_eq!(session.rigid_body_state(&key), before);
}

struct ConflictingBodyModule;

impl GameModuleFactory for ConflictingBodyModule {
	fn create(&self, _: &ProjectData, _: &SceneId) -> Result<Box<dyn GameModule>, String> {
		Ok(Box::new(Self))
	}
}

impl GameModule for ConflictingBodyModule {
	fn needs_tick(&self, _: &InputFrame) -> bool {
		true
	}

	fn plan(
		&self,
		_: &RuntimeWorld,
		_: &InputFrame,
		_: f32,
		actions: &mut ActionWriter<'_>,
	) -> Result<(), String> {
		actions.push(SimulationAction::SetLocalPosition {
			entity: key("crate"),
			position: [0.0, 5.0, 0.0],
		})
	}
}
