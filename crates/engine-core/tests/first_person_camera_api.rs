mod support;

use engine_core::{
	Camera,
	camera_input::CameraIntent,
	camera_preview::FrozenFirstPersonPreview,
	components::{ComponentData, ComponentId, ComponentRecord},
	game_camera::{CameraRig, CameraSettings, FirstPersonCameraSettings, GameCameraController},
	scene_data::{CURRENT_SCHEMA_VERSION, parse_json},
	world::RuntimeWorld,
};
use serde_json::json;
use std::sync::Arc;
use support::{close, entity, key, scene};

fn settings() -> FirstPersonCameraSettings {
	serde_json::from_value(json!({"target":"actor"})).unwrap()
}

#[test]
fn optional_tuning_roundtrips_and_wrong_version_or_target_is_rejected() {
	let rig = settings();
	assert_eq!(rig.eye_offset, [0.0, 0.72, 0.0]);
	let mut doc = scene(vec![entity("actor", [7.0, 3.0, 9.0])]);
	let mut camera = entity("eyes", [0.0, 0.72, 0.0]).with_parent(Some(key("actor")));
	let mut authored = CameraSettings::from_legacy(&doc.camera);
	authored.rig = CameraRig::FirstPerson(rig.clone());
	camera
		.put_component(
			ComponentRecord {
				id: ComponentId::new("view").unwrap(),
				enabled: true,
				schema_version: 1,
				data: ComponentData::Camera { settings: authored },
			},
			false,
		)
		.unwrap();
	doc.entities.push(camera);
	doc.default_game_camera = Some(key("eyes"));
	let read = parse_json(&doc.to_json().unwrap()).unwrap().data;
	assert_eq!(read.camera.first_person, Some(rig.clone()));
	let world = RuntimeWorld::new(Arc::new(read.clone())).unwrap();
	let controller = GameCameraController::new(&world).unwrap();
	assert_eq!(controller.camera().position, [7.0, 3.72, 9.0]);
	let mut disk: serde_json::Value = serde_json::from_str(&read.to_json().unwrap()).unwrap();
	disk["schema_version"] = json!(7);
	assert!(
		parse_json(&disk.to_string())
			.unwrap_err()
			.contains("Unsupported schema version")
	);
	disk["schema_version"] = json!(CURRENT_SCHEMA_VERSION);
	let camera = disk["entities"][1]["components"]
		.as_array_mut()
		.unwrap()
		.iter_mut()
		.find(|c| c["data"]["kind"] == "camera")
		.unwrap();
	camera["data"]["settings"]["rig"]["settings"]["target"] = json!("missing");
	assert!(parse_json(&disk.to_string()).is_err());
	let mut fallback = scene(vec![entity("actor", [0.0; 3])]);
	fallback.camera.first_person = Some(rig);
	let mut projection = serde_json::to_value(fallback).unwrap();
	projection["schema_version"] = json!(7);
	assert!(
		serde_json::from_value::<engine_core::scene_data::SceneData>(projection)
			.unwrap_err()
			.to_string()
			.contains("Unsupported schema version")
	);
}

#[test]
fn preview_uses_world_target_and_one_eye_offset_relative_look_clamps_without_zoom() {
	let doc = Arc::new(scene(vec![
		entity("parent", [7.0, 4.0, 2.0]),
		entity("actor", [1.0, 2.0, 3.0]).with_parent(Some(key("parent"))),
	]));
	let mut rig = settings();
	rig.eye_offset = [0.4, 0.72, 0.0];
	let preview =
		FrozenFirstPersonPreview::from_document(doc, rig, Camera::default(), 1.0 / 60.0).unwrap();
	for (value, expected) in preview.pose().position.into_iter().zip([8.4, 6.72, 5.0]) {
		close(value, expected);
	}
	let next = preview
		.advance(CameraIntent {
			yaw_delta: std::f64::consts::FRAC_PI_2,
			pitch_delta: 2.0,
			log_distance_delta: 0.6,
		})
		.unwrap();
	assert_eq!(next.first_person_state().tick, 1);
	close(next.pose().pitch, 85_f32.to_radians());
	close(next.pose().position[0], 8.0);
	close(next.pose().position[2], 5.4);
	assert_eq!(preview.first_person_state().tick, 0);
	assert!(
		preview
			.advance(CameraIntent {
				yaw_delta: f64::NAN,
				..Default::default()
			})
			.is_err()
	);
}

#[test]
fn invalid_comfort_ranges_are_rejected() {
	for (field, value) in [
		("step_smoothing_seconds", 1.01),
		("bob_sway", -0.01),
		("bob_height", 0.2),
		("stride_length", 0.0),
		("initial_yaw", 4.0),
		("min_pitch", 2.0),
		("initial_pitch", 1.55),
	] {
		let mut wire = json!({"target":"actor"});
		wire[field] = json!(value);
		assert!(
			serde_json::from_value::<FirstPersonCameraSettings>(wire)
				.unwrap()
				.validate()
				.is_err(),
			"{field}"
		);
	}
}

#[test]
fn scene_authors_edits_undoes_replays_and_saves_a_first_person_camera() {
	use engine_core::{
		Engine,
		command::{EditorCommandDto as Command, EditorCommandRequest},
		project::ProjectData,
	};
	let fixed = support::with_game_camera(scene(vec![entity("actor", [0.0; 3])]));
	let parsed = parse_json(&fixed.to_json().unwrap()).unwrap();
	assert_eq!(parsed.source_schema_version, CURRENT_SCHEMA_VERSION);
	assert_eq!(parsed.data.schema_version, CURRENT_SCHEMA_VERSION);
	let project = ProjectData::for_scene("FPS", "scenes/main.json", &parsed.data).unwrap();
	let mut engine = Engine::new(parsed.data, project).unwrap();
	let run = |engine: &mut Engine, command| {
		engine
			.execute(EditorCommandRequest {
				expected_revision: engine.session().revision(),
				command,
			})
			.unwrap();
	};
	run(&mut engine, Command::CreateCamera);
	let key = engine.session().selection()[0].clone();
	let doc = engine.session().authored_document();
	let mut component = doc
		.entities
		.iter()
		.find(|e| e.key == key)
		.unwrap()
		.component_records()
		.remove(0);
	let ComponentData::Camera { settings: authored } = &mut component.data else {
		panic!("expected camera")
	};
	authored.rig = CameraRig::FirstPerson(settings());
	run(
		&mut engine,
		Command::ReplaceComponent {
			key: key.as_str().into(),
			component,
		},
	);
	run(
		&mut engine,
		Command::SetDefaultGameCamera { key: key.clone() },
	);
	assert_eq!(
		engine.session().authored_document().camera.first_person,
		Some(settings())
	);
	let mut projection = engine.session().authored_document().camera.clone();
	projection.first_person.as_mut().unwrap().bob_height = 0.01;
	run(
		&mut engine,
		Command::SetCamera {
			camera: projection.clone(),
		},
	);
	let saved = engine.session().authored_document();
	run(&mut engine, Command::Undo);
	assert_eq!(
		engine.session().authored_document().camera.first_person,
		Some(settings())
	);
	run(&mut engine, Command::Redo);
	assert_eq!(engine.session().authored_document(), saved);
	let reopened = parse_json(&saved.to_json().unwrap()).unwrap();
	assert_eq!(reopened.source_schema_version, CURRENT_SCHEMA_VERSION);
	assert_eq!(reopened.data.camera, projection);
	let world = RuntimeWorld::new(Arc::new(reopened.data)).unwrap();
	assert!(
		GameCameraController::new(&world)
			.unwrap()
			.first_person_state()
			.is_some()
	);
}
