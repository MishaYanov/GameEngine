use super::*;
use crate::project_location::ProjectLocation;
use bridge::editor::{EditorCommandDto as Command, EditorCommandRequest};
use runtime::assets::project_assets::load_catalog;

pub(super) fn open(dir: &Path) -> EditorWorkspace {
	EditorWorkspace::open_project_with_notifier(
		ProjectLocation::from_manifest(&dir.join("project.json")).unwrap(),
		|| {},
	)
	.unwrap()
}
pub(super) fn call(w: &mut EditorWorkspace, action: &str, data: Value) -> Result<Value, String> {
	w.world_builder(BuilderRequest {
		expected_generation: w.generation,
		expected_revision: w.backend.session().revision(),
		action: action.into(),
		data,
	})
}
pub(super) fn command(w: &mut EditorWorkspace, command: Command) {
	w.execute_receipt(EditorCommandRequest {
		expected_revision: w.backend.session().revision(),
		command,
	})
	.unwrap();
}
pub(super) fn preview(w: &mut EditorWorkspace, recipe: &WorldRecipe) -> Value {
	let id = call(w, "preview", json!({"recipe":recipe})).unwrap();
	for _ in 0..600 {
		let value = call(w, "poll", id.clone()).unwrap();
		if value["state"] == "ready" {
			assert_eq!(value["blocked"], json!([]), "{}", value["warnings"]);
			return value;
		}
		assert_eq!(value["state"], "pending", "{}", value["error"]);
		std::thread::sleep(std::time::Duration::from_millis(20));
	}
	panic!("World preview timed out")
}

#[test]
fn sidewalk_street_and_short_bridge_have_physical_geometry_and_route() {
	let root = tempfile::tempdir().unwrap();
	let dir = compiler::create_blank_project("Roads", root.path().to_str().unwrap()).unwrap();
	let mut w = open(&dir);
	let mut r = generator::forest();
	r.pins.clear();
	r.drawings
		.retain(|d| matches!(d.layer.as_str(), "paths" | "ground"));
	for (preset, name) in [("street", "Sidewalk"), ("bridge", "Bridge rail")] {
		let path = r.drawings.iter_mut().find(|d| d.layer == "paths").unwrap();
		path.width = 3.;
		path.road = preset.into();
		let review = preview(&mut w, &r);
		call(&mut w, "apply", review).unwrap();
		let scene = w.backend.session().authored_document();
		assert_eq!(
			scene
				.entities
				.iter()
				.filter(|e| e.name == name && e.collider.is_some())
				.count(),
			2
		);
		assert!(scene.navigation.is_some());
	}
}

#[test]
fn crossroads_applies_curved_streets_and_walkable_inn() {
	let root = tempfile::tempdir().unwrap();
	let dir = compiler::create_blank_project("Crossroads", root.path().to_str().unwrap()).unwrap();
	let mut w = open(&dir);
	let recipe = crossroads();
	let initial = preview(&mut w, &recipe);
	call(&mut w, "apply", initial).unwrap();
	let scene = w.backend.session().authored_document();
	assert!(scene
		.entities
		.iter()
		.any(|e| e.name == "Sidewalks" && e.collider.is_some()));
	assert_eq!(
		scene
			.entities
			.iter()
			.filter(|e| e.name == "Stairs" && e.collider.is_some())
			.count(),
		2
	);
	assert_eq!(
		bridge::water_asset::prepare_scene(&w.asset_root, &scene)
			.unwrap()
			.len(),
		1
	);
	let nav = scene.navigation.as_ref().expect("Crossroads navigation");
	let agent = runtime::npc_navigation::NavigationAgent {
		radius: 0.3,
		height: 1.8,
		max_step: 0.35,
		max_snap_distance: 0.6,
	};
	for goal in [
		[0., 0., -22.],
		[-10., 0.1, -8.],
		[-22., 0.1, -8.],
		[-22., 3.1, -8.],
		[22., 3.1, 8.],
	] {
		assert!(
			nav.mesh()
				.find_path([0., 0., 0.], goal, agent, &HashSet::new())
				.unwrap()
				.is_some(),
			"No route to {goal:?}"
		);
	}
	let repeat = preview(&mut w, &recipe);
	assert_eq!(repeat["added"], 0);
	assert_eq!(repeat["moved"], 0);
	call(&mut w, "view", repeat).unwrap();
	call(&mut w, "close_view", json!({})).unwrap();
}

