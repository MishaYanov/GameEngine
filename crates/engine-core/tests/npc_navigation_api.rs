mod support;

use engine_core::{
	Engine, EntityKey, SceneData,
	collider::{HeightfieldData, StaticTriMeshData},
	command::{EditorCommandDto as Command, EditorCommandRequest},
	npc_navigation::{
		MAX_NAVIGATION_BYTES, NAVIGATION_SCHEMA_VERSION, NavigationAgent, NavigationBake,
		NavigationGate, NavigationMesh, NavigationPortalState, SceneNavigation, WalkableCell,
		collision_floor_cells, floor_cells_from_colliders,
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
		surface: None,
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
			ceiling_y: 4.8,
			surface: None,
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
fn collision_floor_bake_clips_a_thin_wall_and_respects_headroom() {
	let solid_box = |name, position, half_extents| {
		support::entity(name, position).with_collider(Some(ColliderData::Box {
			half_extents,
			offset: [0.0; 3],
			interaction: Default::default(),
		}))
	};
	let floor = solid_box("floor", [0.0, -0.25, 0.0], [4.0, 0.25, 3.0]);
	let wall = solid_box("wall", [0.0, 1.0, 0.0], [0.08, 1.0, 1.5]);
	let awning = solid_box("awning", [0.0, 1.25, -2.25], [4.0, 0.25, 0.75]);
	let mut inactive = solid_box("inactive", [0.0, 1.0, 0.0], [4.0, 1.0, 3.0]);
	inactive.active = false;
	let document = support::scene(vec![floor, wall, awning, inactive]);
	let cells = collision_floor_cells(&document, &[id("floor")], 3.0, None).unwrap();
	assert_eq!(cells.len(), 4);
	assert!(
		cells
			.iter()
			.any(|cell| cell.min == [-4.0, -3.0] && cell.ceiling_y == 1.0)
	);
	assert!(!cells.iter().any(|cell| {
		cell.min[0] < 0.0 && cell.max[0] > 0.0 && cell.min[1] < 0.0 && cell.max[1] > 0.0
	}));
	let mesh = NavigationMesh::bake(&plan(cells, Vec::new())).unwrap();
	let tall = NavigationAgent::default();
	let gates = HashSet::new();
	let path = mesh
		.find_path([-2.0, 0.0, 0.0], [2.0, 0.0, 0.0], tall, &gates)
		.unwrap()
		.expect("tall agent can go around the wall through the open side");
	assert!(path.waypoints.iter().any(|point| point[2] > 1.5));
	assert!(path.waypoints.iter().all(|point| point[2] >= 0.0));
	let short = NavigationAgent {
		height: 0.9,
		..tall
	};
	assert!(
		mesh.find_path([-2.0, 0.0, -2.0], [2.0, 0.0, -2.0], short, &gates)
			.unwrap()
			.is_some()
	);
	assert!(
		mesh.find_path([-2.0, 0.0, -2.5], [2.0, 0.0, -2.5], tall, &gates)
			.unwrap()
			.is_none()
	);
}

#[test]
fn collision_floor_bake_rejects_a_fully_occupied_floor_and_ignores_a_moving_body() {
	use engine_core::{
		dynamic_physics::RigidBodySettings,
		rigid_body_scene::{ScenePhysics, SceneRigidBody},
		scene_catalog::SceneId,
	};
	let mut floor = support::entity("floor", [0.0, -0.25, 0.0]);
	floor.collider = Some(ColliderData::Box {
		half_extents: [1.0, 0.25, 1.0],
		offset: [0.0; 3],
		interaction: Default::default(),
	});
	let mut blocker = support::entity("blocker", [0.0, 1.0, 0.0]);
	blocker.collider = Some(ColliderData::OrientedBox {
		half_extents: [1.0; 3],
		offset: [0.0; 3],
		interaction: Default::default(),
	});
	let document = support::scene(vec![floor, blocker]);
	let floors = [id("floor")];
	assert!(
		collision_floor_cells(&document, &floors, 2.0, None)
			.unwrap_err()
			.contains("No selected floor")
	);
	let physics = ScenePhysics {
		scene_id: SceneId::new("main").unwrap(),
		gravity: [0.0, -9.81, 0.0],
		bodies: vec![SceneRigidBody {
			entity: id("blocker"),
			settings: RigidBodySettings::default(),
		}],
		hinges: Vec::new(),
	};
	let cells = collision_floor_cells(&document, &floors, 2.0, Some(&physics)).unwrap();
	assert_eq!(cells.len(), 1);
	assert_eq!(cells[0].min, [-1.0, -1.0]);
	assert_eq!(cells[0].max, [1.0, 1.0]);
	assert_eq!(cells[0].ceiling_y, 2.0);
}

#[test]
fn mesh_floors_preserve_gaps_and_keep_incomplete_rectangles_triangular() {
	let quad = |left, right| {
		[
			[left, 0.0, -1.0],
			[right, 0.0, -1.0],
			[left, 0.0, 1.0],
			[right, 0.0, 1.0],
		]
	};
	let vertices = [quad(-3.0, -1.0), quad(1.0, 3.0)].concat();
	let build = |indices| {
		let mut collider = StaticTriMeshData::new(vertices.clone(), indices).unwrap();
		collider.offset = [0.0, 0.5, 0.0];
		support::entity("deck", [2.0, 1.0, -2.0])
			.with_collider(Some(ColliderData::StaticTriMesh(Box::new(collider))))
	};
	let indices = vec![0, 2, 3, 0, 3, 1, 4, 6, 7, 4, 7, 5];
	let deck = build(indices.clone());
	let key = [deck.key.clone()];
	let cells = collision_floor_cells(&support::scene(vec![deck]), &key, 2.5, None).unwrap();
	assert_eq!(cells.len(), 2);
	assert!(
		cells
			.iter()
			.all(|cell| cell.floor_y == 1.5 && cell.ceiling_y == 4.0)
	);
	assert!(
		cells
			.iter()
			.any(|cell| cell.min == [-1.0, -3.0] && cell.max == [1.0, -1.0])
	);
	assert!(
		cells
			.iter()
			.any(|cell| cell.min == [3.0, -3.0] && cell.max == [5.0, -1.0])
	);
	let mesh = NavigationMesh::bake(&plan(cells, Vec::new())).unwrap();
	assert!(
		mesh.find_path(
			[0.0, 1.5, -2.0],
			[4.0, 1.5, -2.0],
			NavigationAgent::default(),
			&HashSet::new()
		)
		.unwrap()
		.is_none()
	);
	let incomplete = build(indices[..9].to_vec());
	let partial =
		collision_floor_cells(&support::scene(vec![incomplete]), &key, 2.5, None).unwrap();
	assert_eq!(partial.len(), 3);
	assert!(
		partial
			.iter()
			.all(|cell| cell.surface.as_ref().is_some_and(|face| face.len() == 3))
	);
	let mesh = NavigationMesh::bake(&plan(partial, Vec::new())).unwrap();
	assert!(
		mesh.find_path(
			[3.45, 1.5, -1.45],
			[4.9, 1.5, -2.9],
			NavigationAgent::default(),
			&HashSet::new()
		)
		.unwrap()
		.is_none()
	);
}

#[test]
fn flat_terrain_patches_merge_and_do_not_bridge_sloped_samples() {
	let mut terrain = support::entity("terrain", [-6.0, 0.0, -3.0]);
	terrain.transform.scale = [2.0, 1.0, 3.0];
	terrain.collider = Some(ColliderData::Heightfield(Box::new(HeightfieldData {
		columns: 5,
		rows: 3,
		cell_size: [1.0; 2],
		offset: [0.0; 3],
		heights: [0.0, 0.0, 0.0, 1.0, 1.0].repeat(3).into(),
		diagonals: Default::default(),
		max_walkable_slope_degrees: 15.0,
		interaction: Default::default(),
	})));
	let cells =
		collision_floor_cells(&support::scene(vec![terrain]), &[id("terrain")], 2.0, None).unwrap();
	assert_eq!(cells.len(), 2);
	assert!(
		cells
			.iter()
			.any(|cell| cell.min == [-6.0, -3.0] && cell.max == [-2.0, 3.0] && cell.floor_y == 0.0)
	);
	assert!(
		cells
			.iter()
			.any(|cell| cell.min == [0.0, -3.0] && cell.max == [2.0, 3.0] && cell.floor_y == 1.0)
	);
	let mesh = NavigationMesh::bake(&plan(cells, Vec::new())).unwrap();
	assert!(
		mesh.find_path(
			[-4.0, 0.0, 0.0],
			[1.0, 1.0, 0.0],
			NavigationAgent::default(),
			&HashSet::new()
		)
		.unwrap()
		.is_none()
	);
}

#[test]
fn slope_projection_and_portals_follow_the_floor_and_respect_box_headroom() {
	let terrain = support::entity("ramp", [0.0; 3]).with_collider(Some(ColliderData::Heightfield(
		Box::new(HeightfieldData {
			columns: 5,
			rows: 3,
			cell_size: [1.0, 2.0],
			offset: [0.0; 3],
			heights: [0.0, 0.5, 1.0, 1.5, 2.0].repeat(3).into(),
			diagonals: Default::default(),
			max_walkable_slope_degrees: 45.0,
			interaction: Default::default(),
		}),
	)));
	let roof = support::entity("roof", [2.5, 2.0, 2.0]).with_collider(Some(ColliderData::Box {
		half_extents: [0.5, 0.125, 2.0],
		offset: [0.0; 3],
		interaction: Default::default(),
	}));
	let cells = collision_floor_cells(
		&support::scene(vec![terrain, roof]),
		&[id("ramp")],
		3.0,
		None,
	)
	.unwrap();
	assert_eq!(cells.len(), 3);
	assert!(
		cells
			.iter()
			.any(|cell| cell.floor_y == 1.0 && cell.ceiling_y == 1.875)
	);
	let nav = SceneNavigation::new(plan(cells, Vec::new())).unwrap();
	let start = [0.5, 0.25, 2.0];
	let goal = [3.5, 1.75, 2.0];
	let closed = HashSet::new();
	let tall = NavigationAgent::default();
	assert!(
		nav.mesh()
			.find_path(start, goal, tall, &closed)
			.unwrap()
			.is_none()
	);
	let short = NavigationAgent {
		radius: 0.15,
		height: 0.3,
		..tall
	};
	let path = nav
		.mesh()
		.find_path(start, goal, short, &closed)
		.unwrap()
		.unwrap();
	assert_eq!(path.cells.len(), 3);
	assert!(
		path.waypoints
			.iter()
			.all(|point| (point[1] - 0.5 * point[0]).abs() < 1.0e-5)
	);
	let debug = nav.mesh().debug_geometry(short, &closed).unwrap();
	assert!(debug.portals.iter().all(|portal| {
		portal
			.edge
			.iter()
			.all(|point| (point[1] - 0.5 * point[0]).abs() < 1.0e-5)
	}));
}

#[test]
fn polygon_seams_and_endpoint_projection_keep_their_distance_limits() {
	let bake = |gap: f32| {
		let landing = cell("landing", [0.0, 0.0], [2.0, 2.0], 0.0);
		let left = 2.0 + gap;
		let mut ramp = cell("ramp", [left, 0.0], [4.0, 2.0], 0.0);
		ramp.surface = Some(vec![
			[left, 0.0, 0.0],
			[4.0, 0.25, 0.0],
			[4.0, 0.25, 2.0],
			[left, 0.0, 2.0],
		]);
		NavigationMesh::bake(&plan(vec![landing, ramp], vec![])).unwrap()
	};
	let route = |mesh: &NavigationMesh, snap| {
		let agent = NavigationAgent {
			radius: 0.25,
			max_snap_distance: snap,
			..Default::default()
		};
		mesh.find_path([-0.25, 0.0, 1.0], [3.0, 0.125, 1.0], agent, &HashSet::new())
			.unwrap()
	};
	let close = bake(5.0e-7);
	let path = route(&close, 0.5).unwrap();
	assert_eq!(path.cells, [id("landing"), id("ramp")]);
	assert_eq!(path.waypoints[0], [0.25, 0.0, 1.0]);
	assert!(route(&close, 0.499).is_none());
	assert!(route(&bake(2.0e-6), 0.5).is_none());
}

#[test]
fn distant_terrain_faces_still_count_towards_the_clearance_budget() {
	// A checkerboard gives 1,058 triangles and over a million candidate pairs.
	let heights = (0..24 * 24)
		.map(|index| ((index / 24 + index % 24) % 2) as f32 * 0.25)
		.collect::<Vec<_>>();
	let terrain = support::entity("waves", [0.0; 3]).with_collider(Some(
		ColliderData::Heightfield(Box::new(HeightfieldData {
			columns: 24,
			rows: 24,
			cell_size: [2.0; 2],
			offset: [0.0; 3],
			heights: heights.into(),
			diagonals: Default::default(),
			max_walkable_slope_degrees: 45.0,
			interaction: Default::default(),
		})),
	));
	let error = collision_floor_cells(&support::scene(vec![terrain]), &[id("waves")], 3.0, None)
		.unwrap_err();
	assert!(error.contains("collision layout is too complex"), "{error}");
}

#[test]
fn uneven_terrain_keeps_the_heightfield_collision_diagonal() {
	let bake = |diagonal| {
		let terrain = support::entity("uneven", [0.0; 3]).with_collider(Some(
			ColliderData::Heightfield(Box::new(HeightfieldData {
				columns: 2,
				rows: 2,
				cell_size: [2.0; 2],
				offset: [0.0; 3],
				heights: vec![0.0, 0.0, 0.0, 1.0].into(),
				diagonals: vec![diagonal].into(),
				max_walkable_slope_degrees: 45.0,
				interaction: Default::default(),
			})),
		));
		let cells =
			collision_floor_cells(&support::scene(vec![terrain]), &[id("uneven")], 2.0, None)
				.unwrap();
		assert_eq!(cells.len(), 2);
		assert!(cells.iter().all(|cell| {
			cell.surface
				.as_ref()
				.is_some_and(|points| points.len() == 3)
		}));
		NavigationMesh::bake(&plan(cells, Vec::new())).unwrap()
	};
	let agent = NavigationAgent {
		radius: 0.1,
		height: 0.5,
		..Default::default()
	};
	let gates = HashSet::new();
	let start = [0.6, 0.25, 0.5];
	let goal = [0.8, 0.3, 0.6];
	let ridge = bake(0)
		.find_path(start, goal, agent, &gates)
		.unwrap()
		.unwrap();
	let valley = bake(1)
		.find_path(start, goal, agent, &gates)
		.unwrap()
		.unwrap();
	assert_eq!(*valley.waypoints.last().unwrap(), [0.8, 0.0, 0.6]);
	assert_eq!(*ridge.waypoints.last().unwrap(), [0.8, 0.3, 0.6]);
}

#[test]
fn higher_selected_mesh_surface_limits_headroom_on_the_same_collider() {
	let surface = |y| {
		[
			[-2.0, y, -2.0],
			[2.0, y, -2.0],
			[-2.0, y, 2.0],
			[2.0, y, 2.0],
		]
	};
	let mesh = StaticTriMeshData::new(
		[surface(0.0), surface(1.5)].concat(),
		vec![0, 2, 3, 0, 3, 1, 4, 6, 7, 4, 7, 5],
	)
	.unwrap();
	let floor = support::entity("decks", [0.0; 3])
		.with_collider(Some(ColliderData::StaticTriMesh(Box::new(mesh))));
	let cells =
		collision_floor_cells(&support::scene(vec![floor]), &[id("decks")], 3.0, None).unwrap();
	assert_eq!(cells.len(), 2);
	assert!(
		cells
			.iter()
			.any(|cell| cell.floor_y == 0.0 && cell.ceiling_y == 1.5)
	);
	assert!(
		cells
			.iter()
			.any(|cell| cell.floor_y == 1.5 && cell.ceiling_y == 4.5)
	);
	NavigationMesh::bake(&plan(cells, Vec::new())).unwrap();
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
