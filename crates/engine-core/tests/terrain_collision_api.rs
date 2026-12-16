mod support;

use engine_core::{
	EngineBuilder, SceneData,
	asset_catalog::AssetId,
	collider::{ColliderData, HeightfieldData},
	collision::{CollisionWorld, debug_shapes_with_prepared_terrain},
	command::{EditorCommandDto, EditorCommandRequest},
	components::{ComponentData, ComponentId, ComponentRecord, NO_MESH_PATH, TerrainTileSettings},
	editor::PrefabData,
	game_session::GameSession,
	project::ProjectData,
	scene_catalog::{SceneDescriptor, SceneId},
	scene_data::{EntityData, TransformData},
	simulation_session::ConfiguredBehaviorFactory,
	world::{PreparedTerrainColliders, RuntimeWorld, TerrainColliderResolver, WorldChange},
};
use std::sync::{Arc, Mutex};
use support::{entity, key, scene};

fn asset() -> AssetId {
	AssetId::new("fae4e991-86f4-4525-b496-44acf35c5f25").unwrap()
}

fn tile() -> EntityData {
	let mut tile = EntityData::new(key("hill"), "Hill", NO_MESH_PATH).with_renderable(false);
	tile.put_component(
		ComponentRecord {
			id: ComponentId::new("terrain").unwrap(),
			schema_version: 1,
			enabled: true,
			data: ComponentData::TerrainTile {
				settings: TerrainTileSettings {
					asset_id: asset(),
					max_walkable_slope_degrees: 55.0,
					interaction: Default::default(),
				},
			},
		},
		false,
	)
	.unwrap();
	tile
}

fn field(diagonal: u8) -> HeightfieldData {
	HeightfieldData {
		columns: 2,
		rows: 2,
		cell_size: [1.0; 2],
		offset: [0.0; 3],
		heights: Arc::new([0.0, 0.0, 0.0, 1.0]),
		diagonals: Arc::new([diagonal]),
		max_walkable_slope_degrees: 55.0,
		interaction: Default::default(),
	}
}

fn terrain(diagonal: u8) -> PreparedTerrainColliders {
	PreparedTerrainColliders::new([(key("hill"), asset(), field(diagonal))]).unwrap()
}

#[test]
fn runtime_requires_a_matching_terrain_pin_and_allows_unprepared_disabled_tiles() {
	let document = Arc::new(scene(vec![tile()]));
	assert!(matches!(
		RuntimeWorld::new(Arc::clone(&document)),
		Err(error) if error.contains("requires prepared collision data")
	));
	let wrong_revision =
		PreparedTerrainColliders::new([(key("hill"), AssetId::generate(), field(0))]).unwrap();
	assert!(matches!(
		RuntimeWorld::with_prepared_terrain(Arc::clone(&document), wrong_revision),
		Err(error) if error.contains("authored revision and settings")
	));
	let mut wrong_settings = field(0);
	wrong_settings.max_walkable_slope_degrees = 45.0;
	let wrong_settings =
		PreparedTerrainColliders::new([(key("hill"), asset(), wrong_settings)]).unwrap();
	assert!(RuntimeWorld::with_prepared_terrain(Arc::clone(&document), wrong_settings).is_err());
	assert!(PreparedTerrainColliders::new([(key("hill"), asset(), field(2))]).is_err());
	assert!(
		PreparedTerrainColliders::new([
			(key("hill"), asset(), field(0)),
			(key("hill"), asset(), field(0)),
		])
		.is_err()
	);
	assert!(RuntimeWorld::with_prepared_terrain(Arc::new(scene(Vec::new())), terrain(0)).is_err());

	let mut disabled = tile();
	disabled.terrain_tile.as_mut().unwrap().enabled = false;
	let mut inactive = tile();
	inactive.active = false;
	for entity in [disabled, inactive] {
		let world = RuntimeWorld::new(Arc::new(scene(vec![entity]))).unwrap();
		assert!(world.effective_collider(0).is_none());
	}
}

