mod support;

use engine_core::{
	Key, SceneData,
	asset_catalog::AssetId,
	character_controller::{CharacterControllerComponent, CharacterControllerSettings},
	collider::{HeightfieldData, StaticTriMeshData},
	command::{EditorCommandDto as Command, EditorCommandRequest},
	components::{ComponentId, NO_MESH_PATH, TerrainTileComponent, TerrainTileSettings},
	editor::EditorSession,
	input::{GameInputBinding, InputProfile},
	npc_navigation::{
		NAVIGATION_SCHEMA_VERSION, NavigationBake, NavigationFollower,
		NavigationFollowerStatus as Status, NavigationGate, SceneNavigation, WalkableCell,
		collision_floor_cells, collision_floor_cells_with_terrain,
	},
	project::ProjectData,
	scene_catalog::SceneId,
	scene_data::{ColliderData, EntityData},
	simulation_session::{
		ActionWriter, GameModule, GameModuleFactory, InputFrame, SimulationAction,
		SimulationSession, resolve_default_gameplay,
	},
	world::{PreparedTerrainColliders, RuntimeWorld},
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
		surface: None,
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
				patrol: None,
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
fn deleting_a_subtree_prunes_only_its_navigation_links() {
	let (project, mut scene) = fixture(false, false);
	let mut other = scene.entities[0].clone();
	other.key = key("other");
	scene.entities.push(other);
	scene.entities.push(entity("other-goal", [2.0, 0.18, 1.0]));
	scene.entities.push(entity("group", [0.; 3]));
	for object in &mut scene.entities {
		if object.key == key("goal") || object.key == key("gate") {
			object.parent = Some(key("group"));
		}
	}
	let mut bake = scene.navigation.as_ref().unwrap().source().clone();
	let other = NavigationFollower {
		actor: key("other"),
		destination: key("other-goal"),
		..bake.followers[0].clone()
	};
	bake.followers.push(other.clone());
	scene.navigation = Some(SceneNavigation::new(bake.clone()).unwrap());
	let mut editor = EditorSession::for_project(scene.clone(), project).unwrap();
	let execute = |editor: &mut EditorSession, command| {
		editor
			.execute_command(EditorCommandRequest {
				expected_revision: editor.revision(),
				command,
			})
			.unwrap();
	};
	execute(
		&mut editor,
		Command::Select {
			keys: vec!["group".into(), "gate".into()],
		},
	);
	execute(&mut editor, Command::DeleteSelection);
	let deleted = editor.authored_document();
	let navigation = deleted.navigation.as_ref().unwrap();
	assert_eq!(navigation.source().cells, bake.cells);
	assert_eq!(navigation.source().followers, [other]);
	assert!(navigation.source().gates.is_empty());
	assert!(deleted.entities.iter().any(|e| e.key == key("npc")));
	let saved = SceneData::from_json(&deleted.to_json().unwrap()).unwrap();
	assert_eq!(saved.navigation, deleted.navigation);
	execute(&mut editor, Command::Undo);
	assert_eq!(*editor.authored_document(), scene);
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

#[test]
fn reopened_collision_layout_routes_a_follower_around_a_solid_blocker() {
	let (project, mut authored) = fixture(false, true);
	let cells = collision_floor_cells(
		&authored,
		&[key("upper-floor"), key("lower-floor")],
		3.0,
		None,
	)
	.unwrap();
	let followers = authored
		.navigation
		.as_ref()
		.unwrap()
		.source()
		.followers
		.clone();
	authored.navigation = Some(
		SceneNavigation::new(NavigationBake {
			schema_version: NAVIGATION_SCHEMA_VERSION,
			cells,
			gates: Vec::new(),
			followers,
		})
		.unwrap(),
	);
	let reopened = SceneData::from_json(&authored.to_json().unwrap()).unwrap();
	assert_eq!(reopened.navigation, authored.navigation);
	let mut play = SimulationSession::new(project, Arc::new(reopened)).unwrap();
	let mut detour = false;
	for _ in 0..300 {
		tick(&mut play);
		detour |= position(&play)[2].abs() > 1.2;
	}
	assert!(detour, "the follower went around the solid wall");
	assert_eq!(
		play.navigation_follower_status(&key("npc")),
		Some(Status::Arrived)
	);
	let [x, y, z] = position(&play);
	assert!(
		(x - 2.0).abs() < 0.11 && (y - 0.63).abs() < 0.02 && z.abs() < 0.11,
		"{x}, {y}, {z}"
	);
}

#[test]
fn reopened_navigation_follower_crosses_from_mesh_to_prepared_terrain() {
	follow_mesh_and_terrain(false);
}

#[test]
fn follower_stays_grounded_on_an_irregular_mesh_and_over_a_terrain_crest() {
	follow_mesh_and_terrain(true);
}

#[test]
fn grounded_follower_arrives_at_a_goal_on_a_static_mesh_slope() {
	let (project, mut authored) = fixture(false, false);
	authored.entities[0].transform.position = [-2.0, -0.26, -1.0];
	authored.entities[1].transform.position = [2.0, 0.8, -1.0];
	authored.entities.truncate(2);
	let mesh = StaticTriMeshData::new(
		vec![
			[-4.0, -1.6, -2.0],
			[4.0, 1.6, -2.0],
			[-4.0, -1.6, 2.0],
			[4.0, 1.6, 2.0],
		],
		vec![0, 2, 3, 0, 3, 1],
	)
	.unwrap();
	authored.entities.push(
		entity("slope", [0.0; 3]).with_collider(Some(ColliderData::StaticTriMesh(Box::new(mesh)))),
	);
	let cells = collision_floor_cells(&authored, &[key("slope")], 3.0, None).unwrap();
	let followers = authored
		.navigation
		.as_ref()
		.unwrap()
		.source()
		.followers
		.clone();
	authored.navigation = Some(
		SceneNavigation::new(NavigationBake {
			schema_version: NAVIGATION_SCHEMA_VERSION,
			cells,
			gates: Vec::new(),
			followers,
		})
		.unwrap(),
	);
	let mut play = SimulationSession::new(project, Arc::new(authored)).unwrap();
	for frame in 0..300 {
		let before = position(&play);
		assert_eq!(
			play.tick(1.0 / 60.0)
				.unwrap_or_else(|error| panic!("step {frame} from {before:?}: {error}"))
				.steps,
			1
		);
	}
	let [x, y, z] = position(&play);
	assert_eq!(
		play.navigation_follower_status(&key("npc")),
		Some(Status::Arrived),
		"{x}, {y}, {z}"
	);
	assert!((x - 2.0).abs() < 0.11 && (z + 1.0).abs() < 0.11 && y > 1.25);
}

fn follow_mesh_and_terrain(uneven: bool) {
	let (project, mut authored) = fixture(false, false);
	let initial_floor = if uneven { -0.5 } else { 0.0 };
	let goal = if uneven {
		[3.0, 0.375, 0.0]
	} else {
		[2.0, 0.0, 0.0]
	};
	// Spawn above the uphill corner of the box as well as the floor at its center.
	authored.entities[0].transform.position[1] =
		initial_floor + 0.451 + if uneven { 0.052 } else { 0.0 };
	authored.entities[1].transform.position = goal;
	let mesh = StaticTriMeshData::new(
		vec![
			[-4.0, if uneven { -1.0 } else { 0.0 }, -2.0],
			[0.0, 0.0, -2.0],
			[-4.0, initial_floor, 2.0],
			[0.0, 0.0, 2.0],
		],
		vec![0, 2, 3, 0, 3, 1],
	)
	.unwrap();
	authored.entities[3] = entity("lower-floor", [0.0; 3])
		.with_collider(Some(ColliderData::StaticTriMesh(Box::new(mesh))));
	let mut tile =
		EntityData::new(key("upper-floor"), "Terrain", NO_MESH_PATH).with_renderable(false);
	tile.transform.position = [0.0, 0.0, -2.0];
	let tile_asset = AssetId::new("fae4e991-86f4-4525-b496-44acf35c5f25").unwrap();
	tile.terrain_tile = Some(Box::new(TerrainTileComponent {
		id: ComponentId::new("terrain").unwrap(),
		enabled: true,
		settings: TerrainTileSettings {
			asset_id: tile_asset.clone(),
			max_walkable_slope_degrees: 45.0,
			interaction: Default::default(),
		},
	}));
	authored.entities[4] = tile;
	let terrain = PreparedTerrainColliders::new([(
		key("upper-floor"),
		tile_asset,
		HeightfieldData {
			columns: 5,
			rows: 5,
			cell_size: [1.0; 2],
			offset: [0.0; 3],
			heights: if uneven {
				[0.0, 0.25, 0.5, 0.375, 0.25].repeat(5)
			} else {
				vec![0.0; 25]
			}
			.into(),
			diagonals: vec![0; 16].into(),
			max_walkable_slope_degrees: 45.0,
			interaction: Default::default(),
		},
	)])
	.unwrap();
	let floors = [key("lower-floor"), key("upper-floor")];
	let cells =
		collision_floor_cells_with_terrain(&authored, &floors, 3.0, None, &terrain).unwrap();
	assert_eq!(cells.len(), if uneven { 4 } else { 2 });
	let followers = authored
		.navigation
		.as_ref()
		.unwrap()
		.source()
		.followers
		.clone();
	authored.navigation = Some(
		SceneNavigation::new(NavigationBake {
			schema_version: NAVIGATION_SCHEMA_VERSION,
			cells,
			gates: Vec::new(),
			followers,
		})
		.unwrap(),
	);
	let reopened = SceneData::from_json(&authored.to_json().unwrap()).unwrap();
	assert_eq!(reopened.navigation, authored.navigation);
	let factory = resolve_default_gameplay(&project).unwrap();
	let scene = project.startup_scene_id.clone();
	let mut play = SimulationSession::with_factory_for_scene_and_terrain(
		project,
		scene,
		Arc::new(reopened),
		factory.as_ref(),
		terrain,
	)
	.unwrap();
	let mut peak = f32::NEG_INFINITY;
	for frame in 0..360 {
		let before = position(&play);
		assert_eq!(
			play.tick(1.0 / 60.0)
				.unwrap_or_else(|error| panic!("step {frame} from {before:?}: {error}"))
				.steps,
			1
		);
		let position = position(&play);
		peak = peak.max(position[1]);
		assert!(
			position[1] > initial_floor + 0.43,
			"follower lost its floor at step {frame}: {position:?}"
		);
	}
	if uneven {
		assert!(peak > 0.92, "the follower climbed the terrain crest");
	}
	let [x, y, z] = position(&play);
	assert_eq!(
		play.navigation_follower_status(&key("npc")),
		Some(Status::Arrived),
		"position at the end of the route: {x}, {y}, {z}"
	);
	assert!(
		(x - goal[0]).abs() < 0.11 && (y - goal[1] - 0.45).abs() < 0.02 && z.abs() < 0.11,
		"{x}, {y}, {z}"
	);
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
