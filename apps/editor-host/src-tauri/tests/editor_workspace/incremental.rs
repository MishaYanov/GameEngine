use super::*;

#[test]
fn navigation_update_survives_workspace_save_and_player_staging() {
	use runtime::npc_navigation::{
		NAVIGATION_SCHEMA_VERSION, NavigationBake, SceneNavigation, WalkableCell,
	};
	let fixture = Fixture::new();
	let mut workspace = fixture.open();
	let source = NavigationBake {
		schema_version: NAVIGATION_SCHEMA_VERSION,
		cells: vec![WalkableCell {
			id: EntityKey::new("hall").unwrap(),
			min: [-2.0, -2.0],
			max: [2.0, 2.0],
			floor_y: 0.0,
			ceiling_y: 3.0,
			surface: None,
		}],
		gates: Vec::new(),
		followers: Vec::new(),
	};
	let update = incremental(
		&mut workspace,
		Command::SetSceneNavigation {
			navigation: Some(SceneNavigation::new(source.clone()).unwrap()),
		},
	);
	let wire = serde_json::to_value(&update).unwrap();
	assert_eq!(wire["receipt"]["changes"]["navigation_changed"], true);
	assert_eq!(
		wire["snapshot"]["document"]["navigation"],
		serde_json::to_value(&source).unwrap()
	);
	workspace
		.save_all(workspace.backend.session().revision())
		.unwrap();
	let reopened = fixture.open();
	assert_eq!(
		reopened
			.backend
			.session()
			.authored_document()
			.navigation
			.as_ref()
			.unwrap()
			.source(),
		&source
	);
	let prepared = reopened
		.prepare_build(reopened.backend.session().revision())
		.unwrap();
	let output = fixture.0.parent().unwrap().join("compiled-navigation");
	fs::create_dir(&output).unwrap();
	let staged = compiler::stage_prepared_project(&prepared, output.to_str().unwrap()).unwrap();
	let disk =
		runtime::scene_io::load_data(&staged.path().join("assets/scenes/main.json")).unwrap();
	assert_eq!(disk.data.navigation.as_ref().unwrap().source(), &source);
}

#[test]
fn bulk_mesh_setup_survives_incremental_update_save_and_player_staging() {
	let fixture = Fixture::new();
	let source = fixture.0.join("scenes/main.json");
	let mut scene = runtime::scene_io::load_data(&source).unwrap().data;
	scene.entities.push(EntityData::new(
		EntityKey::new("b").unwrap(),
		"Second",
		"models/triangle.glb",
	));
	fs::write(&source, scene.to_json().unwrap()).unwrap();
	let mut workspace = fixture.open();
	workspace
		.backend
		.set_model_bounds(
			"models/triangle.glb".into(),
			0,
			runtime::Bounds3::new([-1.0; 3], [1.0; 3]).unwrap(),
		)
		.unwrap();
	let keys: Vec<_> = ["a", "b"]
		.into_iter()
		.map(|key| EntityKey::new(key).unwrap())
		.collect();
	let _ = incremental(
		&mut workspace,
		Command::Select {
			keys: vec!["a".into(), "b".into()],
		},
	);
	let client = workspace.backend.snapshot().unwrap();
	let update = incremental(
		&mut workspace,
		Command::SetupSelectedMeshes {
			keys: keys.clone(),
			base_color: Some([0.2, 0.3, 0.4]),
			add_missing_colliders: false,
		},
	);
	let EditorCommandUpdateDto::Delta { entities, .. } = &update else {
		panic!("Expected a two-mesh delta for color changes");
	};
	assert_eq!(entities.len(), 2);
	let client = apply_incremental(client, &update);
	let update = incremental(
		&mut workspace,
		Command::SetupSelectedMeshes {
			keys,
			base_color: None,
			add_missing_colliders: true,
		},
	);
	let EditorCommandUpdateDto::Snapshot { receipt, .. } = &update else {
		panic!("Expected a full snapshot for a collider topology change");
	};
	assert!(receipt.changes.topology_changed);
	let edited = apply_incremental(client, &update).document;
	for entity in &edited.entities {
		if entity.model_path == "models/triangle.glb" {
			assert_eq!(
				entity.material.as_ref().unwrap().base_color_factor,
				[0.2, 0.3, 0.4, 1.0]
			);
			assert!(matches!(
				entity.collider,
				Some(runtime::scene_data::ColliderData::OrientedBox { .. })
			));
		}
	}
	workspace
		.save_all(workspace.backend.session().revision())
		.unwrap();
	let reopened = fixture.open();
	assert_eq!(
		reopened.backend.session().authored_document().entities,
		edited.entities
	);
	let prepared = reopened
		.prepare_build(reopened.backend.session().revision())
		.unwrap();
	let output = fixture.0.parent().unwrap().join("staged-mesh-setup");
	fs::create_dir(&output).unwrap();
	let staged = compiler::stage_prepared_project(&prepared, output.to_str().unwrap()).unwrap();
	let saved =
		runtime::scene_io::load_data(&staged.path().join("assets/scenes/main.json")).unwrap();
	assert_eq!(saved.data.entities, edited.entities);
}