#[test]
fn prepared_collision_preserves_diagonal_and_data_across_updates() {
	let mut contact_times = Vec::new();
	for diagonal in [0, 1] {
		let mut body = entity("body", [0.5, 2.0, 0.5]);
		body.collider = Some(ColliderData::Box {
			half_extents: [0.05; 3],
			offset: [0.0; 3],
			interaction: Default::default(),
		});
		let document: Arc<SceneData> = Arc::new(scene(vec![tile(), body]));
		let mut world =
			RuntimeWorld::with_prepared_terrain(Arc::clone(&document), terrain(diagonal)).unwrap();
		let mut collision = CollisionWorld::new(&world).unwrap();
		assert_eq!(collision.collider_count(), 2);
		let (heights, diagonals) = {
			assert!(world.data().entities[0].collider.is_none());
			let ColliderData::Heightfield(before) = world.effective_collider(0).unwrap() else {
				panic!("terrain did not provide a heightfield");
			};
			(Arc::clone(&before.heights), Arc::clone(&before.diagonals))
		};
		let touched_tile = WorldChange {
			changed_entities: vec![key("hill")],
			..WorldChange::default()
		};
		collision.synchronize(&world, &touched_tile).unwrap();
		let full = WorldChange {
			topology_changed: true,
			..WorldChange::default()
		};
		collision.synchronize(&world, &full).unwrap();
		let motion = collision
			.move_entity(&mut world, &key("body"), [0.0, -4.0, 0.0])
			.unwrap();
		assert_eq!(motion.blocked_by, Some(key("hill")));
		contact_times.push(motion.contacts[0].fraction);

		let ColliderData::Heightfield(after) = world.effective_collider(0).unwrap() else {
			panic!("terrain did not retain its heightfield");
		};
		assert!(Arc::ptr_eq(&heights, &after.heights));
		assert!(Arc::ptr_eq(&diagonals, &after.diagonals));
		assert_eq!(
			debug_shapes_with_prepared_terrain(&document, world.prepared_terrain_colliders())
				.unwrap()
				.len(),
			2
		);
		assert!(world.set_collision_enabled(&key("hill"), false).is_err());
		assert!(world.set_visible(&key("hill"), true).is_err());
		assert!(
			world
				.set_transform(
					&key("hill"),
					TransformData {
						position: [1.0, 0.0, 0.0],
						..TransformData::default()
					}
				)
				.is_err()
		);
	}
	assert!(
		contact_times[1] - contact_times[0] > 0.1,
		"{contact_times:?}"
	);
}

