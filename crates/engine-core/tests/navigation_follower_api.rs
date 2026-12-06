mod support;

use engine_core::{
	Key, SceneData,
	character_controller::{CharacterControllerComponent, CharacterControllerSettings},
	components::ComponentId,
	input::{GameInputBinding, InputProfile},
	npc_navigation::{
		NAVIGATION_SCHEMA_VERSION, NavigationBake, NavigationFollower,
		NavigationFollowerStatus as Status, NavigationGate, SceneNavigation, WalkableCell,
	},
	project::ProjectData,
	scene_catalog::SceneId,
	scene_data::{ColliderData, EntityData},
	simulation_session::{
		ActionWriter, GameModule, GameModuleFactory, InputFrame, SimulationAction,
		SimulationSession,
	},
	world::RuntimeWorld,
};
use std::sync::{
	Arc,
	atomic::{AtomicBool, Ordering},
};
use support::{entity, key, scene};

fn cell(name: &str, min: [f32; 2], max: [f32; 2], floor_y: f32) -> WalkableCell {
	WalkableCell {
		id: key(name),
		min,
		max,
		floor_y,
		ceiling_y: 3.0,
	}
}

fn solid(name: &str, at: [f32; 3], size: [f32; 3]) -> EntityData {
	entity(name, at).with_collider(Some(ColliderData::Box {
		half_extents: size,
		offset: [0.0; 3],
		interaction: Default::default(),
	}))
}

fn fixture(has_bypass: bool, gate_closed: bool) -> (ProjectData, SceneData) {
	let mut actor = solid("npc", [-2.0, 0.4501, 0.0], [0.20, 0.45, 0.20]);
	actor.character_controller = Some(CharacterControllerComponent {
		id: ComponentId::new("motor").unwrap(),
		enabled: true,
		settings: CharacterControllerSettings {
			walk_speed: 3.0,
			..Default::default()
		},
	});
	let mut gate = solid("gate", [0.0, 1.0, 0.0], [0.08, 1.0, 1.0]);
	gate.collision_enabled = gate_closed;
	let mut marker = entity("goal", [2.0, 0.18, 0.0]);
	marker.renderable = false;
	let mut document = scene(vec![
		actor,
		marker,
		gate,
		solid("lower-floor", [-2.0, -0.25, 1.5], [2.0, 0.25, 3.5]),
		solid("upper-floor", [2.0, -0.07, 1.5], [2.0, 0.25, 3.5]),
	]);
	let mut cells = vec![
		cell("court", [-4.0, -2.0], [0.0, 2.0], 0.0),
		cell("hall", [0.0, -2.0], [4.0, 2.0], 0.18),
	];
	if has_bypass {
		cells.extend([
			cell("court-bypass", [-4.0, 2.0], [0.0, 5.0], 0.0),
			cell("hall-bypass", [0.0, 2.0], [4.0, 5.0], 0.18),
		]);
	}
	document.navigation = Some(
		SceneNavigation::new(NavigationBake {
			schema_version: NAVIGATION_SCHEMA_VERSION,
			cells,
			gates: vec![NavigationGate {
				entity: key("gate"),
				cells: [key("court"), key("hall")],
				opening: Some([-1.0, 1.0]),
			}],
			followers: vec![NavigationFollower {
				actor: key("npc"),
				destination: key("goal"),
				arrival_radius: 0.1,
			}],
		})
		.unwrap(),
	);
	let mut project =
		ProjectData::for_scene("Navigation follower", "scenes/main.json", &document).unwrap();
	project.input_profile = Some(InputProfile {
		actions: vec![GameInputBinding {
			id: "jump".into(),
			key: Key::Space,
			animation_parameter: None,
		}],
		..Default::default()
	});
	(project, document)
}

fn position(session: &SimulationSession) -> [f32; 3] {
	let world = session.world();
	world.data().entities[world.entity_index(&key("npc")).unwrap()]
		.transform
		.position
}

fn tick(session: &mut SimulationSession) {
	assert_eq!(session.tick(1.0 / 60.0).unwrap().steps, 1);
}

