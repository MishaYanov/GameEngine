use super::*;
use editor::documents::SaveOutcome;

fn rename(workspace: &mut EditorWorkspace, name: &str) {
	run(
		workspace,
		Command::Rename {
			key: "a".into(),
			name: name.into(),
		},
	);
}

fn checkpoint_path(fixture: &Fixture) -> PathBuf {
	fixture
		.0
		.parent()
		.unwrap()
		.join(".engine-draft-recovery.json")
}

fn write_checkpoint(workspace: &mut EditorWorkspace) {
	let candidate = workspace
		.capture_recovery()
		.unwrap()
		.unwrap()
		.stage()
		.unwrap();
	assert!(workspace.publish_recovery(candidate).unwrap());
}

#[test]
fn save_detects_external_edits_and_deletion_before_writing_any_planned_file() {
	let fixture = Fixture::new();
	let manifest = fixture.write_project("scenes/main.json");
	let mut workspace = fixture.open();
	let scene = workspace.scene_path.clone();
	let original_scene = fs::read(&scene).unwrap();
	let original_manifest = fs::read(&manifest).unwrap();
	let mut externally_changed = original_scene.clone();
	externally_changed.push(b' ');
	fs::write(&scene, &externally_changed).unwrap();
	rename(&mut workspace, "Retained edit");
	let mut project = workspace.backend.session().project().clone();
	project.name = "Renamed project".into();
	run(&mut workspace, Command::SetProject { project });
	let revision = workspace.backend.session().revision();
	assert!(workspace
		.save(revision)
		.unwrap_err()
		.contains("changed on disk"));
	let report = workspace.save_all_report(revision).unwrap();
	assert_eq!(report.files[0].outcome, SaveOutcome::Conflict);
	assert_eq!(report.files[1].outcome, SaveOutcome::Blocked);
	assert!(report.snapshot.dirty);
	assert_eq!(fs::read(&scene).unwrap(), externally_changed);
	assert_eq!(fs::read(&manifest).unwrap(), original_manifest);

	fs::write(&scene, &original_scene).unwrap();
	fs::remove_file(&manifest).unwrap();
	assert!(workspace
		.save_project(revision)
		.unwrap_err()
		.contains("changed on disk"));
	let report = workspace.save_all_report(revision).unwrap();
	assert_eq!(report.files[0].outcome, SaveOutcome::Blocked);
	assert_eq!(report.files[1].outcome, SaveOutcome::Conflict);
	assert_eq!(fs::read(&scene).unwrap(), original_scene);

	fs::write(&manifest, &original_manifest).unwrap();
	let report = workspace.save_all_report(revision).unwrap();
	assert!(report
		.files
		.iter()
		.all(|file| file.outcome == SaveOutcome::Written));
	assert!(!report.snapshot.dirty);
}

#[test]
fn register_and_save_as_capture_destination_bytes_and_reject_later_modification() {
	let fixture = Fixture::new();
	fixture.write_project("scenes/main.json");
	let mut workspace = fixture.open();
	let file = fixture.0.join("scenes/registered.json");
	fs::copy(&workspace.scene_path, &file).unwrap();
	let registered = workspace
		.register_scene(
			"scenes/registered.json",
			workspace.backend.session().revision(),
		)
		.unwrap();
	let scene_id = registered
		.scenes
		.iter()
		.find(|s| s.asset_path == "scenes/registered.json")
		.unwrap()
		.id
		.clone();
	run(&mut workspace, Command::SwitchScene { scene_id });
	let mut modified = fs::read(&file).unwrap();
	modified.push(b' ');
	fs::write(&file, &modified).unwrap();
	assert!(workspace
		.save(workspace.backend.session().revision())
		.unwrap_err()
		.contains("changed on disk"));
	assert_eq!(fs::read(&file).unwrap(), modified);
	workspace
		.save_scene_as("scenes/copied.json", workspace.backend.session().revision())
		.unwrap();
	let copied = fixture.0.join("scenes/copied.json");
	let copied_base = fs::read(&copied).unwrap();
	let mut modified_copy = copied_base.clone();
	modified_copy.push(b' ');
	fs::write(&copied, &modified_copy).unwrap();
	assert!(workspace
		.save(workspace.backend.session().revision())
		.unwrap_err()
		.contains("changed on disk"));
	assert_eq!(fs::read(&copied).unwrap(), modified_copy);
	fs::write(&copied, copied_base).unwrap();
	workspace
		.save(workspace.backend.session().revision())
		.unwrap();
}