#[test]
fn game_resolves_startup_transitions_and_restarts_before_installing_a_world() {
	let document = Arc::new(scene(vec![tile()]));
	let mut project = ProjectData::for_scene("World", "scenes/main.json", &document).unwrap();
	let startup = project.startup_scene_id.clone();
	let next = SceneId::new("next").unwrap();
	project
		.scenes
		.insert(SceneDescriptor::new(next.clone(), "scenes/next.json").unwrap())
		.unwrap();
	let calls = Arc::new(Mutex::new(Vec::new()));
	let observed = Arc::clone(&calls);
	let destination = next.clone();
	let resolver: TerrainColliderResolver = Arc::new(move |id, candidate| {
		observed.lock().unwrap().push(id.clone());
		if candidate.entities[0].name == "Unreadable tile" {
			return Err("Missing terrain revision".into());
		}
		Ok(terrain(u8::from(id == &destination)))
	});

	let mut game = GameSession::with_factory_for_scene_and_terrain(
		Arc::new(project),
		startup.clone(),
		Arc::clone(&document),
		Arc::new(ConfiguredBehaviorFactory),
		Some(resolver),
	)
	.unwrap();
	assert!(game.active().world().effective_collider(0).is_some());
	let mut unreadable = (*document).clone();
	unreadable.entities[0].name = "Unreadable tile".into();
	assert!(
		game.prepare_scene(next.clone(), Arc::new(unreadable))
			.is_err()
	);
	assert_eq!(game.active().scene_id(), &startup);
	assert_eq!(game.scene_generation(), 0);
	let transition = game
		.prepare_scene(next.clone(), Arc::clone(&document))
		.unwrap();
	game.commit_scene(transition).unwrap();
	assert_eq!(game.active().scene_id(), &next);
	let ColliderData::Heightfield(active) = game.active().world().effective_collider(0).unwrap()
	else {
		panic!("terrain sidecar was lost on scene transition");
	};
	assert_eq!(&*active.diagonals, &[1]);
	let heights = Arc::clone(&active.heights);
	let prefab = PrefabData {
		schema_version: PrefabData::SCHEMA_VERSION,
		composition: Default::default(),
		entities: vec![entity("spawned-prop", [0.0; 3])],
		gameplay: None,
		reference_slots: Default::default(),
	};
	let spawn = game
		.active()
		.prepare_runtime_spawn(&prefab, &"a".repeat(64), [0.0; 3], None)
		.unwrap();
	game.active_mut().commit_runtime_spawn(spawn).unwrap();
	let ColliderData::Heightfield(after_spawn) =
		game.active().world().effective_collider(0).unwrap()
	else {
		panic!("terrain sidecar was lost on runtime spawn");
	};
	assert!(Arc::ptr_eq(&heights, &after_spawn.heights));
	let restart = game.prepare_new_game(startup.clone(), document).unwrap();
	game.commit_scene(restart).unwrap();
	assert_eq!(game.active().scene_id(), &startup);
	assert_eq!(
		*calls.lock().unwrap(),
		[startup.clone(), next.clone(), next, startup]
	);
}

#[test]
fn editor_play_uses_its_resolver_without_adding_inline_colliders() {
	let data = scene(vec![tile()]);
	let project = ProjectData::for_scene("World", "scenes/main.json", &data).unwrap();
	let mut engine = EngineBuilder::new(data, project)
		.terrain_collider_resolver(Arc::new(|_, _| Ok(terrain(0))))
		.build()
		.unwrap();
	engine
		.execute(EditorCommandRequest {
			expected_revision: engine.session().revision(),
			command: EditorCommandDto::StartPlay,
		})
		.unwrap();
	let world = engine.session().render_world().unwrap();
	assert!(world.effective_collider(0).is_some());
	assert!(world.data().entities[0].collider.is_none());
	assert!(
		engine.session().authored_document().entities[0]
			.collider
			.is_none()
	);
}

#[test]
fn editor_play_from_here_lands_on_the_authored_terrain() {
	use engine_core::{
		Key,
		character_controller::{CharacterControllerComponent, CharacterControllerSettings},
		components::{PlayerControllerComponent, PlayerControllerSettings},
		input::GameInputBinding,
	};

	let mut hill = tile();
	hill.transform.position = [0.0, 3.0, 0.0];
	let mut player = EntityData::new(key("player"), "Player", NO_MESH_PATH)
		.with_renderable(false)
		.with_transform(TransformData {
			position: [1.0, 5.0, 1.0],
			..Default::default()
		})
		.with_collider(Some(ColliderData::Box {
			half_extents: [0.35, 0.9, 0.35],
			offset: [0.0; 3],
			interaction: Default::default(),
		}));
	player.character_controller = Some(CharacterControllerComponent {
		id: ComponentId::new("motor").unwrap(),
		enabled: true,
		settings: CharacterControllerSettings::default(),
	});
	player.player_controller = Some(Box::new(PlayerControllerComponent {
		id: ComponentId::new("input").unwrap(),
		enabled: true,
		settings: PlayerControllerSettings {
			local: true,
			..Default::default()
		},
	}));
	let data = scene(vec![hill, player]);
	let mut project = ProjectData::for_scene("World", "scenes/main.json", &scene(vec![])).unwrap();
	let scene_id = project.startup_scene_id.clone();
	project
		.input_profile
		.get_or_insert_with(Default::default)
		.actions
		.push(GameInputBinding {
			id: "jump".into(),
			key: Key::Space,
			animation_parameter: None,
		});
	let mut engine = EngineBuilder::new(data, project)
		.terrain_collider_resolver(Arc::new(|_, _| {
			let mut flat = field(1);
			flat.cell_size = [4.0; 2];
			flat.heights = [0.0; 4].into();
			PreparedTerrainColliders::new([(key("hill"), asset(), flat)])
		}))
		.build()
		.unwrap();
	engine
		.start_play_from_here(
			engine.session().revision(),
			scene_id,
			[2.0, 3.02, 2.0],
			None,
		)
		.unwrap();
	let position = engine.session().streaming_focus().unwrap();
	assert_eq!([position[0], position[2]], [2.0, 2.0]);
	assert!((3.9..3.902).contains(&position[1]), "{position:?}");
	assert_eq!(
		engine.session().authored_document().entities[1]
			.transform
			.position,
		[1.0, 5.0, 1.0]
	);
}

