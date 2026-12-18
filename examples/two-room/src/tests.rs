use crate::{Factory, paint::Progress};
use engine_core::{
	Engine, EngineBuilder, SceneData,
	command::{EditorCommandDto as Command, EditorCommandRequest},
	project::ProjectData,
	scene_catalog::SceneId,
};
use std::sync::Arc;

fn play(remove_seal: bool) -> Engine {
	let project = ProjectData::from_json(include_str!("../project/project.json")).unwrap();
	let mut studio =
		SceneData::from_json(include_str!("../project/assets/scenes/studio.json")).unwrap();
	if remove_seal {
		studio.entities.retain(|e| e.key.as_str() != "seal");
	}
	let hall = SceneData::from_json(include_str!("../project/assets/scenes/hall.json")).unwrap();
	let mut engine = EngineBuilder::new(studio, project)
		.with_scenes(vec![(SceneId::new("hall").unwrap(), hall)])
		.module_factory(Arc::new(Factory))
		.build()
		.unwrap();
	command(&mut engine, Command::StartPlay);
	input(&mut engine, "").unwrap();
	engine
}

fn command(engine: &mut Engine, command: Command) {
	engine
		.execute(EditorCommandRequest {
			expected_revision: engine.session().revision(),
			command,
		})
		.unwrap();
}

fn input(engine: &mut Engine, code: &str) -> Result<(), String> {
	let keys = (!code.is_empty())
		.then(|| code.to_owned())
		.into_iter()
		.collect();
	engine.set_game_keyboard_input_from_codes(&keys)?;
	if engine
		.tick(1.0 / 60.0)
		.map_err(|e| e.to_string())?
		.requested_scene
		.is_some()
	{
		let (scene, _) = engine.prepare_pending_play_scene().unwrap();
		engine.commit_play_scene(scene).unwrap();
	}
	Ok(())
}

fn press(engine: &mut Engine, code: &str) {
	input(engine, code).unwrap();
	input(engine, "").unwrap();
}

#[test]
fn missing_seal_rejects_progress_and_bucket_change() {
	let mut engine = play(true);
	press(&mut engine, "KeyW");
	let world = engine.session().render_document();
	let before = engine
		.session()
		.play_progress::<Progress>()
		.unwrap()
		.clone();
	assert_ne!(before, Progress::default());
	let err = input(&mut engine, "KeyS").unwrap_err();
	assert!(err.contains("target is missing"), "{err}");
	assert_eq!(engine.session().play_progress::<Progress>(), Some(&before));
	assert_eq!(engine.session().render_document(), world);
}

#[test]
fn round_trip_restores_both_materials_and_stop_discards_progress() {
	let mut engine = play(false);
	let authored = engine.session().authored_document();
	press(&mut engine, "KeyS");
	assert_eq!(
		engine.session().play_progress::<Progress>(),
		Some(&Progress::default())
	);
	press(&mut engine, "KeyW");
	let sample = engine.play_status().unwrap().gameplay.unwrap();
	assert_eq!(sample.objective, "Paint Azure");
	assert_eq!(sample.score, Some(0));
	press(&mut engine, "KeyS");
	let painted = engine.session().render_document();
	assert_ne!(painted, authored);
	for _ in 0..2 {
		press(&mut engine, "KeyW");
		assert_eq!(
			engine
				.play_status()
				.unwrap()
				.gameplay
				.unwrap()
				.detail
				.as_deref(),
			Some("Hall arrived")
		);
		press(&mut engine, "KeyW");
		assert_eq!(engine.session().render_document(), painted);
		press(&mut engine, "KeyS");
		let status = engine.play_status().unwrap().gameplay.unwrap();
		assert!(status.completed);
		assert_eq!(status.score, Some(1));
	}
	command(&mut engine, Command::StopPlay);
	assert_eq!(engine.session().render_document(), authored);
	assert!(engine.session().play_progress::<Progress>().is_none());
}
