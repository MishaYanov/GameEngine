mod support;

use engine_core::{
	BackendErrorCode, Engine, EngineBuilder, Key,
	character_controller::{CharacterControllerComponent, CharacterControllerSettings},
	command::{EditorCommandDto as Command, EditorCommandRequest},
	components::{ComponentId, NO_MESH_PATH, PlayerControllerComponent, PlayerControllerSettings},
	input::GameInputBinding,
	project::{ProjectData, RegionBounds, WorldRegion},
	scene_catalog::{SceneDescriptor, SceneId},
	scene_data::{ColliderData, EntityData},
};
use support::{key, scene};

fn body(name: &str, position: [f32; 3], half_extents: [f32; 3]) -> EntityData {
	EntityData::new(key(name), name, NO_MESH_PATH)
		.with_transform(engine_core::scene_data::TransformData {
			position,
			..Default::default()
		})
		.with_collider(Some(ColliderData::Box {
			half_extents,
			offset: [0.0; 3],
			interaction: Default::default(),
		}))
		.with_renderable(false)
}

fn fixture() -> (Engine, SceneId, SceneId) {
	let mut player = body("player", [1.0, 0.9, 1.0], [0.35, 0.9, 0.35]);
	player.character_controller = Some(CharacterControllerComponent {
		id: ComponentId::new("motor").unwrap(),
		enabled: true,
		settings: CharacterControllerSettings::default(),
	});
	player.player_controller = Some(Box::new(PlayerControllerComponent {
		id: ComponentId::new("player-input").unwrap(),
		enabled: true,
		settings: PlayerControllerSettings {
			local: true,
			..Default::default()
		},
	}));
	let world_data = scene(vec![player]);
	let mut project = ProjectData::for_scene("World", "scenes/world.json", &scene(vec![])).unwrap();
	let profile = project.input_profile.get_or_insert_with(Default::default);
	profile.actions.push(GameInputBinding {
		id: "jump".into(),
		key: Key::Space,
		animation_parameter: None,
	});
	let world = project.startup_scene_id.clone();
	let cell = SceneId::new("cell-a01").unwrap();
	project
		.scenes
		.insert(SceneDescriptor::new(cell.clone(), "scenes/cell-a01.json").unwrap())
		.unwrap();
	project.world_regions.push(WorldRegion {
		world: world.clone(),
		scene: cell.clone(),
		bounds: RegionBounds {
			min: [0.0, -2.0, 0.0],
			max: [10.0, 5.0, 10.0],
		},
		preload_distance: 1.0,
		release_distance: 2.0,
	});
	let cell_data = scene(vec![
		body("floor", [5.0, -0.5, 5.0], [5.0, 0.5, 5.0]),
		body("wall", [4.0, 1.25, 4.0], [0.5, 1.25, 0.5]),
	]);
	let engine = EngineBuilder::new(world_data, project)
		.with_scenes(vec![(cell.clone(), cell_data)])
		.build()
		.unwrap();
	(engine, world, cell)
}

fn execute(engine: &mut Engine, command: Command) {
	engine
		.execute(EditorCommandRequest {
			expected_revision: engine.session().revision(),
			command,
		})
		.unwrap();
}

#[test]
fn start_from_an_open_cell_prepares_its_ground_and_preserves_the_edit_document() {
	let (mut engine, world, cell) = fixture();
	execute(
		&mut engine,
		Command::SwitchScene {
			scene_id: cell.clone(),
		},
	);
	let before = engine.session().authored_document();
	let starting_revision = engine.session().revision();
	let receipt = engine
		.start_play_from_here(starting_revision, world.clone(), [7.0, 0.05, 7.0], None)
		.unwrap();
	assert!(receipt.changes.full_resync);
	assert_eq!(receipt.revision, starting_revision + 1);
	assert_eq!(engine.session().active_scene_id(), &cell);
	assert_eq!(engine.session().play_scene_id(), Some(&world));
	assert_eq!(engine.session().resident_regions(), vec![cell.clone()]);
	let player = engine.session().streaming_focus().unwrap();
	assert_eq!([player[0], player[2]], [7.0, 7.0]);
	assert!((0.9..0.902).contains(&player[1]), "{player:?}");
	engine.tick(1.0 / 60.0).unwrap();
	let focus = engine.session().play_route_focus().unwrap();
	assert_eq!(focus.tick, 1);
	assert_eq!(focus.grounded, Some(true));
	execute(&mut engine, Command::StopPlay);
	assert!(engine.session().play_route_focus().is_none());
	assert_eq!(engine.session().active_scene_id(), &cell);
	assert_eq!(engine.session().authored_document(), before);
	assert!(engine.session().play_scene_id().is_none());
	execute(&mut engine, Command::SwitchScene { scene_id: world });
	execute(&mut engine, Command::StartPlay);
	assert_eq!(engine.session().streaming_focus(), Some([1.0, 0.9, 1.0]));
}

#[test]
fn blocked_stale_and_outside_starts_leave_revision_and_authored_pose_intact() {
	let (mut engine, world, _) = fixture();
	let before = engine.session().authored_document();
	let current = engine.session().revision();
	let stale = engine
		.start_play_from_here(current + 1, world.clone(), [7.0, 0.0, 7.0], None)
		.unwrap_err();
	assert_eq!(stale.code, BackendErrorCode::Conflict);
	for (position, error) in [
		([4.0, 0.0, 4.0], "cannot fit"),
		([11.0, 0.0, 7.0], "inside the streamed world"),
		([7.0, 4.0, 7.0], "solid, flat ground"),
		([f32::NAN, 0.0, 0.0], "must be finite"),
	] {
		let rejected = engine
			.start_play_from_here(current, world.clone(), position, None)
			.unwrap_err();
		assert!(rejected.message.contains(error), "{rejected}");
	}
	assert_eq!(engine.session().revision(), current);
	assert_eq!(engine.session().authored_document(), before);
	assert!(!engine.session().is_playing());
}