#[test]
fn village_roads_and_walkable_buildings_apply_in_one_edit() {
	let root = tempfile::tempdir().unwrap();
	let dir = compiler::create_blank_project("Village", root.path().to_str().unwrap()).unwrap();
	let mut w = open(&dir);
	let r = generator::village();
	let before = w.backend.session().authored_document();
	let initial = preview(&mut w, &r);
	call(&mut w, "apply", initial).unwrap();
	let after = w.backend.session().authored_document();
	assert!(after.navigation.is_some());
	let homes: Vec<_> = after
		.entities
		.iter()
		.filter(|e| matches!(e.name.as_str(), "cottage" | "workshop"))
		.collect();
	assert_eq!(homes.len(), 8);
	let nav = after.navigation.as_ref().unwrap();
	let agent = runtime::npc_navigation::NavigationAgent {
		radius: 0.3,
		height: 1.8,
		max_step: 0.35,
		max_snap_distance: 0.6,
	};
	for home in homes {
		assert!(home.has_mesh_component() && home.collider.is_some());
		let [x, _, z] = home.transform.position;
		assert!(
			nav.mesh()
				.find_path([0., 0., 0.], [x, 0.1, z], agent, &HashSet::new())
				.unwrap()
				.is_some(),
			"No walkable entrance to {}, {}",
			x,
			z
		);
		let children: Vec<_> = after
			.entities
			.iter()
			.filter(|e| e.parent.as_ref() == Some(&home.key))
			.collect();
		assert_eq!(children.len(), 7);
		assert_eq!(
			children.iter().filter(|e| e.name == "Front wall").count(),
			2
		);
		assert!(children.iter().all(|e| e.collider.is_some()));
	}
	let repeat = preview(&mut w, &r);
	assert_eq!(repeat["added"], 0);
	assert_eq!(repeat["moved"], 0);
	command(&mut w, Command::Undo);
	assert_eq!(w.backend.session().authored_document(), before);
}

#[test]
fn forest_review_history_reopen_and_regeneration() {
	let root = tempfile::tempdir().unwrap();
	let dir = compiler::create_blank_project("Grove", root.path().to_str().unwrap()).unwrap();
	let mut w = open(&dir);
	let r = generator::forest();
	let before = w.backend.session().authored_document();
	let existing = load_catalog(&w.asset_root).unwrap();
	let result = preview(&mut w, &r);
	assert_eq!(result["tiles"], 2);
	assert!(result["added"].as_u64().unwrap() > 20);
	assert_eq!(w.backend.session().authored_document(), before);
	call(&mut w, "view", result.clone()).unwrap();
	let temp = w.world_review_directory().unwrap().path().to_owned();
	assert!(temp.exists());
	call(&mut w, "close_view", json!({})).unwrap();
	assert!(!temp.exists());
	assert_eq!(load_catalog(&w.asset_root).unwrap(), existing);
	call(&mut w, "apply", result.clone()).unwrap();
	assert!(call(&mut w, "apply", result.clone()).is_err());
	let after = w.backend.session().authored_document();
	assert!(after.organization.world_revision.is_some());
	assert_eq!(
		bridge::terrain_asset::prepare_scene(&w.asset_root, &after)
			.unwrap()
			.len(),
		2
	);
	command(&mut w, Command::Undo);
	assert_eq!(before, w.backend.session().authored_document());
	command(&mut w, Command::Redo);
	assert_eq!(after, w.backend.session().authored_document());
	w.save_all(w.backend.session().revision()).unwrap();
	drop(w);
	let mut w = open(&dir);
	let status = call(&mut w, "status", json!({})).unwrap();
	assert_eq!(status["current"], json!(r));
	for (a, b) in after
		.entities
		.iter()
		.zip(&w.backend.session().authored_document().entities)
	{
		assert_eq!(a, b, "Unexpected difference after reopening {}", a.name);
	}
	let repeat = preview(&mut w, &r);
	assert_eq!(result["placements"], repeat["placements"]);
	for field in ["added", "removed", "moved"] {
		assert_eq!(repeat[field], 0, "{field}");
	}
	let mut modified = r.clone();
	modified.drawings.last_mut().unwrap().reroll += 1;
	let changed = preview(&mut w, &modified);
	call(&mut w, "apply", changed).unwrap();
	command(&mut w, Command::Undo);
	assert_eq!(
		call(&mut w, "status", json!({})).unwrap()["current"],
		json!(r)
	);
}

