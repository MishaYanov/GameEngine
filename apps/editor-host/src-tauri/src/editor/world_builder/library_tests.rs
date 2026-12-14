use super::*;
use crate::{project_location::ProjectLocation, test_project::ProjectFixture};
use runtime::{
	asset_catalog::PersistentAsset,
	assets::project_assets::{prepare_primitive, PreparedPrimitive},
	editor::world_builder::{forest, generate, GenerationInput},
	PrimitiveKind,
};
use std::sync::atomic::AtomicBool;

fn open(f: &ProjectFixture) -> EditorWorkspace {
	let location = ProjectLocation::from_manifest(&f.manifest_path()).unwrap();
	EditorWorkspace::open_project_with_notifier(location, || {}).unwrap()
}

fn cube(editor: &EditorWorkspace) -> PersistentAsset {
	match prepare_primitive(
		&editor.asset_root,
		PrimitiveKind::Cube,
		include_bytes!("../../../assets/primitives/cube.glb"),
	)
	.unwrap()
	{
		PreparedPrimitive::Existing(asset) => asset,
		PreparedPrimitive::New(change) => change.publish().unwrap(),
	}
}

#[test]
fn versioned_library_and_design_links_follow_current_saved_snapshots() {
	let fixture = ProjectFixture::new("camera-room");
	let recipe = forest();
	let w = open(&fixture);
	let mut bucket = recipe
		.buckets
		.iter()
		.find(|b| b.id == "trees")
		.unwrap()
		.clone();
	let saved = w
		.world_library_action("save_bucket", json!({"bucket":bucket}))
		.unwrap();
	let request = json!({"recipe":recipe,"tags":["forest"],"description":"Walk through the gate."});
	let world = w
		.world_library_action("save_world", request.clone())
		.unwrap();
	assert!(w.world_library_action("save_world", request).is_err());
	let refs="# Forest\n## Layout\n- [ ] Preserve [[bucket:trees]] [[layer:forest/trees]] [[drawing:forest/woodland]]";
	let check = |markdown: &str| {
		w.builder_design(
			json!({"action":"tasks","kind":"level","id":"test","markdown":markdown}),
			false,
		)
		.unwrap()
	};
	assert_eq!(check(refs)["tasks"][0]["status"], "review");
	assert_eq!(
		check(&refs.replace("woodland", "nope"))["tasks"][0]["status"],
		"blocked"
	);
	assert_eq!(
		check(&refs.replace("bucket:trees", "bucket:../trees"))["tasks"][0]["status"],
		"blocked"
	);
	bucket.entries[0].weight = 9.;
	let edit = json!({"bucket":bucket,"expected_hash":saved["hash"]});
	w.world_library_action("save_bucket", edit.clone()).unwrap();
	assert!(w.world_library_action("save_bucket", edit).is_err());
	assert!(w.world_blueprint_export("forest", "stale").is_err());
	assert!(w.world_recipe_hash("../forest").is_err());
	assert!(w
		.world_library_action("read_bucket", json!({"id":"../trees"}))
		.is_err());
	drop(w);
	let w = open(&fixture);
	let current = w
		.world_library_action("read_world", json!({"id":"forest"}))
		.unwrap();
	assert_eq!(current["hash"], world["hash"]);
	assert_eq!(current["changed_buckets"], json!(["trees"]));
	assert_eq!(current["recipe"], json!(recipe));
	let entries = w.world_library_action("library", json!({})).unwrap();
	assert_eq!(entries["worlds"][0]["tags"][0], "forest");
	assert!(entries["worlds"][0]["thumbnail"].as_array().unwrap().len() > 4);
	let changed = w
		.world_library_action("read_bucket", json!({"id":"trees"}))
		.unwrap();
	assert_eq!(changed["bucket"], json!(bucket));
	assert_eq!(w.backend.session().revision(), 0);
}

#[test]
fn blueprint_reconnects_models_and_meshes_without_changing_placement_seeds() {
	let from = ProjectFixture::new("camera-room");
	let to = ProjectFixture::new("camera-room");
	let w = open(&from);
	let target = open(&to);
	let model = cube(&w);
	let mut recipe = forest();
	recipe.terrain = false;
	recipe.buckets.retain(|b| b.id == "trees");
	recipe.layers.retain(|l| l.id == "trees");
	recipe.drawings.retain(|d| d.layer == "trees");
	recipe.pins.clear();
	let mesh = model.meshes[0].identity.as_ref().unwrap();
	recipe.buckets[0].entries[0].asset = model.id.as_str().into();
	recipe.buckets[0].entries[0].mesh = Some(mesh.id.as_str().into());
	let saved = w
		.world_library_action("save_world", json!({"recipe":recipe}))
		.unwrap();
	let exported = w
		.world_blueprint_export(&recipe.id, saved["hash"].as_str().unwrap())
		.unwrap();
	let missing = target.import_world_blueprint(&exported).unwrap();
	assert_eq!(missing["missing"].as_array().unwrap().len(), 1);
	assert!(target
		.world_library_action("save_world", json!({"recipe":missing["recipe"]}))
		.is_err());
	let destination = cube(&target);
	assert_ne!(model.id, destination.id);
	let loaded = target.import_world_blueprint(&exported).unwrap();
	assert_eq!(loaded["missing"], json!([]));
	assert_eq!(loaded["hash"], "");
	let imported: WorldRecipe = serde_json::from_value(loaded["recipe"].clone()).unwrap();
	assert_ne!(recipe.id, imported.id);
	let rebound = &imported.buckets[0].entries[0];
	assert_eq!(rebound.asset, destination.id.as_str());
	assert_eq!(
		rebound.mesh.as_deref(),
		Some(destination.meshes[0].identity.as_ref().unwrap().id.as_str())
	);
	let input = GenerationInput {
		floors: vec![[-33., -17., 33., 17., 0.]],
		..Default::default()
	};
	let render = |recipe: &WorldRecipe| {
		generate(recipe, &input, &AtomicBool::new(false))
			.unwrap()
			.placements
	};
	let expected = render(&recipe);
	assert!(!expected.is_empty());
	assert_eq!(json!(expected), json!(render(&imported)));
	assert!(target.world_recipe_hash(&imported.id).unwrap().is_none());
	let mut bad: Value = serde_json::from_str(&exported).unwrap();
	bad["dependencies"][0]["path"] = json!("../path.glb");
	assert!(target.import_world_blueprint(&bad.to_string()).is_err());
	bad = serde_json::from_str(&exported).unwrap();
	bad["recipe"]["schema_version"] = json!(2);
	assert!(target.import_world_blueprint(&bad.to_string()).is_err());
}

