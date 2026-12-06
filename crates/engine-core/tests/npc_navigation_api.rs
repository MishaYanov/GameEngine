mod support;

use engine_core::{
	Engine, EntityKey, SceneData,
	command::{EditorCommandDto as Command, EditorCommandRequest},
	npc_navigation::{
		MAX_NAVIGATION_BYTES, NAVIGATION_SCHEMA_VERSION, NavigationAgent, NavigationBake,
		NavigationGate, NavigationMesh, NavigationPortalState, SceneNavigation, WalkableCell,
		floor_cells_from_colliders,
	},
	project::ProjectData,
	scene_data::ColliderData,
};
use std::collections::HashSet;

fn id(name: &str) -> EntityKey {
	EntityKey::new(name).unwrap()
}

fn cell(name: &str, min: [f32; 2], max: [f32; 2], floor_y: f32) -> WalkableCell {
	WalkableCell {
		id: id(name),
		min,
		max,
		floor_y,
		ceiling_y: floor_y + 2.5,
	}
}

fn plan(cells: Vec<WalkableCell>, gates: Vec<NavigationGate>) -> NavigationBake {
	NavigationBake {
		schema_version: NAVIGATION_SCHEMA_VERSION,
		cells,
		gates,
		followers: Vec::new(),
	}
}

fn gate(entity: &str, left: &str, right: &str, opening: Option<[f32; 2]>) -> NavigationGate {
	NavigationGate {
		entity: id(entity),
		cells: [id(left), id(right)],
		opening,
	}
}

#[test]
fn selected_floor_boxes_bake_in_world_space_and_connect_across_a_step() {
	let mut group = support::entity("parent", [1.0, 2.0, 3.0]);
	group.transform.scale = [2.0, 1.0, 3.0];
	let mut first = support::entity("court-floor", [0.0; 3]);
	first.parent = Some(group.key.clone());
	first.collider = Some(ColliderData::OrientedBox {
		half_extents: [1.0, 0.25, 1.0],
		offset: [0.5, 0.25, -0.5],
		interaction: Default::default(),
	});
	let mut second = support::entity("hall-floor", [6.0, 2.43, 1.5]);
	second.collider = Some(ColliderData::Box {
		half_extents: [2.0, 0.25, 3.0],
		offset: [0.0; 3],
		interaction: Default::default(),
	});
	let selected = [first.key.clone(), second.key.clone()];
	let document = support::scene(vec![group, first, second]);
	let cells = floor_cells_from_colliders(&document, &selected, 2.3).unwrap();
	assert_eq!(
		cells[0],
		WalkableCell {
			id: selected[0].clone(),
			min: [0.0, -1.5],
			max: [4.0, 4.5],
			floor_y: 2.5,
			ceiling_y: 4.8
		}
	);
	assert_eq!(cells[1].min, [4.0, -1.5]);
	let mesh = NavigationMesh::bake(&plan(cells, Vec::new())).unwrap();
	let path = mesh
		.find_path(
			[1.0, 2.5, 0.0],
			[6.0, 2.68, 0.0],
			NavigationAgent::default(),
			&HashSet::new(),
		)
		.unwrap();
	assert_eq!(path.unwrap().cells, selected);
}

#[test]
fn floor_bake_rejects_duplicate_selected_objects_tilt_and_inherited_deactivation() {
	let mut group = support::entity("parent", [0.0; 3]);
	let mut floor = support::entity("floor", [0.0; 3]);
	floor.parent = Some(group.key.clone());
	floor.collider = Some(ColliderData::Box {
		half_extents: [1.0, 0.25, 1.0],
		offset: [0.0; 3],
		interaction: Default::default(),
	});
	let floor_key = floor.key.clone();
	let document = support::scene(vec![group.clone(), floor.clone()]);
	assert!(
		floor_cells_from_colliders(&document, &[floor_key.clone(), floor_key.clone()], 2.0)
			.unwrap_err()
			.contains("duplicate")
	);
	assert!(
		floor_cells_from_colliders(&document, std::slice::from_ref(&floor_key), 0.01)
			.unwrap_err()
			.contains("clearance")
	);
	floor.transform.rotation[0] = 0.1;
	assert!(
		floor_cells_from_colliders(
			&support::scene(vec![group.clone(), floor.clone()]),
			std::slice::from_ref(&floor_key),
			2.0
		)
		.unwrap_err()
		.contains("world axes")
	);
	group.active = false;
	assert!(
		floor_cells_from_colliders(&support::scene(vec![group, floor]), &[floor_key], 2.0)
			.unwrap_err()
			.contains("active solid")
	);
}