#[test]
fn checkpoints_restore_unsaved_scenes_and_project_catalog_without_writing_disk() {
	let fixture = Fixture::new();
	let manifest = fixture.write_project("scenes/main.json");
	let mut workspace = fixture.open();
	let scene = workspace.scene_path.clone();
	let original_scene = fs::read(&scene).unwrap();
	let original_manifest = fs::read(&manifest).unwrap();
	rename(&mut workspace, "Draft before recovery");
	let new_scene = SceneId::new("unsaved").unwrap();
	let document = (*workspace.backend.session().authored_document()).clone();
	run(
		&mut workspace,
		Command::AddScene {
			id: new_scene.clone(),
			asset_path: "scenes/new.json".into(),
			document,
		},
	);
	run(
		&mut workspace,
		Command::SwitchScene {
			scene_id: new_scene.clone(),
		},
	);
	rename(&mut workspace, "New scene draft");
	write_checkpoint(&mut workspace);
	drop(workspace);
	assert_eq!(fs::read(&scene).unwrap(), original_scene);
	assert_eq!(fs::read(&manifest).unwrap(), original_manifest);
	assert!(!fixture.0.join("scenes/new.json").exists());

	let mut reopened = fixture.open();
	let offer = reopened.review_recovery().unwrap().unwrap();
	assert!(offer.issue.is_none());
	assert_eq!(offer.files.len(), 3);
	let stale_token = [0; 32];
	assert!(reopened
		.apply_recovery(reopened.backend.session().revision(), stale_token, true)
		.is_err());
	let recovered = reopened
		.apply_recovery(reopened.backend.session().revision(), offer.token, true)
		.unwrap();
	assert!(recovered.project_dirty);
	assert!(recovered.scenes.iter().all(|scene| scene.dirty));
	assert_eq!(recovered.active_scene_id, new_scene);
	assert_eq!(recovered.document.entities[0].name, "New scene draft");
	assert!(!recovered.can_undo);
	assert_eq!(fs::read(&scene).unwrap(), original_scene);
	assert_eq!(fs::read(&manifest).unwrap(), original_manifest);
	assert!(!fixture.0.join("scenes/new.json").exists());
	assert!(
		!reopened
			.save_all(reopened.backend.session().revision())
			.unwrap()
			.dirty
	);
	assert!(!checkpoint_path(&fixture).exists());
}

#[test]
fn recovery_recognizes_an_interrupted_save_whose_scene_already_matches_the_draft() {
	let fixture = Fixture::new();
	fixture.write_project("scenes/main.json");
	let mut workspace = fixture.open();
	rename(&mut workspace, "Scene written before interruption");
	let mut project = workspace.backend.session().project().clone();
	project.name = "Project that remains unsaved".into();
	run(&mut workspace, Command::SetProject { project });
	write_checkpoint(&mut workspace);
	workspace
		.save(workspace.backend.session().revision())
		.unwrap();
	drop(workspace);

	let mut reopened = fixture.open();
	let offer = reopened.review_recovery().unwrap().unwrap();
	assert!(offer.issue.is_none(), "{:?}", offer.issue);
	let recovered = reopened
		.apply_recovery(reopened.backend.session().revision(), offer.token, true)
		.unwrap();
	assert!(recovered.project_dirty);
	assert!(recovered.scenes.iter().all(|scene| !scene.dirty));
	assert_eq!(
		recovered.document.entities[0].name,
		"Scene written before interruption"
	);
	assert_eq!(recovered.project.name, "Project that remains unsaved");
}

