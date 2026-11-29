use std::{fs, path::PathBuf, sync::Arc};

use engine_core::{
	EntityKey, SceneData, asset_catalog::AssetId, project::ProjectData, scene_data::EntityData,
	simulation_session::SimulationSession,
};

struct Scratch(PathBuf);

impl Drop for Scratch {
	fn drop(&mut self) {
		let _ = fs::remove_dir_all(&self.0);
	}
}

#[test]
fn starter_opens_plays_and_packages_with_the_generic_engine() {
	let scratch = Scratch(
		std::env::temp_dir().join(format!("first-playable-{}", AssetId::generate().as_str())),
	);
	fs::create_dir(&scratch.0).unwrap();
	let root =
		compiler::create_first_playable_project("Key Room", scratch.0.to_str().unwrap()).unwrap();
	assert!(
		compiler::create_first_playable_project("Key Room", scratch.0.to_str().unwrap()).is_err()
	);
	let project = ProjectData::load(&root.join("project.json")).unwrap();
	assert_eq!(project.name, "Key Room");
	assert!(project.gameplay_module.is_none());
	let assets = root.join("assets");
	let scene = Arc::new(
		SceneData::from_json(&fs::read_to_string(assets.join("scenes/main.json")).unwrap())
			.unwrap(),
	);
	assert!(project.game_hud.is_some());
	assert_eq!(
		scene.default_game_camera.as_ref().unwrap().as_str(),
		"player-camera"
	);

	let actor = EntityKey::new("player").unwrap();
	let mut play = SimulationSession::new(project.clone(), scene.clone()).unwrap();
	assert!(entity(&play, "gate").collision_enabled);
	drive(&mut play, &actor, [-1.0, 0.0], 29);
	drive(&mut play, &actor, [0.0, -1.0], 72);
	assert!(!entity(&play, "gate").collision_enabled);
	assert!(!entity(&play, "bronze-key").renderable);
	drive(&mut play, &actor, [1.0, 0.0], 33);
	drive(&mut play, &actor, [0.0, -1.0], 90);
	assert!(entity(&play, "player").transform.position[2] < -4.0);
	let restarted = SimulationSession::new(project.clone(), scene).unwrap();
	assert!(entity(&restarted, "gate").collision_enabled);
	assert!(entity(&restarted, "bronze-key").renderable);

	let prepared = compiler::prepare_project(&project, &assets).unwrap();
	let export = scratch.0.join("export");
	fs::create_dir(&export).unwrap();
	let staged = compiler::stage_prepared_project(&prepared, export.to_str().unwrap()).unwrap();
	for file in ["assets/models/block.glb", "assets/ui/play-prompt.ui.json"] {
		assert_eq!(
			fs::read(root.join(file)).unwrap(),
			fs::read(staged.path().join(file)).unwrap()
		);
	}
}

fn entity<'a>(session: &'a SimulationSession, key: &str) -> &'a EntityData {
	session
		.world()
		.data()
		.entities
		.iter()
		.find(|entity| entity.key.as_str() == key)
		.unwrap()
}

fn drive(session: &mut SimulationSession, actor: &EntityKey, direction: [f32; 2], steps: u32) {
	session
		.set_character_input(actor, direction, false)
		.unwrap();
	for _ in 0..steps {
		session.tick(1.0 / 60.0).unwrap();
	}
}
