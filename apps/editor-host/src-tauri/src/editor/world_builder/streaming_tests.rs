//! Qualify world ownership through the same host commands as the desktop.
use super::{
	tests::{call, command, open, preview},
	*,
};
use crate::editor::world_grid::WorldGridRequest;
use bridge::editor::EditorCommandDto as Command;
use runtime::{
	editor::world_builder::Placement, npc_navigation::NavigationAgent, project::WorldGridDraft,
};

fn two_cells(w: &mut EditorWorkspace) -> [SceneId; 2] {
	let session = w.backend.session();
	let request = WorldGridRequest {
		expected_generation: w.generation,
		expected_revision: session.revision(),
		draft: WorldGridDraft {
			world: session.active_scene_id().clone(),
			origin_xz: [-32., -16.],
			cell_size_metres: 32.,
			columns: 2,
			rows: 1,
			min_y: -32.,
			max_y: 64.,
			preload_distance: 4.,
			release_distance: 8.,
		},
	};
	let plan = w.preview_world_grid(&request).unwrap();
	w.create_world_grid(&request).unwrap();
	[
		plan.cells[0].scene_id.clone(),
		plan.cells[1].scene_id.clone(),
	]
}

fn documents(w: &EditorWorkspace, cells: &[SceneId; 2]) -> [Arc<SceneData>; 3] {
	let s = w.backend.session();
	[
		s.authored_document(),
		s.scene_document(&cells[0]).unwrap(),
		s.scene_document(&cells[1]).unwrap(),
	]
}

fn key(p: &Placement) -> EntityKey {
	objects::key(&p.id, 0).unwrap()
}

fn assert_owners(w: &EditorWorkspace, cells: &[SceneId; 2], placements: &[Placement]) {
	let [persistent, west, east] = documents(w, cells);
	assert_eq!(
		persistent
			.entities
			.iter()
			.filter(|e| e.terrain_tile.is_some())
			.count(),
		2
	);
	let mut roots = HashMap::new();
	for (owner, doc) in [west, east].iter().enumerate() {
		assert!(doc.entities.iter().any(|e| e.name == "Cell Anchor"));
		assert!(doc.entities.iter().all(|e| e.terrain_tile.is_none()));
		for e in doc
			.entities
			.iter()
			.filter(|e| e.key.as_str().starts_with("wb-"))
		{
			assert!(
				roots.insert(e.key.clone(), owner).is_none(),
				"double ownership of {}",
				e.key.as_str()
			);
			if let Some(parent) = &e.parent {
				assert!(
					doc.entities.iter().any(|other| other.key == *parent),
					"cross-cell parent"
				);
			}
		}
	}
	for p in placements {
		assert_eq!(
			roots.get(&key(p)).copied(),
			Some(usize::from(p.position[0] >= 0.)),
			"owner for {}",
			p.id
		);
	}
}