#[test]
fn changed_and_wrong_scope_checkpoints_are_preserved_for_explicit_review() {
	let fixture = Fixture::new();
	fixture.write_project("scenes/main.json");
	let mut workspace = fixture.open();
	rename(&mut workspace, "Draft");
	write_checkpoint(&mut workspace);
	let checkpoint = checkpoint_path(&fixture);
	let original = fs::read(&checkpoint).unwrap();
	rename(&mut workspace, "New draft");
	let staged = workspace
		.capture_recovery()
		.unwrap()
		.unwrap()
		.stage()
		.unwrap();
	fs::write(&checkpoint, b"corrupt external recovery file").unwrap();
	assert!(workspace
		.publish_recovery(staged)
		.unwrap_err()
		.contains("requires review"));
	assert_eq!(
		fs::read(&checkpoint).unwrap(),
		b"corrupt external recovery file"
	);
	let offer = workspace.review_recovery().unwrap().unwrap();
	assert!(offer.issue.unwrap().contains("corrupt"));

	let wrong_project = Fixture::new();
	wrong_project.write_project("scenes/main.json");
	fs::write(checkpoint_path(&wrong_project), original).unwrap();
	let mut reopened = wrong_project.open();
	let offer = reopened.review_recovery().unwrap().unwrap();
	assert!(offer.issue.unwrap().contains("different project location"));
	assert!(reopened
		.apply_recovery(reopened.backend.session().revision(), offer.token, true)
		.is_err());
	assert!(
		!reopened
			.apply_recovery(reopened.backend.session().revision(), offer.token, false)
			.unwrap()
			.dirty
	);
	assert!(!checkpoint_path(&wrong_project).exists());
}

#[test]
fn recovery_is_bounded_and_skips_grouped_edits() {
	let fixture = Fixture::new();
	fixture.write_project("scenes/main.json");
	let mut workspace = fixture.open();
	run(
		&mut workspace,
		Command::BeginTransaction {
			label: "drag".into(),
		},
	);
	rename(&mut workspace, "Preview only");
	assert!(workspace.capture_recovery().unwrap().is_none());
	run(&mut workspace, Command::CancelTransaction);
	assert!(workspace.capture_recovery().unwrap().is_none());
	drop(workspace);
	let file = fs::File::create(checkpoint_path(&fixture)).unwrap();
	file.set_len(32 * 1024 * 1024 + 1).unwrap();
	let mut reopened = fixture.open();
	let offer = reopened.review_recovery().unwrap().unwrap();
	assert!(offer.issue.unwrap().contains("byte limit"));
	assert!(reopened
		.apply_recovery(reopened.backend.session().revision(), offer.token, true)
		.is_err());
	drop(file);
	assert!(
		!reopened
			.apply_recovery(reopened.backend.session().revision(), offer.token, false)
			.unwrap()
			.dirty
	);
	assert!(!checkpoint_path(&fixture).exists());
}

#[test]
fn missing_clean_catalog_scene_prevents_manifest_publication() {
	let (fixture, _, _) = two_scene_project();
	let mut workspace = fixture.open();
	let manifest = fs::read(&workspace.project_path).unwrap();
	let main = fs::read(&workspace.scene_path).unwrap();
	let mut project = workspace.backend.session().project().clone();
	let missing = project
		.scenes
		.iter()
		.find(|entry| entry.id() != &project.startup_scene_id)
		.unwrap()
		.asset_path()
		.to_owned();
	fs::remove_file(fixture.0.join(&missing)).unwrap();
	project.name = "Must remain in memory".into();
	run(&mut workspace, Command::SetProject { project });
	rename(&mut workspace, "Must remain unsaved");
	let report = workspace
		.save_all_report(workspace.backend.session().revision())
		.unwrap();
	assert!(report.snapshot.dirty && report.snapshot.project_dirty);
	assert!(report
		.files
		.iter()
		.any(|file| file.path == missing && file.outcome == SaveOutcome::Conflict));
	assert!(report
		.files
		.iter()
		.any(|file| file.path == "project.json" && file.outcome == SaveOutcome::Blocked));
	assert_eq!(fs::read(&workspace.project_path).unwrap(), manifest);
	assert_eq!(fs::read(&workspace.scene_path).unwrap(), main);
}

