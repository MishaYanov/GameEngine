use std::{collections::HashSet, sync::Arc};

use engine_core::{
	EntityKey, Key, SceneData,
	character_controller::CharacterControllerComponent,
	command::{EditorCommandDto as Command, EditorCommandRequest},
	components::{
		ComponentId, PlayerControllerComponent, PlayerControllerSettings, PlayerMovementSpace,
	},
	editor::EditorSession,
	input::{GameInputBinding, InputProfile},
	project::ProjectData,
	scene_data::{CURRENT_SCHEMA_VERSION, ColliderData, EntityData, TransformData},
	simulation_session::GameplayStatus,
};
use gameplay_catalog::expedition::{ExpeditionProgress, ID, Settings, Stage};
use serde_json::json;

fn object(role: &str, position: [f32; 3]) -> EntityData {
	EntityData::new(EntityKey::new(role).unwrap(), role, "models/test.glb").with_transform(
		TransformData {
			position,
			..Default::default()
		},
	)
}

fn solid(role: &str, position: [f32; 3], half_extents: [f32; 3]) -> EntityData {
	object(role, position).with_collider(Some(ColliderData::Box {
		half_extents,
		offset: [0.; 3],
		interaction: Default::default(),
	}))
}

fn fixture() -> (SceneData, ProjectData) {
	let roles = [
		("keeper", [1.4, 1., -1.5]),
		("timber", [-1.25, 0.5, -7.]),
		("oil", [1.25, 0.5, -14.]),
		("beacon", [0., 1.6, -21.]),
		("deer", [3., 0.8, -17.]),
		("ranger", [-10., 1., -8.]),
		("herbs", [2., 0.5, -10.]),
	];
	let mut player = solid("player", [0., 0.901, 0.], [0.3, 0.9, 0.3]);
	player.character_controller = Some(CharacterControllerComponent {
		id: ComponentId::new("motor").unwrap(),
		enabled: true,
		settings: Default::default(),
	});
	player.player_controller = Some(Box::new(PlayerControllerComponent {
		id: ComponentId::new("controller").unwrap(),
		enabled: true,
		settings: PlayerControllerSettings {
			local: true,
			space: PlayerMovementSpace::World,
			..Default::default()
		},
	}));
	let mut scene = SceneData {
		schema_version: CURRENT_SCHEMA_VERSION,
		entities: vec![player, solid("floor", [0., -0.5, 0.], [32., 0.5, 32.])],
		bindings: Default::default(),
		lights: vec![],
		organization: Default::default(),
		navigation: None,
		camera: Default::default(),
		default_game_camera: None,
		environment: Default::default(),
	};
	for (role, at) in roles {
		let entity = object(role, at);
		scene.bindings.insert(role.into(), entity.key.clone());
		scene.entities.push(entity);
	}
	let controller = scene.entities[0].player_controller.take();
	let mut project = ProjectData::for_scene("Crossroads", "scenes/main.json", &scene).unwrap();
	scene.entities[0].player_controller = controller;
	project.gameplay_module = Some(ID.into());
	project.fixed_hz = 30;
	project.input_profile = Some(InputProfile {
		actions: [
			("jump", Key::Space),
			("interact", Key::E),
			("heal", Key::H),
			("inventory", Key::I),
		]
		.into_iter()
		.map(|(id, key)| GameInputBinding {
			id: id.into(),
			key,
			animation_parameter: None,
		})
		.collect(),
		..Default::default()
	});
	(scene, project)
}

fn play(scene: SceneData, project: ProjectData) -> Result<EditorSession, String> {
	let mut editor = EditorSession::for_project(scene, project)?;
	editor.set_module_resolver(Arc::new(gameplay_catalog::resolve))?;
	editor.execute_command(EditorCommandRequest {
		expected_revision: editor.revision(),
		command: Command::StartPlay,
	})?;
	Ok(editor)
}

fn hold(editor: &mut EditorSession, code: &str, frames: usize) {
	let keys = if code.is_empty() {
		HashSet::new()
	} else {
		HashSet::from([code.to_owned()])
	};
	editor
		.set_game_controls_from_codes(&keys, Default::default())
		.unwrap();
	for _ in 0..frames {
		editor.tick(1. / 30.).unwrap();
	}
}

