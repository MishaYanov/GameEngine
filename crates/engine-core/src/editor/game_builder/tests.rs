use super::*;
use crate::{
	command::{EditorCommandDto as Command, EditorCommandRequest},
	input::InputActionMap,
	scene_data::{CURRENT_SCHEMA_VERSION, TransformData},
};

fn empty() -> SceneData {
	SceneData {
		schema_version: CURRENT_SCHEMA_VERSION,
		bindings: Default::default(),
		entities: Vec::new(),
		camera: Default::default(),
		default_game_camera: None,
		environment: Default::default(),
		navigation: None,
		lights: Vec::new(),
		organization: Default::default(),
	}
}

fn session() -> EditorSession {
	EditorSession::new(empty()).unwrap()
}

fn command(editor: &mut EditorSession, command: Command) {
	editor
		.execute_command(EditorCommandRequest {
			expected_revision: editor.revision(),
			command,
		})
		.unwrap();
}

fn apply(editor: &mut EditorSession, draft: &GameBuilderDraft, cube: &AssetId) {
	editor
		.apply_game_builder(editor.revision(), draft, Some(cube.clone()))
		.unwrap();
}

#[test]
fn essentials_are_reviewable_undoable_repeatable_and_playable() {
	let mut editor = session();
	let original = editor.project_document();
	let draft = GameBuilderDraft::default();
	let asset = AssetId::generate();
	let review = editor.preview_game_builder(0, &draft).unwrap();
	assert_eq!(editor.preview_game_builder(0, &draft).unwrap(), review);
	assert!(
		review.status.player
			&& review.status.camera
			&& review.status.spawn
			&& review.status.map
			&& review.status.lighting
			&& review.status.input
	);
	assert!(editor.authored_document().entities.is_empty());
	apply(&mut editor, &draft, &asset);
	assert_eq!(editor.revision(), 1);
	let scene = editor.authored_document();
	assert_eq!(review.created, scene.entities.len());
	assert!(editor.game_builder_status().spawn);
	let key = scene.local_player().unwrap().key.clone();
	assert_eq!(scene.camera.first_person.as_ref().unwrap().target, key);
	assert!(editor.preview_game_builder(0, &draft).is_err());
	let no_changes = editor
		.preview_game_builder(editor.revision(), &draft)
		.unwrap();
	assert_eq!(
		(no_changes.created, no_changes.updated, no_changes.removed),
		(0, 0, 0)
	);
	apply(&mut editor, &draft, &asset);
	assert_eq!(editor.revision(), 1);
	command(&mut editor, Command::Undo);
	assert_eq!(*editor.authored_document(), empty());
	assert_eq!(editor.project_document(), original);
	command(&mut editor, Command::Redo);
	assert_eq!(editor.authored_document(), scene);
	let reloaded = SceneData::from_json(&scene.to_json().unwrap()).unwrap();
	let mut editor =
		EditorSession::for_project(reloaded, (*editor.project_document()).clone()).unwrap();
	assert!(editor.game_builder_status().spawn);
	let reapply = editor
		.preview_game_builder(editor.revision(), &draft)
		.unwrap();
	assert_eq!(
		(reapply.created, reapply.updated, reapply.removed),
		(0, 0, 0)
	);
	command(&mut editor, Command::StartPlay);
	assert!(
		editor
			.preview_game_builder(editor.revision(), &draft)
			.is_err()
	);
	editor
		.set_game_keyboard_input_from_codes(&["KeyW".to_owned()].into())
		.unwrap();
	editor.tick(1. / 60.).unwrap();
	let playing = editor.play_simulation().unwrap().world().data();
	assert!(playing.local_player().unwrap().transform.position[2] < 0.);
	command(&mut editor, Command::StopPlay);
	assert_eq!(
		editor.data.local_player().unwrap().transform.position[2],
		0.
	);
}

