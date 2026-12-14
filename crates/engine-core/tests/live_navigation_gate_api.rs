mod support;

use engine_core::{
	npc_navigation::{
		NAVIGATION_SCHEMA_VERSION, NavigationAgent, NavigationBake, NavigationGate,
		NavigationPortalState, SceneNavigation, WalkableCell,
	},
	project::ProjectData,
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

#[test]
fn saved_navigation_uses_committed_gate_state_without_rebaking() {
	let mut gate = entity("gate", [0.0, 1.0, 0.0]);
	gate.collider = Some(ColliderData::Box {
		half_extents: [0.1, 1.0, 1.0],
		offset: [0.0; 3],
		interaction: Default::default(),
	});
	let mut document = scene(vec![gate]);
	document.navigation = Some(
		SceneNavigation::new(NavigationBake {
			schema_version: NAVIGATION_SCHEMA_VERSION,
			cells: vec![
				WalkableCell {
					id: key("court"),
					min: [-4.0, -2.0],
					max: [0.0, 2.0],
					floor_y: 0.0,
					ceiling_y: 3.0,
					surface: None,
				},
				WalkableCell {
					id: key("hall"),
					min: [0.0, -2.0],
					max: [4.0, 2.0],
					floor_y: 0.0,
					ceiling_y: 3.0,
					surface: None,
				},
			],
			gates: vec![NavigationGate {
				entity: key("gate"),
				cells: [key("court"), key("hall")],
				opening: Some([-1.0, 1.0]),
			}],
			followers: Vec::new(),
		})
		.unwrap(),
	);
	let project =
		ProjectData::for_scene("Navigation Fixture", "scenes/main.json", &document).unwrap();
	let mut session =
		SimulationSession::with_factory(project, Arc::new(document), &OpenGate).unwrap();
	let start = [-2.0, 0.0, 0.0];
	let goal = [2.0, 0.0, 0.0];
	let agent = NavigationAgent::default();
	assert!(
		session
			.find_navigation_path(start, goal, agent)
			.unwrap()
			.is_none()
	);
	assert_eq!(
		session.navigation_debug(agent).unwrap().portals[0].state,
		NavigationPortalState::Closed
	);
	session.tick(1.0 / 60.0).unwrap();
	let path = session
		.find_navigation_path(start, goal, agent)
		.unwrap()
		.unwrap();
	assert_eq!(path.cells, [key("court"), key("hall")]);
	assert_eq!(
		session.navigation_debug(agent).unwrap().portals[0].state,
		NavigationPortalState::Passable
	);
}

struct OpenGate;

impl GameModuleFactory for OpenGate {
	fn create(&self, _: &ProjectData, _: &SceneId) -> Result<Box<dyn GameModule>, String> {
		Ok(Box::new(Self))
	}
}

impl GameModule for OpenGate {
	fn needs_tick(&self, _: &InputFrame) -> bool {
		true
	}

	fn plan(
		&self,
		_: &RuntimeWorld,
		_: &InputFrame,
		_: f32,
		output: &mut ActionWriter<'_>,
	) -> Result<(), String> {
		output.push(SimulationAction::SetCollisionEnabled {
			entity: key("gate"),
			enabled: false,
		})
	}
}