fn press(editor: &mut EditorSession, code: &str) {
	hold(editor, code, 1);
	hold(editor, "", 1);
}

fn progress(editor: &EditorSession) -> ExpeditionProgress {
	*editor.play_progress().unwrap()
}

fn status(editor: &EditorSession) -> GameplayStatus {
	editor.play_status().unwrap().gameplay.unwrap()
}

fn at(scene: &SceneData, key: &str) -> EntityData {
	scene
		.entities
		.iter()
		.find(|entity| entity.key.as_str() == key)
		.unwrap()
		.clone()
}

#[test]
fn walk_quest_save_resume_complete_and_restart_without_changing_authored_data() {
	let (scene, project) = fixture();
	let mut run = play(scene.clone(), project.clone()).unwrap();
	let initial = progress(&run);
	assert_eq!(progress(&run).stage(), Stage::MeetKeeper);
	assert!(status(&run).objective.contains("[E]"));
	hold(&mut run, "KeyE", 8);
	assert_eq!(progress(&run).stage(), Stage::Gather);
	assert_eq!(progress(&run).checkpoint_id(), 1);
	assert!(status(&run).detail.unwrap().contains("Mira"));
	hold(&mut run, "KeyW", 52);
	press(&mut run, "KeyE");
	assert_eq!(
		progress(&run).inventory().timber,
		1,
		"{:?}",
		run.render_document().local_player()
	);
	assert!(!at(&run.render_document(), "timber").renderable);
	assert!(at(&run.authored_document(), "timber").renderable);

	let saved = progress(&run).to_bytes().unwrap();
	let state = ExpeditionProgress::from_bytes(&saved, &project).unwrap();
	let restored = state.restored_document(&scene).unwrap();
	let prepared = run
		.prepare_restored_game(project.startup_scene_id.clone(), Arc::new(restored), state)
		.unwrap();
	run.commit_play_scene(prepared).unwrap();
	assert_eq!(
		run.render_document()
			.local_player()
			.unwrap()
			.transform
			.position,
		state.checkpoint().unwrap()
	);
	hold(&mut run, "KeyW", 52);
	assert!(!at(&run.render_document(), "timber").renderable);
	press(&mut run, "KeyE");
	assert_eq!(progress(&run).stage(), Stage::Relight);
	assert_eq!(progress(&run).inventory().oil, 1);
	hold(&mut run, "KeyW", 52);
	press(&mut run, "KeyI");
	press(&mut run, "KeyE");
	let finished = progress(&run);
	assert!(finished.complete());
	assert!(status(&run).completed);
	assert!(status(&run).detail.unwrap().contains("badge"));
	press(&mut run, "KeyI");
	press(&mut run, "KeyH");
	assert!(status(&run).detail.unwrap().contains("badge"));
	assert_eq!(finished.trust(), 3);
	assert_eq!((finished.village_trust(), finished.ranger_trust()), (3, 0));
	assert_eq!(finished.inventory().oil + finished.inventory().timber, 0);
	assert!(at(&run.render_document(), "beacon").material.is_some());
	run.apply_play_progress(&[initial.restore_action().unwrap()])
		.unwrap();
	hold(&mut run, "", 1);
	assert!(at(&run.render_document(), "timber").renderable);
	assert!(at(&run.render_document(), "oil").renderable);
	assert_eq!(
		at(&run.render_document(), "beacon").material,
		at(&scene, "beacon").material
	);
	assert!(!status(&run).completed);
	let finished = ExpeditionProgress::from_bytes(&finished.to_bytes().unwrap(), &project).unwrap();
	let mut fresh = play(scene, project).unwrap();
	assert_eq!(progress(&fresh).checkpoint_id(), 0);
	fresh
		.apply_play_progress(&[finished.restore_action().unwrap()])
		.unwrap();
	hold(&mut fresh, "", 1);
	assert!(status(&fresh).completed);
	assert!(status(&fresh).detail.unwrap().contains("badge"));
	assert!(!at(&fresh.render_document(), "oil").renderable);
	assert_eq!(at(&fresh.authored_document(), "beacon").material, None);
}