#[test]
fn cross_cell_forest_preserves_manual_moves_and_groups_history() {
	let root = tempfile::tempdir().unwrap();
	let dir = compiler::create_blank_project("Boundary", root.path().to_str().unwrap()).unwrap();
	let mut w = open(&dir);
	let cells = two_cells(&mut w);
	let world = w.backend.session().active_scene_id().clone();
	let mut recipe = generator::forest();
	let before = documents(&w, &cells);
	let review = preview(&mut w, &recipe);
	assert_eq!(review["batches"], 1);
	let placements: Vec<Placement> = serde_json::from_value(review["placements"].clone()).unwrap();
	let gate = placements.iter().find(|p| p.entry == "gate").unwrap();
	assert_eq!(gate.position[0], 0.);
	let origin = w.backend.session().revision();
	call(&mut w, "apply", review.clone()).unwrap();
	assert_eq!(w.backend.session().revision(), origin + 1);
	assert_owners(&w, &cells, &placements);
	let after = documents(&w, &cells);
	let nav = after[0]
		.navigation
		.as_ref()
		.unwrap_or_else(|| panic!("No walkable route: {}", review["warnings"]));
	let agent = NavigationAgent {
		radius: 0.3,
		height: 1.8,
		max_step: 0.35,
		max_snap_distance: 0.6,
	};
	assert!(nav
		.mesh()
		.find_path([-12., 0., 0.], [12., 0., 0.], agent, &HashSet::new())
		.unwrap()
		.is_some());
	command(&mut w, Command::Undo);
	assert_eq!(documents(&w, &cells), before);
	command(&mut w, Command::Redo);
	assert_eq!(documents(&w, &cells), after);
	w.save_all(w.backend.session().revision()).unwrap();
	drop(w);
	let mut w = open(&dir);
	assert_owners(&w, &cells, &placements);
	let tree = placements
		.iter()
		.find(|p| p.bucket == "trees" && p.position[0] < -2.)
		.unwrap();
	let tree_key = key(tree);
	command(
		&mut w,
		Command::SwitchScene {
			scene_id: cells[0].clone(),
		},
	);
	assert!(call(&mut w, "preview", json!({"recipe":recipe})).is_err());
	command(
		&mut w,
		Command::Select {
			keys: vec![tree_key.as_str().into()],
		},
	);
	command(
		&mut w,
		Command::TranslateSelection {
			delta: [0.25, 0., 0.],
			snap: false,
		},
	);
	command(&mut w, Command::SwitchScene { scene_id: world });
	let moved = documents(&w, &cells);
	let position = |doc: &SceneData| {
		doc.entities
			.iter()
			.find(|e| e.key == tree_key)
			.unwrap()
			.transform
			.position
	};
	assert_ne!(position(&moved[1]), position(&after[1]));
	// Only the user moved a collider. The next generated layer is nonphysical,
	// but its review still has to refresh navigation for that manual move.
	recipe
		.drawings
		.iter_mut()
		.find(|d| d.id == "wildflowers")
		.unwrap()
		.reroll += 1;
	let updated = preview(&mut w, &recipe);
	assert!(updated["placements"]
		.as_array()
		.unwrap()
		.iter()
		.all(|p| p["id"] != tree.id));
	assert!(updated["preserved"].as_u64().unwrap() > 0);
	call(&mut w, "apply", updated).unwrap();
	let regenerated = documents(&w, &cells);
	assert_eq!(position(&regenerated[1]), position(&moved[1]));
	assert!(regenerated[0].navigation.is_some());
	let nav_source = |scene: &SceneData| {
		let id = scene.organization.world_revision.as_ref().unwrap();
		let text = store::read(&w.asset_root, REVISIONS, id).unwrap();
		let manifest: Value = serde_json::from_str(&text).unwrap();
		manifest["navigation_source"].as_str().unwrap().to_owned()
	};
	assert_ne!(nav_source(&regenerated[0]), nav_source(&moved[0]));
	command(&mut w, Command::Undo);
	assert_eq!(documents(&w, &cells), moved);
	command(&mut w, Command::Redo);
	assert_eq!(documents(&w, &cells), regenerated);
	w.save_all(w.backend.session().revision()).unwrap();
	drop(w);
	let w = open(&dir);
	assert_eq!(position(&documents(&w, &cells)[1]), position(&moved[1]));
}