#[test]
fn editor_foliage_and_trails_follow_the_prepared_tile_surface() {
	use engine_core::{
		asset_catalog::{AssetCatalog, AssetKind, MeshSignature, PersistentAsset},
		editor::{
			foliage::{FoliageDraft, FoliageOperation},
			trail::TrailDraft,
		},
	};

	let mut ground = tile();
	ground.transform.position = [0.0, 2.0, 0.0];
	let document = scene(vec![ground]);
	let project = ProjectData::for_scene("World", "scenes/main.json", &document).unwrap();
	let world_id = project.startup_scene_id.clone();
	let engine = EngineBuilder::new(document, project)
		.terrain_collider_resolver(Arc::new(|_, _| {
			let mut field = field(1);
			field.cell_size = [4.0; 2];
			PreparedTerrainColliders::new([(key("hill"), asset(), field)])
		}))
		.build()
		.unwrap();
	let model = AssetId::generate();
	let catalog = AssetCatalog {
		assets: vec![PersistentAsset {
			id: model.clone(),
			path: "models/oak.glb".into(),
			kind: AssetKind::Model,
			aliases: vec![],
			revision: 1,
			fingerprint: "0".repeat(64),
			bytes: 1024,
			source_path: None,
			meshes: vec![MeshSignature {
				index: 0,
				name: "Oak".into(),
				primitives: 1,
				identity: None,
			}],
			dependencies: vec![],
		}],
		..Default::default()
	};
	let foliage = FoliageDraft {
		scene_id: world_id.clone(),
		center_xz: [3.0, 3.0],
		radius_metres: 0.25,
		surface: Default::default(),
		operation: FoliageOperation::Paint {
			seed: 36,
			count: 4,
			minimum_spacing_metres: 0.02,
			scale_range: [1.0; 2],
			yaw_range_degrees: [0.0; 2],
			palette: serde_json::from_value(serde_json::json!([
				{"asset_id": model, "weight": 1.0}
			]))
			.unwrap(),
			trunk_collider: false,
		},
	};
	let trail = TrailDraft {
		world_id,
		object_key: None,
		name: "Terrain trail".into(),
		points: vec![[0.5, 0.0, 0.5], [3.0, 0.0, 3.0]],
		width_metres: 0.25,
		foliage_clearance_metres: 0.0,
	};
	let y_at = |[x, _, z]: [f32; 3]| 2.0 + ((x + z) * 0.25 - 1.0).max(0.0);
	let session = engine.session();
	let plants = session
		.preview_foliage(session.revision(), &foliage, &catalog)
		.unwrap();
	assert_eq!(plants.placements.len(), 4);
	for plant in plants.placements {
		assert!((plant.position[1] - y_at(plant.position)).abs() < 1.0e-6);
	}
	let plan = session
		.preview_world_trail(session.revision(), &trail)
		.unwrap();
	assert_eq!(plan.points[0][1], 2.0);
	assert_eq!(plan.points.last().unwrap()[1], 2.5);
	assert!(
		plan.points
			.iter()
			.all(|&point| (point[1] - y_at(point)).abs() < 1.0e-6)
	);
}
