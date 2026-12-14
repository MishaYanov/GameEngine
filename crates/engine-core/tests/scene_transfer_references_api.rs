mod support;

use engine_core::{
	Engine, EngineBuilder, SceneData,
	command::{EditorCommandDto as Command, EditorCommandRequest},
	components::{ComponentData, ComponentId, ComponentRecord, ScriptReference, ScriptSettings},
	game_camera::{CameraRig, CameraSettings, FollowCameraSettings},
	project::{ProjectData, RegionBounds, WorldRegion},
	scene_catalog::{SceneDescriptor, SceneId},
};
use support::{entity, key, scene};

fn setup(source: &SceneData, others: &[(&str, SceneData)]) -> ProjectData {
	let mut project = ProjectData::for_scene("Transfers", "source.json", source).unwrap();
	for (id, _) in others {
		project
			.scenes
			.insert(SceneDescriptor::new(SceneId::new(*id).unwrap(), format!("{id}.json")).unwrap())
			.unwrap();
	}
	project
}

fn with_scenes(source: SceneData, project: ProjectData, others: Vec<(&str, SceneData)>) -> Engine {
	EngineBuilder::new(source, project)
		.with_scenes(
			others
				.into_iter()
				.map(|(id, data)| (SceneId::new(id).unwrap(), data))
				.collect(),
		)
		.build()
		.unwrap()
}

fn run(
	engine: &mut Engine,
	command: Command,
) -> Result<engine_core::CommandReceipt, engine_core::BackendError> {
	engine.execute(EditorCommandRequest {
		expected_revision: engine.session().revision(),
		command,
	})
}

fn transfer(to: &str, keys: &[&str]) -> Command {
	Command::MoveSceneObjects {
		scene_id: SceneId::new(to).unwrap(),
		keys: keys.iter().map(|id| key(id)).collect(),
	}
}

fn attach_script(owner: &mut engine_core::scene_data::EntityData, reference: ScriptReference) {
	owner
		.put_component(
			ComponentRecord {
				id: ComponentId::new("typed-reference").unwrap(),
				schema_version: 1,
				enabled: true,
				data: ComponentData::Script {
					settings: ScriptSettings {
						script_id: "fixture.reference".into(),
						config_version: 1,
						properties: Default::default(),
						references: [("target".into(), reference)].into(),
					},
				},
			},
			false,
		)
		.unwrap();
}

#[test]
fn cross_scene_transfer_preserves_nested_script_references_and_undo() {
	let mut owner = entity("script-owner", [1.0, 0.0, 0.0]).with_parent(Some(key("group")));
	attach_script(
		&mut owner,
		ScriptReference::Entity {
			entity: key("peer"),
		},
	);
	let source = scene(vec![
		entity("group", [0.0; 3]),
		owner,
		entity("peer", [2.0, 0.0, 0.0]),
	]);
	let collision = scene(vec![entity("peer", [5.0, 0.0, 0.0])]);
	let clean = scene(vec![entity("marker", [0.0; 3])]);
	let others = vec![("collision", collision), ("clean", clean)];
	let project = setup(&source, &others);
	let source_id = project.startup_scene_id.clone();
	let clean_id = SceneId::new("clean").unwrap();
	let mut engine = with_scenes(source, project, others);
	let original = engine.session().scene_document(&source_id).unwrap();
	let target_before = engine.session().scene_document(&clean_id).unwrap();
	let revision = engine.session().revision();
	let cursor = engine.change_cursor();
	for command in [
		transfer("collision", &["group"]),
		transfer("clean", &["peer"]),
	] {
		let error = run(&mut engine, command).unwrap_err();
		assert!(error.to_string().contains("Script on"), "{error}");
		assert_eq!(engine.session().revision(), revision);
		assert_eq!(engine.change_cursor(), cursor);
		assert_eq!(
			engine.session().scene_document(&source_id).unwrap(),
			original
		);
		assert_eq!(
			engine.session().scene_document(&clean_id).unwrap(),
			target_before
		);
	}
	run(&mut engine, transfer("clean", &["group", "peer"])).unwrap();
	let target = engine.session().scene_document(&clean_id).unwrap();
	let moved = target
		.entities
		.iter()
		.find(|entity| entity.key == key("script-owner"))
		.unwrap();
	assert_eq!(moved.parent, Some(key("group")));
	assert_eq!(
		moved.scripts[0].settings.references["target"],
		ScriptReference::Entity {
			entity: key("peer")
		}
	);
	run(&mut engine, Command::Undo).unwrap();
	assert_eq!(
		engine.session().scene_document(&source_id).unwrap(),
		original
	);
	assert_eq!(
		engine.session().scene_document(&clean_id).unwrap(),
		target_before
	);
	run(&mut engine, Command::Redo).unwrap();
	assert_eq!(engine.session().scene_document(&clean_id).unwrap(), target);
}