#[test]
fn crossing_a_boundary_moves_one_instance_and_detaching_it_survives_regeneration() {
	let root = tempfile::tempdir().unwrap();
	let dir = compiler::create_blank_project("Ownership", root.path().to_str().unwrap()).unwrap();
	let mut w = open(&dir);
	let cells = two_cells(&mut w);
	let mut recipe = generator::forest();
	recipe.pins.clear();
	recipe.drawings.retain(|d| d.layer == "ground");
	recipe.drawings.push(generator::Drawing {
		id: "crate".into(),
		layer: "structures".into(),
		kind: "point".into(),
		points: vec![generator::ControlPoint {
			id: "pivot".into(),
			x: -2.,
			z: 3.,
			..Default::default()
		}],
		..Default::default()
	});
	let first = preview(&mut w, &recipe);
	let crate_id = first["placements"][0]["id"].as_str().unwrap().to_owned();
	let key = objects::key(&crate_id, 0).unwrap();
	call(&mut w, "apply", first).unwrap();
	let start = documents(&w, &cells);
	let contains = |doc: &SceneData| doc.entities.iter().any(|e| e.key == key);
	assert!(contains(&start[1]) && !contains(&start[2]));
	recipe.drawings.last_mut().unwrap().points[0].x = 0.;
	let second = preview(&mut w, &recipe);
	assert_eq!(second["moved"], 1);
	assert_eq!(second["placements"][0]["id"], crate_id);
	call(&mut w, "apply", second).unwrap();
	let east = documents(&w, &cells);
	assert!(contains(&east[2]) && !contains(&east[1]));
	assert_eq!(east[1].entities.len(), 1);
	command(&mut w, Command::Undo);
	assert_eq!(documents(&w, &cells), start);
	command(&mut w, Command::Redo);
	assert_eq!(documents(&w, &cells), east);
	recipe.pins.push(generator::Pin {
		id: crate_id,
		drawing: "crate".into(),
		detached: true,
		..Default::default()
	});
	let detach = preview(&mut w, &recipe);
	assert_eq!(detach["placements"], json!([]));
	call(&mut w, "apply", detach).unwrap();
	recipe.drawings.retain(|d| d.id != "crate");
	recipe.pins.clear();
	let remove = preview(&mut w, &recipe);
	assert_eq!(remove["removed"], 0);
	call(&mut w, "apply", remove).unwrap();
	assert_eq!(documents(&w, &cells)[2], east[2]);
}

#[test]
fn per_region_batches_publish_all_candidates_only_after_separate_reviews() {
	let root = tempfile::tempdir().unwrap();
	let dir = compiler::create_blank_project("Dense", root.path().to_str().unwrap()).unwrap();
	let mut w = open(&dir);
	let cells = two_cells(&mut w);
	let mut recipe = generator::forest();
	recipe
		.drawings
		.retain(|d| matches!(d.layer.as_str(), "ground" | "grass"));
	recipe
		.layers
		.retain(|l| matches!(l.id.as_str(), "ground" | "grass"));
	recipe
		.buckets
		.retain(|b| matches!(b.id.as_str(), "ground" | "grass"));
	recipe.pins.clear();
	let grass = recipe
		.drawings
		.iter_mut()
		.find(|d| d.layer == "grass")
		.unwrap();
	grass.cluster = 0.;
	grass.spacing = 0.02;
	grass.density = 0.7;
	for p in &mut grass.points {
		p.x = p.x.min(0.);
	}
	for e in &mut recipe
		.buckets
		.iter_mut()
		.find(|b| b.kind == "grass")
		.unwrap()
		.entries
	{
		e.radius = 0.02;
	}
	let first = preview(&mut w, &recipe);
	let requested: Vec<Placement> = serde_json::from_value(first["placements"].clone()).unwrap();
	assert!(
		(501..=1000).contains(&requested.len()),
		"requested {}",
		requested.len()
	);
	assert_eq!(first["batches"], 2);
	assert_eq!(first["batch_objects"], 502);
	let original = documents(&w, &cells);
	call(&mut w, "apply", first.clone()).unwrap();
	assert!(call(&mut w, "apply", first).is_err());
	let partial = documents(&w, &cells);
	assert_eq!(partial[1].entities.len(), 501);
	assert_eq!(partial[2].entities.len(), 1);
	let second = preview(&mut w, &recipe);
	assert_eq!(second["batches"], 1);
	assert_eq!(second["added"], requested.len() - 500);
	assert_eq!(second["moved"], 0);
	assert_eq!(second["removed"], 0);
	call(&mut w, "apply", second).unwrap();
	let complete = documents(&w, &cells);
	assert_owners(&w, &cells, &requested);
	assert_eq!(complete[1].entities.len(), requested.len() + 1);
	assert!(
		complete[0].navigation.is_some(),
		"final batch must publish verified floor navigation"
	);
	command(&mut w, Command::Undo);
	assert_eq!(documents(&w, &cells), partial);
	command(&mut w, Command::Undo);
	assert_eq!(documents(&w, &cells), original);
	command(&mut w, Command::Redo);
	command(&mut w, Command::Redo);
	assert_eq!(documents(&w, &cells), complete);
}