#[test]
fn line_of_sight_limits_interaction_and_perception() {
	let (mut scene, project) = fixture();
	scene
		.entities
		.push(solid("wall", [0.7, 1.5, -0.75], [0.15, 1.5, 1.]));
	let mut run = play(scene, project).unwrap();
	assert!(!status(&run).objective.contains("[E]"));
	press(&mut run, "KeyE");
	assert_eq!(progress(&run).stage(), Stage::MeetKeeper);
	assert_eq!(
		at(&run.render_document(), "keeper").transform.rotation,
		[0.; 3]
	);
	assert_ne!(
		at(&run.render_document(), "deer").transform.position,
		[3., 0.8, -17.]
	);
}

#[test]
fn rain_exposure_daylight_schedules_and_herb_recovery_use_fixed_steps() {
	let (mut scene, mut project) = fixture();
	scene
		.entities
		.iter_mut()
		.find(|e| e.key.as_str() == "herbs")
		.unwrap()
		.transform
		.position = [0.5, 0.5, 0.];
	project.gameplay_settings = Some(json!({"day_seconds": 20}));
	let mut run = play(scene, project).unwrap();
	press(&mut run, "KeyE");
	press(&mut run, "KeyE");
	assert_eq!(progress(&run).inventory().herbs, 1);
	hold(&mut run, "", 225);
	assert!(progress(&run).environment().rain > 0.5);
	assert_eq!(progress(&run).health(), 90);
	press(&mut run, "KeyH");
	assert_eq!(progress(&run).inventory().herbs, 0);
	assert_eq!(progress(&run).health(), 100);
	hold(&mut run, "", 100);
	assert_eq!(progress(&run).environment().daylight, 0.);
	assert!(at(&run.render_document(), "keeper").transform.position[0] > 2.);
	press(&mut run, "KeyI");
	assert!(
		status(&run)
			.detail
			.unwrap()
			.contains("Village 1 · Rangers 0")
	);
}

#[test]
fn sheltered_players_stay_dry_with_a_controller_root_at_ground_level() {
	for roof in [false, true] {
		let (mut scene, mut project) = fixture();
		scene.entities[0].transform.position[1] = 0.;
		scene.entities[0].collider = Some(ColliderData::Box {
			offset: [0., 0.9, 0.],
			half_extents: [0.3, 0.9, 0.3],
			interaction: Default::default(),
		});
		if roof {
			scene
				.entities
				.push(solid("roof", [0., 3., 0.], [2., 0.12, 2.]));
		}
		project.gameplay_settings =
			Some(json!({"day_seconds":20,"schedules":false,"wildlife":false}));
		let mut run = play(scene, project).unwrap();
		hold(&mut run, "", 235);
		assert!(progress(&run).environment().rain > 0.5);
		assert_eq!(progress(&run).sheltered(), roof);
		let mut drops = Vec::new();
		let rain = gameplay_catalog::expedition_environment::rain;
		rain(&progress(&run), run.render_world(), 1., &mut drops);
		assert_eq!(drops.is_empty(), roof);
		if !roof {
			let budget = engine_core::particles::MAX_PARTICLES;
			drops.resize(budget - 4, drops[0].clone());
			rain(&progress(&run), run.render_world(), 2., &mut drops);
			assert_eq!(drops.len(), budget - 1);
		}
		assert_eq!(progress(&run).health(), if roof { 100 } else { 90 });
		assert_eq!(
			at(&run.render_document(), "deer").transform.position,
			[3., 0.8, -17.]
		);
		assert_eq!(
			at(&run.render_document(), "keeper").transform.rotation,
			[0.; 3]
		);
	}
}