#[test]
fn cross_scene_transfer_does_not_retarget_scene_bindings_or_camera_follow() {
	let mut scripted = entity("scripted", [0.0; 3]);
	attach_script(
		&mut scripted,
		ScriptReference::SceneBinding {
			scene_binding: "focus".into(),
		},
	);
	let mut source = scene(vec![scripted, entity("peer", [0.0; 3])]);
	source.bindings.insert("focus".into(), key("peer"));
	let mut camera = entity("camera", [0.0; 3]);
	let mut settings = CameraSettings::from_legacy(&source.camera);
	settings.rig = CameraRig::Follow(FollowCameraSettings {
		target: key("peer"),
		offset: [2.0, 2.0, 2.0],
		look_offset: [0.0; 3],
		smoothing_seconds: 0.0,
	});
	camera
		.put_component(
			ComponentRecord {
				id: ComponentId::new("camera").unwrap(),
				schema_version: 1,
				enabled: true,
				data: ComponentData::Camera { settings },
			},
			false,
		)
		.unwrap();
	source.entities.push(camera);
	let mut destination = scene(vec![entity("peer", [6.0, 0.0, 0.0])]);
	destination.bindings.insert("focus".into(), key("peer"));
	let others = vec![("destination", destination)];
	let project = setup(&source, &others);
	let mut engine = with_scenes(source, project, others);
	let revision = engine.session().revision();
	for (id, reason) in [("scripted", "uses scene binding"), ("camera", "Camera on")] {
		let error = run(&mut engine, transfer("destination", &[id])).unwrap_err();
		assert!(error.to_string().contains(reason), "{error}");
		assert_eq!(engine.session().revision(), revision);
	}
}

#[test]
fn cross_scene_transfer_rejects_a_key_owned_by_a_third_scene_in_the_same_runtime_world() {
	let source = scene(vec![entity("shared", [0.0; 3])]);
	let others = vec![
		("world", scene(vec![entity("master", [0.0; 3])])),
		("east", scene(vec![entity("east-marker", [15.0, 0.0, 0.0])])),
		("west", scene(vec![entity("shared", [25.0, 0.0, 0.0])])),
	];
	let mut project = setup(&source, &others);
	for (id, x) in [("east", 10.0), ("west", 20.0)] {
		project.world_regions.push(WorldRegion {
			world: SceneId::new("world").unwrap(),
			scene: SceneId::new(id).unwrap(),
			bounds: RegionBounds {
				min: [x, -3.0, -3.0],
				max: [x + 9.0, 3.0, 3.0],
			},
			preload_distance: 5.0,
			release_distance: 8.0,
		});
	}
	let mut engine = with_scenes(source, project, others);
	let revision = engine.session().revision();
	let error = run(&mut engine, transfer("east", &["shared"])).unwrap_err();
	assert!(
		error.to_string().contains("already owned by scene west"),
		"{error}"
	);
	assert_eq!(engine.session().revision(), revision);
	assert_eq!(
		engine.session().authored_document().entities[0].key,
		key("shared")
	);
}
