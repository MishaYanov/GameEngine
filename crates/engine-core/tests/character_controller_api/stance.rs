use super::*;
use engine_core::character_controller::CrouchSettings;

fn low_passage() -> (ProjectData, Arc<engine_core::SceneData>) {
	let mut data = room(vec![
		box_at("beam", [2., 1.5, 0.], [1., 0.25, 1.]),
		box_at("wall", [5., 1., 0.], [0.1, 1., 1.]),
	]);
	data.entities[0]
		.character_controller
		.as_mut()
		.unwrap()
		.settings
		.crouch = Some(CrouchSettings {
		action: "duck".into(),
		height: 1.,
		speed: 2.,
	});
	data.camera.first_person = Some(
		serde_json::from_value(serde_json::json!({"target":"player","bob_height":0,"bob_sway":0}))
			.unwrap(),
	);
	let mut p = project(&data);
	p.input_profile
		.as_mut()
		.unwrap()
		.actions
		.push(GameInputBinding {
			id: "duck".into(),
			key: Key::C,
			animation_parameter: None,
		});
	(p, Arc::new(data))
}

#[test]
fn crouch_passes_under_beam_waits_for_headroom_then_stands() {
	let (p, data) = low_passage();
	let mut s = SimulationSession::new(p, data.clone()).unwrap();
	tick(&mut s);
	let eye = s.camera().position[1];
	s.set_character_crouch(&key("player"), true).unwrap();
	s.set_character_input(&key("player"), [1., 0.], false)
		.unwrap();
	for _ in 0..60 {
		tick(&mut s);
	}
	let motion = &s.character_motion()[0];
	assert!(motion.crouched && motion.grounded);
	assert_eq!(motion.support, Some(key("floor")));
	assert!((motion.applied_delta[0] - 2. / 60.).abs() < 1e-5);
	assert!((s.camera().position[1] - eye + 0.8).abs() < 0.002);
	assert!((1.8..2.1).contains(&position(&s)[0]));
	s.set_character_crouch(&key("player"), false).unwrap();
	tick(&mut s);
	assert_eq!(s.character_motion()[0].stand_blocked_by, Some(key("beam")));
	assert!(s.character_motion()[0].crouched);
	for _ in 0..90 {
		tick(&mut s);
	}
	let motion = &s.character_motion()[0];
	assert!(!motion.crouched && motion.grounded);
	assert_eq!(motion.stand_blocked_by, None);
	assert_eq!(motion.blocked_by, Some(key("wall")));
	assert!(motion.applied_delta[0].abs() < 0.001);
	assert!((s.camera().position[1] - eye).abs() < 0.002);
	assert_eq!(
		s.world().data().entities[0].collider,
		data.entities[0].collider
	);
}

#[test]
fn legacy_settings_and_invalid_stances_are_handled_explicitly() {
	let legacy = serde_json::to_value(CharacterControllerSettings::default()).unwrap();
	assert!(legacy.get("crouch").is_none());
	let mut settings: CharacterControllerSettings = serde_json::from_value(legacy).unwrap();
	assert!(settings.crouch.is_none());
	settings.crouch = Some(CrouchSettings {
		action: "jump".into(),
		height: 1.,
		speed: 2.,
	});
	assert!(settings.validate().is_err());
	settings.crouch.as_mut().unwrap().action = "duck".into();
	settings.crouch.as_mut().unwrap().height = settings.step_height;
	assert!(settings.validate().is_err());
	let (mut p, data) = low_passage();
	p.input_profile.as_mut().unwrap().actions.pop();
	assert!(
		SimulationSession::new(p, data)
			.err()
			.unwrap()
			.contains("duck")
	);
}

#[test]
fn failed_tick_restores_the_original_box_and_camera() {
	let (p, data) = low_passage();
	let flag = Fail(Arc::new(AtomicBool::new(true)));
	let mut s = SimulationSession::with_factory(p, data.clone(), &flag).unwrap();
	let eye = s.camera().position;
	s.set_character_crouch(&key("player"), true).unwrap();
	assert!(s.tick(1. / 60.).is_err());
	assert_eq!(
		s.world().data().entities[0].collider,
		data.entities[0].collider
	);
	assert_eq!(s.camera().position, eye);
	assert!(!s.character_motion()[0].crouched);
}

#[test]
fn editor_play_routes_the_bound_action_and_stop_preserves_authored_dimensions() {
	use engine_core::{
		command::{EditorCommandDto, EditorCommandRequest},
		components::{PlayerControllerComponent, PlayerControllerSettings},
		editor::EditorSession,
	};
	for local in [false, true] {
		let (project, data) = low_passage();
		let mut scene = (*data).clone();
		if local {
			scene.entities[0].player_controller = Some(Box::new(PlayerControllerComponent {
				id: ComponentId::new("player_controller").unwrap(),
				enabled: true,
				settings: PlayerControllerSettings {
					local: true,
					..Default::default()
				},
			}));
		}
		let mut editor = EditorSession::for_project(scene, project).unwrap();
		let original = editor.authored_document();
		editor
			.execute_command(EditorCommandRequest {
				expected_revision: editor.revision(),
				command: EditorCommandDto::StartPlay,
			})
			.unwrap();
		for held in [true, false, true] {
			let keys = held.then(|| Key::C.physical_code()).into_iter().collect();
			editor.set_game_keyboard_input_from_codes(&keys).unwrap();
			editor.tick(1. / 60.).unwrap();
			assert_eq!(
				editor.runtime_inspection(0, 16).unwrap().character_motion[0].crouched,
				held
			);
		}
		editor
			.execute_command(EditorCommandRequest {
				expected_revision: editor.revision(),
				command: EditorCommandDto::StopPlay,
			})
			.unwrap();
		assert_eq!(editor.authored_document(), original);
	}
}