#[test]
fn design_links_follow_unsaved_applied_world_and_undo() {
	use crate::editor::world_builder::tests::{call, command, open, preview};
	use bridge::editor::EditorCommandDto as Command;
	let root = tempfile::tempdir().unwrap();
	let dir = compiler::create_blank_project("WorldLinks", root.path().to_str().unwrap()).unwrap();
	let mut w = open(&dir);
	let mut world = forest();
	w.world_library_action("save_world", json!({"recipe":world}))
		.unwrap();
	let verify = |w: &EditorWorkspace, link: &str| {
		let markdown = format!("# Woods\n## Layout\n- [ ] Check {link}");
		w.builder_design(
			json!({"action":"tasks","kind":"level","id":"brief","markdown":markdown}),
			false,
		)
		.unwrap()["tasks"][0]["status"]
			.clone()
	};
	let old = "[[bucket:forest/trees]] [[drawing:forest/woodland]]";
	let current="[[bucket:trees]] [[bucket:forest/trees]] [[drawing:forest/new-grove]] [[layer:forest/trees]]";
	assert_eq!(verify(&w, old), "review");
	assert_eq!(verify(&w, current), "blocked");
	world
		.drawings
		.iter_mut()
		.find(|d| d.id == "woodland")
		.unwrap()
		.id = "new-grove".into();
	let review = preview(&mut w, &world);
	call(&mut w, "apply", review).unwrap();
	assert_eq!(verify(&w, old), "blocked");
	assert_eq!(verify(&w, current), "review");
	assert_eq!(verify(&w, "[[bucket:forest/missing]]"), "blocked");
	command(&mut w, Command::Undo);
	assert_eq!(verify(&w, old), "review");
	assert_eq!(verify(&w, current), "blocked");
}

#[test]
fn duplicate_layouts_count_once_and_oversized_input_fails_before_opening_files() {
	let fixture = ProjectFixture::new("camera-room");
	let w = open(&fixture);
	let mut recipe = forest();
	let mut n = 0;
	for bucket in recipe
		.buckets
		.iter_mut()
		.filter(|b| !matches!(b.kind.as_str(), "paths" | "ground"))
	{
		for entry in &mut bucket.entries {
			n += 1;
			entry.asset = format!("layout:source-{n}");
		}
	}
	let mut other = recipe.buckets.last().unwrap().clone();
	other.id = "more".into();
	other.entries = (0..8)
		.map(|i| runtime::editor::world_builder::BucketEntry {
			id: format!("copy{i}"),
			asset: format!("layout:extra-{i}"),
			..Default::default()
		})
		.collect();
	recipe.buckets.push(other);
	assert!(layout_hashes(&w.asset_root, &recipe)
		.unwrap_err()
		.contains("16 distinct"));
	assert!(check_layout_budget(1, LAYOUT_BYTES + 1).is_err());
	for item in recipe.buckets.iter_mut().flat_map(|b| &mut b.entries) {
		item.asset = "layout:shared".into();
	}
	store::write(&w.asset_root, "blueprints", "shared", "test", None).unwrap();
	assert_eq!(layout_hashes(&w.asset_root, &recipe).unwrap().len(), 1);
}

#[test]
fn static_layout_removes_gameplay_and_tracks_a_missing_blueprint() {
	let source = ProjectFixture::new("camera-room");
	let dest = ProjectFixture::new("camera-room");
	let mut editor = open(&source);
	editor
		.game_builder(crate::editor::game_builder::BuilderRequest {
			expected_generation: editor.generation,
			expected_revision: editor.backend.session().revision(),
			action: "save_blueprint".into(),
			data: json!({"id":"courtyard","name":"Court","draft":{"preset":"courtyard"}}),
		})
		.unwrap();
	let draft = load_layout(&editor.asset_root, "courtyard").unwrap();
	assert_eq!(draft.steps, ["map"]);
	assert_eq!(draft.preset, "courtyard");
	assert!(!draft.replace_map);
	let mut recipe = forest();
	recipe
		.buckets
		.iter_mut()
		.find(|b| b.id == "structures")
		.unwrap()
		.entries[0]
		.asset = "layout:courtyard".into();
	let saved = editor
		.world_library_action("save_world", json!({"recipe":recipe}))
		.unwrap();
	let text = editor
		.world_blueprint_export("forest", saved["hash"].as_str().unwrap())
		.unwrap();
	let imported = open(&dest).import_world_blueprint(&text).unwrap();
	assert_eq!(imported["missing"], json!(["layout:courtyard"]));
}