#[test]
fn existing_actor_and_camera_are_adopted_without_replacing_other_bindings() {
	let mut original = empty();
	let key = EntityKey::generate();
	original.entities.push(EntityData::new(
		key.clone(),
		"Existing",
		"models/existing.glb",
	));
	let camera = operations::create_camera(&mut original).unwrap();
	let mut editor = EditorSession::new(original).unwrap();
	let cube = AssetId::generate();
	let draft = GameBuilderDraft {
		player_key: Some(key.clone()),
		walk_speed: 5.5,
		fov_degrees: 85.,
		yaw_degrees: 42.,
		jump_key: Key::J,
		movement: Some(MovementBindings::ARROWS),
		..Default::default()
	};
	apply(&mut editor, &draft, &cube);
	assert_eq!(editor.data.default_game_camera, Some(camera));
	let current = editor.game_builder_current();
	assert_eq!(current.player_key, Some(key));
	assert_eq!(current.walk_speed, 5.5);
	assert_eq!(current.jump_key, Key::J);
	assert_eq!(current.movement, Some(MovementBindings::ARROWS));
	assert!((current.fov_degrees - 85.).abs() < 0.01);
	assert!((current.yaw_degrees - 42.).abs() < 0.01);
	let player_only = GameBuilderDraft {
		steps: vec!["player".into()],
		walk_speed: 6.,
		..Default::default()
	};
	apply(&mut editor, &player_only, &cube);
	assert_eq!(editor.game_builder_current().jump_key, Key::J);
	assert_eq!(editor.game_builder_current().walk_speed, 6.);
}

#[test]
fn all_presets_support_safe_spawn_and_explicit_replacement() {
	let mut editor = session();
	let asset = AssetId::generate();
	for preset in ["room", "platform", "courtyard", "course", "connected"] {
		let draft = GameBuilderDraft {
			preset: preset.into(),
			origin: [12., 3., -8.],
			rotation_degrees: 35.,
			scale: 1.2,
			..Default::default()
		};
		if preset != "room" {
			assert!(
				editor
					.preview_game_builder(editor.revision(), &draft)
					.unwrap_err()
					.contains("Replace Map")
			);
		}
		let draft = GameBuilderDraft {
			replace_map: true,
			..draft
		};
		apply(&mut editor, &draft, &asset);
		let point = actor::feet(editor.data.local_player().unwrap());
		assert!(point.distance(Vec3::from_array(draft.origin)) < 0.01);
		assert_eq!(
			editor
				.data
				.entities
				.iter()
				.filter(|entity| entity.name == "Floor")
				.count(),
			1
		);
	}
}

#[test]
fn sketch_merges_adjacent_geometry_and_transforms_start_markers() {
	let mut editor = session();
	let draft = GameBuilderDraft {
		preset: "sketch".into(),
		grid: vec!["www".into(), "sfg".into(), "oen".into()],
		origin: [5., 0., 1.],
		rotation_degrees: 90.,
		..Default::default()
	};
	let cube = AssetId::generate();
	apply(&mut editor, &draft, &cube);
	for name in [
		"Floor",
		"Wall",
		"NPC marker",
		"Objective marker",
		"Entrance",
		"Start point",
		"Obstacle",
	] {
		assert_eq!(
			editor
				.data
				.entities
				.iter()
				.filter(|e| e.name == name)
				.count(),
			1
		);
	}
	assert!(
		actor::feet(editor.data.local_player().unwrap()).distance(Vec3::new(5., 0., 3.)) < 0.01
	);
	let blocked = GameBuilderDraft {
		steps: vec!["spawn".into()],
		spawn: [3., 0., 1.],
		..Default::default()
	};
	assert!(
		editor
			.preview_game_builder(editor.revision(), &blocked)
			.is_err()
	);
	assert!(
		editor
			.preview_game_builder(
				editor.revision(),
				&GameBuilderDraft {
					spawn: [120., 0., 120.],
					..blocked
				}
			)
			.is_err()
	);
}

#[test]
fn capture_and_import_preserve_relative_positions_and_remap_parent_keys() {
	let mut data = empty();
	let anchor = EntityKey::generate();
	data.entities.push(
		EntityData::new(anchor.clone(), "Plinth", "models/base.glb").with_transform(
			TransformData {
				position: [2., 0., 1.],
				..Default::default()
			},
		),
	);
	data.entities.push(
		EntityData::new(EntityKey::generate(), "Top", "models/lamp.glb")
			.with_parent(Some(anchor.clone()))
			.with_transform(TransformData {
				position: [0., 3., 1.],
				..Default::default()
			}),
	);
	let mut source = EditorSession::new(data).unwrap();
	command(
		&mut source,
		Command::Select {
			keys: vec![anchor.as_str().into()],
		},
	);
	let objects = source.capture_game_builder_layout().unwrap();
	assert_eq!(objects.len(), 2);
	assert_eq!(objects[1].parent, Some(0));
	let draft = GameBuilderDraft {
		preset: "selection".into(),
		steps: vec!["map".into()],
		origin: [6., 0., 5.],
		objects,
		..Default::default()
	};
	assert!(!draft.needs_cube());
	let mut target = session();
	let bytes = serde_json::to_vec(&draft).unwrap();
	let mut draft: GameBuilderDraft = serde_json::from_slice(&bytes).unwrap();
	target.apply_game_builder(0, &draft, None).unwrap();
	let parent = &target.data.entities[1].key;
	assert_ne!(parent, &anchor);
	assert_eq!(target.data.entities[2].parent.as_ref(), Some(parent));
	assert_eq!(
		target.data.world_matrices().unwrap()[2].w_axis.truncate(),
		Vec3::new(6., 3., 6.)
	);
	draft.objects[0].parent = Some(1);
	assert!(draft.validate().is_err());
	draft.objects[0].parent = None;
	draft.objects[0].model_path = "../bad.glb".into();
	assert!(draft.validate().is_err());
}