#[test]
fn scene_navigation_survives_canonical_save_bridge_projection_and_editor_history() {
	let gate_object =
		support::entity("door", [2.0, 0.0, 1.0]).with_collider(Some(ColliderData::Box {
			half_extents: [0.1, 1.0, 1.0],
			offset: [0.0, 1.0, 0.0],
			interaction: Default::default(),
		}));
	let scene = support::scene(vec![gate_object]);
	let older_scene = SceneData::from_json(&scene.to_json().unwrap()).unwrap();
	assert!(older_scene.navigation.is_none());
	let project = ProjectData::for_scene("Navigation", "scenes/main.json", &scene).unwrap();
	let mut engine = Engine::new(scene, project).unwrap();
	let source = plan(
		vec![
			cell("front", [0.0, 0.0], [2.0, 2.0], 0.0),
			cell("back", [2.0, 0.0], [4.0, 2.0], 0.0),
		],
		vec![gate("door", "front", "back", None)],
	);
	let encoded = serde_json::json!({"type": "set_scene_navigation", "navigation": source});
	let command = serde_json::from_value(encoded).unwrap();
	let receipt = engine
		.execute(EditorCommandRequest {
			expected_revision: engine.session().revision(),
			command,
		})
		.unwrap();
	assert!(receipt.changes.navigation_changed);
	let authored = engine.session().authored_document();
	assert_eq!(authored.navigation.as_ref().unwrap().source(), &source);
	let canonical =
		serde_json::to_value(SceneData::from_json(&authored.to_json().unwrap()).unwrap()).unwrap();
	assert_eq!(
		canonical["navigation"],
		serde_json::to_value(&source).unwrap()
	);
	let round_trip: SceneData = serde_json::from_value(canonical).unwrap();
	assert_eq!(round_trip.navigation, authored.navigation);

	let receipt = engine
		.execute(EditorCommandRequest {
			expected_revision: engine.session().revision(),
			command: Command::Undo,
		})
		.unwrap();
	assert!(receipt.changes.navigation_changed);
	assert!(engine.session().authored_document().navigation.is_none());
	engine
		.execute(EditorCommandRequest {
			expected_revision: engine.session().revision(),
			command: Command::Redo,
		})
		.unwrap();
	assert_eq!(
		engine.session().authored_document().navigation,
		authored.navigation
	);
	assert!(serde_json::from_str::<Command>(r#"{"type":"set_scene_navigation"}"#).is_err());
	engine
		.execute(EditorCommandRequest {
			expected_revision: engine.session().revision(),
			command: serde_json::from_str(r#"{"type":"set_scene_navigation","navigation":null}"#)
				.unwrap(),
		})
		.unwrap();
	assert!(engine.session().authored_document().navigation.is_none());
}

#[test]
fn editor_rejects_missing_gate_and_scene_loader_rejects_an_invalid_bake() {
	let scene = support::scene(vec![]);
	let project = ProjectData::for_scene("Navigation", "scenes/main.json", &scene).unwrap();
	let mut engine = Engine::new(scene.clone(), project).unwrap();
	let source = plan(
		vec![
			cell("front", [0.0, 0.0], [2.0, 2.0], 0.0),
			cell("back", [2.0, 0.0], [4.0, 2.0], 0.0),
		],
		vec![gate("missing", "front", "back", None)],
	);
	let revision = engine.session().revision();
	let error = engine
		.execute(EditorCommandRequest {
			expected_revision: revision,
			command: Command::SetSceneNavigation {
				navigation: Some(SceneNavigation::new(source.clone()).unwrap()),
			},
		})
		.unwrap_err();
	assert!(error.message.contains("needs an object in this scene"));
	assert_eq!(engine.session().revision(), revision);
	assert!(engine.session().authored_document().navigation.is_none());

	let mut invalid_scene: serde_json::Value =
		serde_json::from_str(&scene.to_json().unwrap()).unwrap();
	invalid_scene["navigation"] = serde_json::to_value(source).unwrap();
	invalid_scene["navigation"]["cells"][0]["max"] = serde_json::json!([4.0, 2.0]);
	assert!(SceneData::from_json(&invalid_scene.to_string()).is_err());
}

#[test]
fn closed_or_narrow_gate_reroutes_and_debug_geometry_marks_why() {
	let mut source = plan(
		vec![
			cell("south", [0.0, 0.0], [2.0, 3.0], 0.0),
			cell("north", [2.0, 0.0], [4.0, 3.0], 0.0),
			cell("detour-a", [0.0, 3.0], [2.0, 5.0], 0.0),
			cell("detour-b", [2.0, 3.0], [4.0, 5.0], 0.0),
		],
		vec![
			gate("portcullis", "south", "north", Some([0.8, 1.6])),
			gate("side-door", "detour-a", "detour-b", None),
		],
	);
	let mesh = NavigationMesh::bake(&source).unwrap();
	let start = [1.0, 0.0, 1.25];
	let goal = [3.0, 0.0, 1.25];
	let agent = NavigationAgent::default();
	let open = mesh
		.find_path(start, goal, agent, &HashSet::new())
		.unwrap()
		.unwrap();
	assert_eq!(open.cells, [id("south"), id("north")]);
	assert_eq!(open.waypoints.first(), Some(&start));
	assert_eq!(open.waypoints.last(), Some(&goal));
	assert_eq!(open.waypoints[1], [2.0 - agent.radius, 0.0, 1.2]);
	assert_eq!(open.waypoints[2], [2.0 + agent.radius, 0.0, 1.2]);
	assert_eq!(open.debug_segments().count(), 3);

	let closed = HashSet::from([id("portcullis")]);
	let alternative = mesh
		.find_path(start, goal, agent, &closed)
		.unwrap()
		.unwrap();
	assert_eq!(
		alternative.cells,
		[id("south"), id("detour-a"), id("detour-b"), id("north")]
	);
	let large = NavigationAgent {
		radius: 0.45,
		..agent
	};
	assert_eq!(
		mesh.find_path(start, goal, large, &HashSet::new())
			.unwrap()
			.unwrap()
			.cells,
		alternative.cells
	);
	let debug = mesh.debug_geometry(agent, &closed).unwrap();
	let blocked = debug
		.portals
		.iter()
		.find(|portal| portal.gate == Some(id("portcullis")))
		.unwrap();
	assert_eq!(blocked.state, NavigationPortalState::Closed);
	assert_eq!(blocked.edge, [[2.0, 0.0, 0.8], [2.0, 0.0, 1.6]]);
	assert_eq!(
		mesh.debug_geometry(large, &HashSet::new())
			.unwrap()
			.portals
			.iter()
			.find(|portal| portal.gate == blocked.gate)
			.unwrap()
			.state,
		NavigationPortalState::InsufficientClearance
	);
	assert!(
		mesh.find_path(
			start,
			goal,
			agent,
			&HashSet::from([id("portcullis"), id("side-door")])
		)
		.unwrap()
		.is_none()
	);

	source.cells.reverse();
	source.gates.reverse();
	assert_eq!(
		NavigationMesh::bake(&source)
			.unwrap()
			.find_path(start, goal, agent, &closed)
			.unwrap(),
		Some(alternative)
	);
}

#[test]
fn short_treads_connect_landing_and_gallery_but_underpass_stays_separate() {
	let mesh = NavigationMesh::bake(&plan(
		vec![
			cell("landing", [0.0, -2.0], [1.5, 0.0], 2.6),
			cell("step-one", [0.0, 0.0], [1.5, 0.25], 2.8),
			cell("step-two", [0.0, 0.25], [1.5, 0.5], 3.0),
			cell("gallery", [0.0, 0.5], [1.5, 2.5], 3.2),
			cell("underpass", [0.0, -1.0], [1.5, 2.5], 0.0),
		],
		vec![],
	))
	.unwrap();
	let start = [0.75, 2.6, -1.0];
	let destination = [0.75, 3.2, 1.45];
	let agent = NavigationAgent::default();
	let path = mesh
		.find_path(start, destination, agent, &HashSet::new())
		.unwrap()
		.unwrap();
	assert_eq!(
		path.cells,
		[id("landing"), id("step-one"), id("step-two"), id("gallery")]
	);
	assert!(
		path.waypoints
			.windows(2)
			.all(|pair| (pair[0][1] - pair[1][1]).abs() <= agent.max_step)
	);
	assert!(
		path.waypoints
			.iter()
			.any(|point| *point == [0.75, 3.0, 0.375])
	);
	assert!(
		mesh.find_path(
			start,
			destination,
			NavigationAgent {
				max_step: 0.15,
				..agent
			},
			&HashSet::new()
		)
		.unwrap()
		.is_none()
	);
	assert!(
		mesh.find_path(start, [0.75, 0.0, 1.45], agent, &HashSet::new())
			.unwrap()
			.is_none()
	);
	let reverse = mesh
		.find_path(destination, start, agent, &HashSet::new())
		.unwrap()
		.unwrap();
	assert!(reverse.waypoints.iter().eq(path.waypoints.iter().rev()));
}

#[test]
fn invalid_navigation_rejects_ambiguous_cells_gates_and_endpoints() {
	let mut source = plan(
		vec![
			cell("a", [0.0, 0.0], [2.0, 2.0], 0.0),
			cell("b", [2.0, 0.0], [4.0, 2.0], 0.0),
		],
		vec![gate("door", "a", "b", Some([0.5, 1.5]))],
	);
	let json = serde_json::to_string(&source).unwrap();
	assert_eq!(NavigationBake::from_json(&json).unwrap(), source);
	assert!(NavigationBake::from_json(&" ".repeat(MAX_NAVIGATION_BYTES + 1)).is_err());
	assert!(NavigationBake::from_json("{\"schema_version\":1,\"cells\":[],\"extra\":1}").is_err());
	let mesh = NavigationMesh::bake(&source).unwrap();
	let agent = NavigationAgent::default();
	assert!(
		mesh.find_path([f32::NAN, 0.0, 0.0], [0.0; 3], agent, &HashSet::new())
			.is_err()
	);
	assert!(
		mesh.find_path([8.0, 0.0, 0.0], [0.0; 3], agent, &HashSet::new())
			.unwrap()
			.is_none()
	);
	assert!(
		mesh.debug_geometry(
			NavigationAgent {
				height: -1.0,
				..agent
			},
			&HashSet::new()
		)
		.is_err()
	);

	source.gates[0].opening = Some([0.5, 2.1]);
	assert!(
		NavigationMesh::bake(&source)
			.err()
			.unwrap()
			.contains("outside its shared edge")
	);
	source.gates.clear();
	source.cells[1].min[0] = 1.5;
	assert!(
		NavigationMesh::bake(&source)
			.err()
			.unwrap()
			.contains("overlap")
	);
	source.cells[1].id = id("a");
	assert!(
		NavigationMesh::bake(&source)
			.err()
			.unwrap()
			.contains("Duplicate")
	);
}