#[test]
fn folder_changes_roundtrip_without_a_render_change_and_can_clear_the_last_folder() {
	let fixture = Fixture::new();
	let mut workspace = fixture.open();
	let mut client = workspace.backend.snapshot().unwrap();
	let update = incremental(
		&mut workspace,
		Command::CreateFolder {
			name: "Floor".into(),
			parent: None,
		},
	);
	let EditorCommandUpdateDto::Delta {
		receipt,
		entities,
		organization: Some(organization),
		..
	} = &update
	else {
		panic!("expected an organization-only patch");
	};
	assert!(receipt.organization_changed);
	assert!(receipt.changes.is_empty());
	assert_eq!(receipt.affected_scenes, [client.active_scene_id.clone()]);
	assert!(entities.is_empty());
	let id = organization.folders[0].id.clone();
	client = apply_incremental(client, &update);
	for command in [
		Command::MoveRootsToFolder {
			roots: vec![EntityKey::new("a").unwrap()],
			folder: Some(id.clone()),
		},
		Command::RemoveFolder { id },
		Command::Undo,
		Command::Redo,
	] {
		let update = incremental(&mut workspace, command);
		let wire = serde_json::to_value(&update).unwrap();
		assert_eq!(wire["receipt"]["organization_changed"], true);
		assert!(wire["organization"]["folders"].is_array());
		assert!(wire["organization"]["root_membership"].is_object());
		let update = serde_json::from_value(wire).unwrap();
		client = apply_incremental(client, &update);
		assert_eq!(
			serde_json::to_value(&client).unwrap(),
			serde_json::to_value(workspace.backend.snapshot().unwrap()).unwrap()
		);
	}
	assert!(client.document.organization.is_empty());
	assert!(!client.dirty);
}

#[test]
fn incremental_commands_match_snapshots_through_edit_history_and_play() {
	let fixture = Fixture::new();
	let mut workspace = fixture.open();
	let mut client = workspace.backend.snapshot().unwrap();
	let mut camera = client.document.camera.clone();
	camera.position[0] += 2.0;
	let commands = vec![
		Command::Select {
			keys: vec!["a".into()],
		},
		Command::Rename {
			key: "a".into(),
			name: "Renamed".into(),
		},
		Command::TranslateSelection {
			delta: [1.0, 0.0, 0.0],
			snap: false,
		},
		Command::SetCamera { camera },
		Command::UpsertLight {
			light: runtime::scene_data::LightData {
				key: EntityKey::new("sun").unwrap(),
				name: "Sun".into(),
				kind: runtime::scene_data::LightKind::Directional,
				position: [0.0; 3],
				direction: [0.0, -1.0, 0.0],
				color: [1.0; 3],
				intensity: 1.0,
				range: 10.0,
				spot: None,
			},
		},
		Command::RemoveLight { key: "sun".into() },
		Command::BeginTransaction {
			label: "Drag".into(),
		},
		Command::TranslateSelection {
			delta: [2.0, 0.0, 0.0],
			snap: false,
		},
		Command::CancelTransaction,
		Command::Undo,
		Command::Redo,
		Command::DuplicateSelection {
			offset: [1.0, 0.0, 0.0],
		},
		Command::DeleteSelection,
		Command::Undo,
		Command::StartPlay,
		Command::StopPlay,
	];
	for command in commands {
		let update = incremental(&mut workspace, command);
		// The actual JSON contract must survive transport as well as the Rust enum.
		let wire = serde_json::to_vec(&update).unwrap();
		let update = serde_json::from_slice(&wire).unwrap();
		client = apply_incremental(client, &update);
		assert_eq!(
			serde_json::to_value(&client).unwrap(),
			serde_json::to_value(workspace.backend.snapshot().unwrap()).unwrap()
		);
	}
}

#[test]
fn incremental_selection_and_rename_payloads_do_not_scale_with_scene_size() {
	let fixture = Fixture::new();
	let mut workspace = fixture.open();
	let mut data = (*workspace.backend.session().authored_document()).clone();
	for index in 0..1000 {
		let mut entity = data.entities[0].clone();
		entity.key = EntityKey::new(format!("extra-{index}")).unwrap();
		data.entities.push(entity);
	}
	let project = workspace.backend.session().project().clone();
	workspace.backend = runtime::Engine::new(data, project).unwrap();
	let full_bytes = serde_json::to_vec(&workspace.backend.snapshot().unwrap())
		.unwrap()
		.len();
	for command in [
		Command::Select {
			keys: vec!["a".into()],
		},
		Command::Rename {
			key: "a".into(),
			name: "Small update".into(),
		},
		Command::Rename {
			key: "a".into(),
			name: "Small update".into(),
		},
	] {
		let update = incremental(&mut workspace, command);
		let EditorCommandUpdateDto::Delta { entities, .. } = &update else {
			panic!("expected compact update")
		};
		assert!(entities.len() <= 1);
		let bytes = serde_json::to_vec(&update).unwrap().len();
		assert!(bytes < 4096, "compact update was {bytes} bytes");
		assert!(bytes * 20 < full_bytes);
	}
}

#[test]
fn incremental_structural_and_project_changes_resync_and_conflicts_preserve_state() {
	let fixture = Fixture::new();
	let mut workspace = fixture.open();
	incremental(
		&mut workspace,
		Command::Select {
			keys: vec!["a".into()],
		},
	);
	let update = incremental(
		&mut workspace,
		Command::DuplicateSelection {
			offset: [1.0, 0.0, 0.0],
		},
	);
	assert!(matches!(update, EditorCommandUpdateDto::Snapshot { .. }));
	let mut project = workspace.backend.session().project().clone();
	project.name = "New name".into();
	assert!(matches!(
		incremental(&mut workspace, Command::SetProject { project }),
		EditorCommandUpdateDto::Snapshot { .. }
	));
	let before = serde_json::to_value(workspace.backend.snapshot().unwrap()).unwrap();
	let error = workspace
		.execute_incremental(EditorCommandRequest {
			expected_revision: 0,
			command: Command::DeleteSelection,
		})
		.unwrap_err();
	assert_eq!(error.code, runtime::BackendErrorCode::Conflict);
	assert_eq!(
		before,
		serde_json::to_value(workspace.backend.snapshot().unwrap()).unwrap()
	);
}