#[test]
fn rejects_unknown_steps_invalid_grids_input_conflicts_and_active_transactions() {
	let mut editor = session();
	for value in [
		serde_json::json!({"profile":"unknown"}),
		serde_json::json!({"steps":["invalid"]}),
		serde_json::json!({"steps":["input","input"]}),
		serde_json::json!({"preset":"sketch","grid":["ss"]}),
		serde_json::json!({"preset":"sketch","grid":["?"]}),
		serde_json::json!({"preset":"sketch","grid":["f","ff"]}),
		serde_json::json!({"jump_key":"w"}),
		serde_json::json!({"steps":["camera"]}),
		serde_json::json!({"steps":["spawn"]}),
	] {
		let draft: GameBuilderDraft = serde_json::from_value(value).unwrap();
		assert!(editor.preview_game_builder(0, &draft).is_err());
		assert!(
			editor
				.apply_game_builder(0, &draft, Some(AssetId::generate()))
				.is_err()
		);
		assert_eq!(editor.revision(), 0);
	}
	assert!(serde_json::from_str::<GameBuilderDraft>(r#"{"script":"bad"}"#).is_err());
	command(
		&mut editor,
		Command::BeginTransaction {
			label: "Gesture".into(),
		},
	);
	assert!(
		editor
			.preview_game_builder(editor.revision(), &Default::default())
			.is_err()
	);
}

#[test]
fn input_map_is_checked_again_when_applying_review() {
	let draft = GameBuilderDraft {
		input_asset: Some(AssetId::generate()),
		..Default::default()
	};
	let mut editor = session();
	assert!(editor.preview_game_builder(0, &draft).is_err());
	editor
		.set_input_actions_resolver(Arc::new(|_| Ok(Some(InputActionMap::starter()))))
		.unwrap();
	assert!(editor.preview_game_builder(0, &draft).unwrap().status.input);
	editor
		.set_input_actions_resolver(Arc::new(|_| Err("Input map removed".into())))
		.unwrap();
	assert!(
		editor
			.apply_game_builder(0, &draft, Some(AssetId::generate()))
			.is_err()
	);
	assert_eq!(editor.revision(), 0);
}
#[test]
fn optional_npc_bakes_navigation_walks_and_survives_undo() {
	let mut editor = session();
	let cube = AssetId::generate();
	let mut draft = GameBuilderDraft::default();
	assert!(!draft.includes("npc"));
	draft.steps.push("npc".into());
	let preview = editor.preview_game_builder(0, &draft).unwrap();
	assert!(preview.status.npc);
	assert_eq!(preview, editor.preview_game_builder(0, &draft).unwrap());
	apply(&mut editor, &draft, &cube);
	let actor = editor.data.bindings["game_builder_npc"].clone();
	let source = editor.data.navigation.as_ref().unwrap().source();
	assert_eq!(source.followers.len(), 1);
	assert_eq!(source.followers[0].actor, actor);
	assert!(editor.game_builder_status().npc);
	apply(&mut editor, &draft, &cube);
	assert_eq!(editor.revision(), 1);
	command(&mut editor, Command::Undo);
	assert_eq!(*editor.data, empty());
	command(&mut editor, Command::Redo);
	command(&mut editor, Command::StartPlay);
	for _ in 0..200 {
		editor.tick(1. / 60.).unwrap();
	}
	let run = editor.play_simulation().unwrap();
	assert_eq!(
		run.navigation_follower_status(&actor),
		Some(crate::npc_navigation::NavigationFollowerStatus::Arrived)
	);
	let walker = run
		.world()
		.data()
		.entities
		.iter()
		.find(|e| e.key == actor)
		.unwrap();
	assert!(walker.transform.position[0] > 1.7);
	command(&mut editor, Command::StopPlay);
	assert_eq!(editor.game_builder_current().npc_start[0], -2.);
}

#[test]
fn optional_npc_uses_sketch_markers_and_rejects_unreachable_goals() {
	let mut editor = session();
	let cube = AssetId::generate();
	let mut draft = GameBuilderDraft {
		preset: "sketch".into(),
		grid: vec!["nfg".into(), "fsf".into()],
		origin: [8., 0., 5.],
		..Default::default()
	};
	draft.steps.push("npc".into());
	apply(&mut editor, &draft, &cube);
	let current = editor.game_builder_current();
	assert_eq!(current.npc_start, [6., 0., 4.]);
	assert_eq!(current.npc_destination, [10., 0., 4.]);
	draft.grid = vec!["nwg".into(), "sww".into()];
	draft.replace_map = true;
	assert!(
		editor
			.preview_game_builder(editor.revision(), &draft)
			.is_err()
	);
	assert_eq!(editor.revision(), 1);
	draft.grid = vec!["nfg".into(), "esf".into()];
	apply(&mut editor, &draft, &cube);
	assert_eq!(
		editor
			.data
			.navigation
			.as_ref()
			.unwrap()
			.source()
			.followers
			.len(),
		1
	);
}

#[test]
fn optional_key_opens_the_gate_only_in_play_and_reuses_existing_roles() {
	let mut editor = session();
	let cube = AssetId::generate();
	let mut draft = GameBuilderDraft::default();
	assert!(!draft.includes("objective"));
	draft.steps.push("objective".into());
	draft.steps.push("npc".into());
	assert!(
		editor
			.preview_game_builder(0, &draft)
			.unwrap()
			.status
			.objective
	);
	apply(&mut editor, &draft, &cube);
	let gate = editor.data.bindings["game_builder_door"].clone();
	assert!(editor.game_builder_status().objective);
	apply(&mut editor, &draft, &cube);
	assert_eq!(editor.revision(), 1);
	assert_eq!(
		editor
			.data
			.entities
			.iter()
			.filter(|e| e.name == "Locked gate")
			.count(),
		1
	);
	command(&mut editor, Command::StartPlay);
	editor
		.set_game_keyboard_input_from_codes(&["KeyW".to_owned()].into())
		.unwrap();
	for _ in 0..105 {
		editor.tick(1. / 60.).unwrap();
	}
	let playing = editor.play_simulation().unwrap().world().data();
	let door = playing.entities.iter().find(|e| e.key == gate).unwrap();
	assert!(!door.collision_enabled);
	assert!(playing.local_player().unwrap().transform.position[2] < -5.2);
	command(&mut editor, Command::StopPlay);
	assert!(
		editor
			.data
			.entities
			.iter()
			.find(|e| e.key == gate)
			.unwrap()
			.collision_enabled
	);
	command(&mut editor, Command::Undo);
	assert_eq!(*editor.data, empty());
}

#[test]
fn detached_layout_children_and_external_bindings_are_protected_on_replacement() {
	let mut editor = session();
	let cube = AssetId::generate();
	let map = GameBuilderDraft {
		steps: vec!["map".into()],
		..Default::default()
	};
	apply(&mut editor, &map, &cube);
	let mut scene = (*editor.data).clone();
	let root = scene.bindings["game_builder_map"].clone();
	let floor = scene
		.entities
		.iter()
		.find(|e| e.name == "Floor")
		.unwrap()
		.key
		.clone();
	let replace = GameBuilderDraft {
		replace_map: true,
		width: 10.,
		..map
	};
	scene.bindings.insert("external_floor".into(), floor);
	let linked = EditorSession::new(scene.clone()).unwrap();
	assert!(linked.preview_game_builder(0, &replace).is_err());
	scene.bindings.remove("external_floor");
	scene.entities.push(
		EntityData::new(EntityKey::generate(), "Manual", "models/object.glb")
			.with_parent(Some(root)),
	);
	let edited = EditorSession::new(scene).unwrap();
	assert!(edited.preview_game_builder(0, &replace).is_err());
	assert!(
		editor
			.preview_game_builder(editor.revision(), &replace)
			.is_ok()
	);
}