#[test]
fn grouped_clear_recovers_when_only_the_first_cell_was_saved() {
	use runtime::{
		asset_catalog::AssetId,
		editor::{trail::TrailDraft, world_edit::WorldClearDraft},
		project::WorldRegion,
		scene_data::{ColliderData, FoliageInstance},
	};
	let fixture = Fixture::new();
	let manifest = fixture.write_project("scenes/main.json");
	let mut base = runtime::scene_io::load_data(&fixture.0.join("scenes/main.json"))
		.unwrap()
		.data;
	let mut project =
		runtime::project::ProjectData::from_json(&fs::read_to_string(&manifest).unwrap()).unwrap();
	let world = project.startup_scene_id.clone();
	let cells = [SceneId::new("west").unwrap(), SceneId::new("east").unwrap()];
	let oak_asset = AssetId::generate();
	let mut documents = Vec::new();
	for (index, id) in cells.iter().enumerate() {
		let min_x = index as f32 * 50.;
		let path = format!("scenes/{}.json", id.as_str());
		let mut cell = base.clone();
		cell.entities[0].key = EntityKey::new(format!("{}-anchor", id.as_str())).unwrap();
		let tree = |name: &str, z: f32, brush: bool| {
			let mut entity = EntityData::new(
				EntityKey::new(format!("{}-{name}", id.as_str())).unwrap(),
				name,
				"models/triangle.glb",
			);
			entity.transform.position = [min_x + 25., 0., z];
			entity.foliage_instance = brush.then_some(FoliageInstance { seed: 13 });
			entity
		};
		cell.entities.push(tree("painted", 4., true));
		cell.entities.push(tree("decorated", 4., false));
		cell.entities.push(tree("outside", 12., true));
		cell.entities
			.push(tree("oak", 4., true).with_asset_id(Some(oak_asset.clone())));
		documents.push((id.clone(), cell.clone()));
		fs::write(fixture.0.join(&path), cell.to_json().unwrap()).unwrap();
		project
			.scenes
			.insert(SceneDescriptor::new(id.clone(), &path).unwrap())
			.unwrap();
		project.world_regions.push(WorldRegion {
			world: world.clone(),
			scene: id.clone(),
			bounds: runtime::project::RegionBounds {
				min: [min_x, -10., 0.],
				max: [min_x + 50., 10., 50.],
			},
			preload_distance: 30.,
			release_distance: 50.,
		});
	}
	base.entities[0].transform.position = [50., -1., 25.];
	base.entities[0].collider = Some(ColliderData::Box {
		half_extents: [60., 1., 30.],
		offset: [0.; 3],
		interaction: Default::default(),
	});
	let trail = TrailDraft {
		world_id: world.clone(),
		object_key: None,
		name: "Crossing".to_owned(),
		points: vec![[10., 0., 4.], [90., 0., 4.]],
		width_metres: 2.,
		foliage_clearance_metres: 3.,
	};
	let engine = runtime::EngineBuilder::new(base.clone(), project.clone())
		.with_scenes(documents)
		.build()
		.unwrap();
	let plan = engine.session().preview_world_trail(0, &trail).unwrap();
	let trail_path = format!("models/authored-trails/{}.glb", "a".repeat(64));
	fs::create_dir(fixture.0.join("models/authored-trails")).unwrap();
	fs::write(fixture.0.join(&trail_path), plan.glb(&trail).unwrap()).unwrap();
	let trail_key = EntityKey::new("crossing").unwrap();
	base.entities
		.push(EntityData::new(trail_key.clone(), &trail.name, trail_path));
	fs::write(fixture.0.join("scenes/main.json"), base.to_json().unwrap()).unwrap();
	fs::write(&manifest, project.to_json().unwrap()).unwrap();
	let mut workspace = fixture.open();
	run(
		&mut workspace,
		Command::SwitchScene {
			scene_id: cells[0].clone(),
		},
	);
	let draft = WorldClearDraft {
		world: world.clone(),
		points_xz: vec![[10., 4.], [90., 4.]],
		width_metres: 10.,
		cell_ids: None,
		keep_asset_ids: vec![oak_asset.clone()],
	};
	let revision = workspace.backend.session().revision();
	let plan = workspace
		.backend
		.session()
		.preview_world_clear(revision, &draft)
		.unwrap();
	assert_eq!(plan.cells.len(), 2);
	assert_eq!(plan.protected, 2);
	assert!(plan.cells.iter().all(|cell| cell.removals.len() == 1));
	assert!(workspace
		.backend
		.apply_world_clear(revision - 1, &draft)
		.is_err());
	let generation = workspace.generation;
	let make_request = |request_id: &str, revision, scoped_cells: &[SceneId]| {
		serde_json::from_value(serde_json::json!({
			"workspace_generation": generation,
			"revision": revision,
			"request_id": request_id,
			"targets": [],
			"operation": {
				"kind": "thin_foliage",
				"world": world,
				"cell_ids": scoped_cells,
				"trail_key": trail_key,
				"within_metres": 5,
				"keep_asset_ids": [oak_asset]
			}
		}))
			.unwrap()
	};
	let preview = workspace
		.preview_agent_proposal(make_request("west-only", revision, &cells[..1]))
		.unwrap();
	let preview = serde_json::to_value(preview).unwrap();
	assert_eq!(preview["world_clear"]["cells"].as_array().unwrap().len(), 1);
	assert_eq!(preview["world_clear"]["cells"][0]["scene_id"], "west");
	assert_eq!(
		preview["world_clear"]["cells"][0]["removals"][0]["display_name"],
		"painted"
	);
	assert_eq!(preview["world_clear"]["protected"], 1);
	let request_id = "both-cells";
	let approval = || {
		serde_json::from_value(serde_json::json!({
			"workspace_generation": generation,
			"request_id": request_id
		}))
			.unwrap()
	};
	workspace
		.preview_agent_proposal(make_request(request_id, revision, &cells))
		.unwrap();
	for id in &cells {
		assert_eq!(
			workspace
				.backend
				.session()
				.scene_document(id)
				.unwrap()
				.entities
				.len(),
			5
		);
	}
	let (approved, _) = workspace.approve_agent_proposal(approval()).unwrap();
	assert_eq!(serde_json::to_value(approved).unwrap()["changed"], 2);
	for id in &cells {
		assert_eq!(
			workspace
				.backend
				.session()
				.scene_document(id)
				.unwrap()
				.entities
				.len(),
			4
		);
	}

	// Exercise undo while editing a different cell from the initiating cell.
	run(
		&mut workspace,
		Command::SwitchScene {
			scene_id: cells[1].clone(),
		},
	);
	run(&mut workspace, Command::Undo);
	for id in &cells {
		assert_eq!(
			workspace
				.backend
				.session()
				.scene_document(id)
				.unwrap()
				.entities
				.len(),
			5
		);
	}
	run(&mut workspace, Command::Redo);
	assert!(!checkpoint_path(&fixture).exists());
	workspace
		.save(workspace.backend.session().revision())
		.unwrap();
	assert!(checkpoint_path(&fixture).exists());
	drop(workspace);

	// Simulate closing the process between the two cell writes.
	let mut reopened = fixture.open();
	let offer = reopened.review_recovery().unwrap().unwrap();
	assert!(offer.issue.is_none(), "{:?}", offer.issue);
	assert_eq!(offer.files.len(), 2);
	let revision = reopened.backend.session().revision();
	let recovered = reopened
		.apply_recovery(revision, offer.token, true)
		.unwrap();
	assert!(recovered
		.scenes
		.iter()
		.any(|scene| scene.id == cells[1] && scene.dirty));
	for id in &cells {
		let scene = reopened.backend.session().scene_document(id).unwrap();
		assert_eq!(scene.entities.len(), 4);
		assert!(!scene.entities.iter().any(|entity| entity.name == "painted"));
	}
	reopened
		.save_all(reopened.backend.session().revision())
		.unwrap();
	assert!(!checkpoint_path(&fixture).exists());

	// Publish the current remaining crowns under a safe content-addressed model path.
	run(
		&mut reopened,
		Command::SwitchScene {
			scene_id: world.clone(),
		},
	);
	let request = editor::world_canopy::WorldCanopyRequest {
		world: world.clone(),
		cell: cells[0].clone(),
		expected_revision: reopened.backend.session().revision(),
		expected_generation: reopened.generation,
	};
	let capture = || {
		reopened
			.capture_canopies(&world, Some(&cells[0]))
			.unwrap()
			.build()
			.unwrap()
	};
	let unchanged = capture();
	let candidate = capture();
	let mut stale_request = request.clone();
	stale_request.expected_revision -= 1;
	assert!(reopened
		.apply_canopy_candidate(&stale_request, unchanged)
		.is_err());
	assert!(reopened.backend.session().project().world_lods.is_empty());
	reopened
		.apply_canopy_candidate(&request, candidate)
		.unwrap();

	let project = reopened.backend.session().project();
	let canopy = &project.world_lods[0];
	assert!(canopy.canopy_hidden(&[cells[0].clone()]));
	assert!(!canopy.canopy_hidden(&[cells[1].clone()]));
	let world_document = reopened.backend.session().scene_document(&world).unwrap();
	let proxy = world_document
		.entities
		.iter()
		.find(|entity| entity.key == canopy.proxy)
		.unwrap();
	assert!(!proxy.collision_enabled);
	assert!(fixture.0.join(&proxy.model_path).is_file());
	let statuses = reopened
		.capture_canopies(&world, None)
		.unwrap()
		.statuses()
		.unwrap();
	let output = serde_json::to_value(statuses).unwrap();
	assert_eq!(output[0]["scene_id"], "east");
	assert_eq!(output[0]["state"], "missing");
	assert_eq!(output[1]["scene_id"], "west");
	assert_eq!(output[1]["state"], "current");
	assert_eq!(output[1]["placement_count"], 2);

	// The Agent takes the brush review's exact placements through the same native apply.
	use runtime::assets::project_assets::{prepare_primitive, PreparedPrimitive};
	let model = fs::read(fixture.0.join("models/triangle.glb")).unwrap();
	let prepared = prepare_primitive(&fixture.0, runtime::PrimitiveKind::Cube, &model).unwrap();
	let approved_asset = match prepared {
		PreparedPrimitive::Existing(asset) => asset,
		PreparedPrimitive::New(change) => {
			change.publish_new_with(|asset| Ok(asset.clone())).unwrap()
		}
	};
	run(
		&mut reopened,
		Command::SwitchScene {
			scene_id: cells[0].clone(),
		},
	);
	let generation = reopened.generation;
	let revision = reopened.backend.session().revision();
	let draft = serde_json::json!({
		"scene_id": cells[0],
		"center_xz": [25, 25],
		"radius_metres": 5,
		"operation": {
			"kind": "paint",
			"seed": 23,
			"count": 3,
			"minimum_spacing_metres": 1,
			"scale_range": [1, 1],
			"yaw_range_degrees": [0, 0],
			"trunk_collider": false,
			"palette": [{"asset_id": approved_asset.id, "weight": 1}]
		}
	});
	let mut request = draft.clone();
	request["expected_generation"] = generation.into();
	request["expected_revision"] = revision.into();
	let request = serde_json::from_value(request).unwrap();
	let brush = serde_json::to_value(reopened.preview_foliage(&request).unwrap()).unwrap();
	let reviewed_token = brush["preview_hash"].as_str().unwrap();
	let proposal_request = |hash: &str| {
		serde_json::from_value(serde_json::json!({
			"workspace_generation": generation,
			"revision": revision,
			"request_id": "paint-west",
			"targets": [],
			"operation": { "kind": "place_foliage", "draft": draft, "preview_hash": hash }
		}))
			.unwrap()
	};
	assert!(reopened
		.preview_agent_proposal(proposal_request(&"0".repeat(64)))
		.is_err());
	let proposal = reopened
		.preview_agent_proposal(proposal_request(reviewed_token))
		.unwrap();
	let preview = serde_json::to_value(proposal).unwrap();
	assert_eq!(
		preview["foliage_placement"]["placements"],
		brush["placements"]
	);
	assert_eq!(
		reopened
			.backend
			.session()
			.authored_document()
			.entities
			.len(),
		4
	);
	let approval = serde_json::from_value(serde_json::json!({
		"workspace_generation": generation,
		"request_id": "paint-west"
	}))
		.unwrap();
	let (receipt, _) = reopened.approve_agent_proposal(approval).unwrap();
	assert_eq!(serde_json::to_value(receipt).unwrap()["changed"], 3);
	let authored = reopened.backend.session().authored_document();
	let new_positions: Vec<_> = authored
		.entities
		.iter()
		.filter(|item| item.asset_id.as_ref() == Some(&approved_asset.id))
		.map(|item| serde_json::to_value(item.transform.position).unwrap())
		.collect();
	let planned_positions: Vec<_> = brush["placements"]
		.as_array()
		.unwrap()
		.iter()
		.map(|item| item["position"].clone())
		.collect();
	assert_eq!(new_positions, planned_positions);
	run(&mut reopened, Command::Undo);
	assert_eq!(
		reopened
			.backend
			.session()
			.authored_document()
			.entities
			.len(),
		4
	);
}