#[test]
fn saved_follower_crosses_a_step_and_stops_at_its_destination() {
	let (project, authored) = fixture(false, false);
	let reopened = SceneData::from_json(&authored.to_json().unwrap()).unwrap();
	assert_eq!(reopened.navigation, authored.navigation);
	let mut play = SimulationSession::new(project, Arc::new(reopened)).unwrap();
	for _ in 0..300 {
		tick(&mut play);
	}
	assert_eq!(
		play.navigation_follower_status(&key("npc")),
		Some(Status::Arrived)
	);
	let endpoint = position(&play);
	assert!(
		(endpoint[0] - 2.0).abs() <= 0.11
			&& (endpoint[1] - 0.63).abs() <= 0.01
			&& endpoint[2].abs() <= 0.03,
		"{endpoint:?}"
	);
	for _ in 0..30 {
		tick(&mut play);
	}
	assert_eq!(position(&play), endpoint);
	assert_eq!(authored.entities[0].transform.position, [-2.0, 0.4501, 0.0]);
}

#[derive(Clone, Default)]
struct GateActions {
	closed: Arc<AtomicBool>,
	reject_step: Arc<AtomicBool>,
}

impl GameModuleFactory for GateActions {
	fn create(&self, _: &ProjectData, _: &SceneId) -> Result<Box<dyn GameModule>, String> {
		Ok(Box::new(self.clone()))
	}
}

impl GameModule for GateActions {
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
			enabled: self.closed.load(Ordering::Relaxed),
		})?;
		if self.reject_step.load(Ordering::Relaxed) {
			output.push(SimulationAction::SetVisible {
				entity: key("missing"),
				visible: false,
			})?;
		}
		Ok(())
	}
}

#[test]
fn closing_gate_replans_around_a_passable_bypass() {
	let (project, document) = fixture(true, false);
	let actions = GateActions::default();
	let mut play = SimulationSession::with_factory(project, Arc::new(document), &actions).unwrap();
	for _ in 0..16 {
		tick(&mut play);
	}
	assert!(position(&play)[0] > -2.0 && position(&play)[0] < -0.5);
	actions.closed.store(true, Ordering::Relaxed);
	let mut maximum_z: f32 = 0.0;
	for _ in 0..550 {
		tick(&mut play);
		maximum_z = maximum_z.max(position(&play)[2]);
	}
	assert!(maximum_z > 2.0, "maximum bypass position {maximum_z}");
	assert_eq!(
		play.navigation_follower_status(&key("npc")),
		Some(Status::Arrived)
	);
}

#[test]
fn unreachable_follower_holds_then_moves_when_the_gate_opens() {
	let (project, document) = fixture(false, true);
	let actions = GateActions::default();
	actions.closed.store(true, Ordering::Relaxed);
	let mut play = SimulationSession::with_factory(project, Arc::new(document), &actions).unwrap();
	for _ in 0..75 {
		tick(&mut play);
	}
	assert_eq!(
		play.navigation_follower_status(&key("npc")),
		Some(Status::Unreachable)
	);
	assert_eq!(position(&play)[0], -2.0);
	actions.closed.store(false, Ordering::Relaxed);
	for _ in 0..300 {
		tick(&mut play);
	}
	assert_eq!(
		play.navigation_follower_status(&key("npc")),
		Some(Status::Arrived)
	);
}

#[test]
fn invalid_reference_and_rejected_tick_preserve_authored_and_committed_state() {
	let (project, authored) = fixture(false, false);
	let mut missing_marker = authored.clone();
	missing_marker
		.entities
		.retain(|entity| entity.key != key("goal"));
	assert!(
		project
			.validate_scene(&missing_marker)
			.unwrap_err()
			.contains("Navigation destination")
	);
	let actions = GateActions::default();
	let mut play = SimulationSession::with_factory(project, Arc::new(authored), &actions).unwrap();
	for _ in 0..16 {
		tick(&mut play);
	}
	let before = position(&play);
	let state = play.native_replay_state()["navigation_followers"].clone();
	actions.reject_step.store(true, Ordering::Relaxed);
	assert!(play.tick(1.0 / 60.0).is_err());
	assert_eq!(position(&play), before);
	assert_eq!(play.native_replay_state()["navigation_followers"], state);
}