#[test]
fn sculpt_delta_survives_reopen_undo_and_regeneration_exactly_once() {
	let root = tempfile::tempdir().unwrap();
	let dir = compiler::create_blank_project("Sculpt", root.path().to_str().unwrap()).unwrap();
	let mut w = open(&dir);
	let mut r = generator::forest();
	r.pins.clear();
	r.drawings.retain(|d| d.layer == "ground");
	let initial = preview(&mut w, &r);
	call(&mut w, "apply", initial).unwrap();
	let tiles = |w: &EditorWorkspace| {
		bridge::terrain_asset::prepare_scene(
			&w.asset_root,
			&w.backend.session().authored_document(),
		)
		.unwrap()
	};
	let original = tiles(&w);
	let mut tile = (*original[0].tile).clone();
	let index = tile.columns as usize * 8 + 8;
	Arc::make_mut(&mut tile.heights)[index] += 0.375;
	let expected = tile.heights[index];
	let pending =
		runtime::assets::project_assets::prepare_terrain_revisions(&w.asset_root, &[tile]).unwrap();
	let changed = runtime::editor::TerrainTileRevision {
		key: original[0].entity_key.clone(),
		previous_asset_id: original[0].asset.id.clone(),
		asset_id: pending.entries().next().unwrap().id.clone(),
	};
	let session = w.backend.session();
	let scene = session.active_scene_id().clone();
	let rev = session.revision();
	w.backend
		.publish_terrain_tiles(&scene, rev, vec![], vec![changed], |_| {
			pending.publish().map(|_| ())
		})
		.unwrap();
	let assert_sculpt = |w: &EditorWorkspace| {
		let current = tiles(w);
		let revised = current
			.iter()
			.find(|t| t.entity_key == original[0].entity_key)
			.unwrap();
		assert_eq!(revised.tile.heights[index], expected);
	};
	for _ in 0..2 {
		r.seed += 1;
		let review = preview(&mut w, &r);
		call(&mut w, "apply", review).unwrap();
		assert_sculpt(&w);
		command(&mut w, Command::Undo);
		assert_sculpt(&w);
		command(&mut w, Command::Redo);
		w.save_all(w.backend.session().revision()).unwrap();
		drop(w);
		w = open(&dir);
		assert_sculpt(&w);
	}
}

#[test]
fn cancel_and_stale_review_never_replace_authoring() {
	let root = tempfile::tempdir().unwrap();
	let dir = compiler::create_blank_project("Review", root.path().to_str().unwrap()).unwrap();
	let mut w = open(&dir);
	let r = generator::forest();
	let job = call(&mut w, "preview", json!({"recipe":r})).unwrap();
	call(&mut w, "cancel", job.clone()).unwrap();
	assert!(call(&mut w, "poll", job).is_err());
	let mut result = preview(&mut w, &r);
	result["preview_hash"] = json!("wrong");
	assert!(call(&mut w, "apply", result).is_err());
	let next = preview(&mut w, &r);
	w.scene_warming.invalidate_assets();
	assert!(call(&mut w, "apply", next).is_err());
	assert!(w
		.backend
		.session()
		.authored_document()
		.organization
		.world_revision
		.is_none());
}

#[test]
fn keeping_a_preview_item_stamps_once_and_preserves_it_after_erasing_the_drawing() {
	let root = tempfile::tempdir().unwrap();
	let dir = compiler::create_blank_project("Detached", root.path().to_str().unwrap()).unwrap();
	let mut w = open(&dir);
	let mut r = generator::forest();
	r.pins.clear();
	r.drawings.retain(|d| d.layer == "ground");
	r.drawings.push(generator::Drawing {
		id: "landmark".into(),
		layer: "structures".into(),
		kind: "point".into(),
		points: vec![generator::ControlPoint {
			id: "anchor".into(),
			x: 3.,
			z: 4.,
			..Default::default()
		}],
		..Default::default()
	});
	let initial = preview(&mut w, &r);
	let item: generator::Placement =
		serde_json::from_value(initial["placements"][0].clone()).unwrap();
	r.pins.push(generator::Pin {
		id: item.id.clone(),
		drawing: item.drawing,
		entry: item.entry,
		position: Some(item.position),
		detached: true,
		..Default::default()
	});
	let review = preview(&mut w, &r);
	call(&mut w, "apply", review).unwrap();
	let key = objects::key(&item.id, 0).unwrap();
	for _ in 0..2 {
		assert_eq!(
			w.backend
				.session()
				.authored_document()
				.entities
				.iter()
				.filter(|e| e.key == key)
				.count(),
			1
		);
		r.pins.clear();
		r.drawings.retain(|d| d.layer == "ground");
		let review = preview(&mut w, &r);
		assert_eq!(review["removed"], 0);
		call(&mut w, "apply", review).unwrap();
	}
}