#[test]
fn ally_gift_is_unique_and_a_short_quest_can_use_oil_alone() {
	let (mut scene, mut project) = fixture();
	project.gameplay_settings =
		Some(json!({"resource_target":1, "weather":false, "schedules":false}));
	for item in &mut scene.entities {
		match item.key.as_str() {
			"ranger" => item.transform.position = [-0.5, 1., -0.5],
			"oil" => item.transform.position = [1.5, 0.5, -0.5],
			_ => {}
		}
	}
	let mut run = play(scene, project).unwrap();
	press(&mut run, "KeyE");
	assert_eq!(progress(&run).stage(), Stage::Gather);
	press(&mut run, "KeyE");
	assert_eq!(progress(&run).inventory().oil, 1);
	assert_eq!(progress(&run).stage(), Stage::Relight);
	press(&mut run, "KeyE");
	press(&mut run, "KeyE");
	assert_eq!(progress(&run).inventory().herbs, 1);
	assert_eq!(progress(&run).trust(), 2);
	assert_eq!(
		(
			progress(&run).village_trust(),
			progress(&run).ranger_trust()
		),
		(1, 1)
	);
	assert_eq!(progress(&run).checkpoint_id(), 3);
}

#[test]
fn invalid_bindings_settings_and_saves_are_rejected() {
	let (mut scene, mut project) = fixture();
	let run = play(scene.clone(), project.clone()).unwrap();
	let saved = progress(&run).to_bytes().unwrap();
	let manual = progress(&run)
		.at_position([2., 1., -4.])
		.to_bytes()
		.unwrap();
	assert_eq!(
		ExpeditionProgress::from_bytes(&manual, &project)
			.unwrap()
			.checkpoint(),
		Some([2., 1., -4.])
	);
	assert!(
		progress(&run)
			.at_position([f32::NAN, 0., 0.])
			.to_bytes()
			.is_err()
	);
	let mut json: serde_json::Value = serde_json::from_slice(&saved).unwrap();
	for (key, value) in [
		("lit", json!(true)),
		("health", json!(999)),
		("version", json!(2)),
		("tick", json!(u64::MAX - 1)),
		("checkpoint", json!([1., 2., 3.])),
		("herbs_used", json!(1)),
	] {
		let original = json[key].take();
		json[key] = value;
		assert!(
			ExpeditionProgress::from_bytes(&serde_json::to_vec(&json).unwrap(), &project).is_err()
		);
		json[key] = original;
	}
	assert!(
		ExpeditionProgress::from_bytes(&[0; ExpeditionProgress::MAX_SAVE_BYTES + 1], &project)
			.is_err()
	);
	project.gameplay_settings = Some(json!({"day_seconds": 20}));
	assert!(ExpeditionProgress::from_bytes(&saved, &project).is_err());
	scene.bindings.remove("keeper");
	assert!(
		play(scene, project.clone())
			.err()
			.unwrap()
			.contains("keeper")
	);
	for invalid in [
		json!({"typo": 1}),
		json!({"resource_target": 3}),
		json!({"ending": " "}),
		json!({"keeper_name":"\n"}),
		json!({"keeper_name":"Mira\u{2028}II"}),
		json!({"ending":"Done\u{2029}."}),
	] {
		project.gameplay_settings = Some(invalid);
		assert!(Settings::from_project(&project).is_err());
	}
}

#[test]
fn hud_uses_the_live_profile_without_overwriting_project_bindings() {
	let (scene, mut project) = fixture();
	project.gameplay_settings = Some(
		json!({"keeper_name":"é".repeat(12),"greeting":"界".repeat(32),"ending":"界".repeat(42),"max_health":1000}),
	);
	let mut remap = project.input_profile.clone().unwrap();
	remap.actions[1].key = Key::Q;
	remap.actions[2].key = Key::MediaTrackPrevious;
	remap.actions[3].key = Key::NumpadMemorySubtract;
	let mut run = play(scene, project).unwrap();
	let hud = run
		.play_status_with_input(Some(&remap))
		.unwrap()
		.gameplay
		.unwrap();
	assert!(hud.objective.contains("[Q]"));
	let detail = hud.detail.unwrap();
	assert!(
		detail.contains("[PrevTrack]") && detail.contains("[NumMemSubtract]"),
		"{detail}"
	);
	assert!(detail.len() <= GameplayStatus::MAX_TEXT_BYTES);
	assert!(status(&run).objective.contains("[E]"));
	press(&mut run, "KeyE");
	let greeting = status(&run).detail.unwrap();
	assert!(greeting.contains('界') && greeting.len() <= GameplayStatus::MAX_TEXT_BYTES);
}
