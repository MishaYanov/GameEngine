mod support;

use engine_core::{
	Engine, SceneData,
	asset_catalog::AssetId,
	command::{
		EditorCommandDto, EditorCommandRequest, TransformDto, TransformEditDto, TransformSpace,
	},
	components::{ComponentData, ComponentId, ComponentRecord, NO_MESH_PATH, WaterSurfaceSettings},
	editor::{PrefabData, WaterSurfaceEdit},
	project::{ProjectData, RegionBounds, WorldRegion},
	scene_catalog::SceneId,
	scene_data::{ColliderData, EntityData},
};
use support::{entity, key, scene};

fn component(asset_id: AssetId) -> ComponentRecord {
	ComponentRecord {
		id: ComponentId::new("water-surface").unwrap(),
		schema_version: 1,
		enabled: true,
		data: ComponentData::WaterSurface {
			settings: WaterSurfaceSettings { asset_id },
		},
	}
}

fn surface(asset_id: AssetId) -> EntityData {
	let mut object = EntityData::new(key("pond"), "Pond", NO_MESH_PATH).with_renderable(false);
	object.put_component(component(asset_id), false).unwrap();
	object
}

fn command(engine: &mut Engine, command: EditorCommandDto) -> Result<(), String> {
	engine
		.execute(EditorCommandRequest {
			expected_revision: engine.session().revision(),
			command,
		})
		.map(|_| ())
		.map_err(|err| err.to_string())
}

#[test]
fn water_surface_roundtrips_in_both_scene_forms_and_requires_current_schema() {
	let asset_id = AssetId::generate();
	let mut object = surface(asset_id.clone());
	object.transform.position = [24.0, 1.5, 13.0];
	let document = scene(vec![object.clone()]);
	let stored = document.to_json().unwrap();
	let mut stored_json: serde_json::Value = serde_json::from_str(&stored).unwrap();
	let component = &stored_json["entities"][0]["components"][0];
	assert_eq!(component["data"]["kind"], "water_surface");
	assert_eq!(component["data"]["settings"]["asset_id"], asset_id.as_str());
	assert!(stored_json["entities"][0].get("water_surface").is_none());
	assert_eq!(SceneData::from_json(&stored).unwrap().entities[0], object);
	let projection = serde_json::to_value(&document).unwrap();
	assert_eq!(
		projection["entities"][0]["water_surface"]["settings"]["asset_id"],
		asset_id.as_str()
	);
	assert_eq!(projection["entities"][0]["component_views"][0], *component);
	assert_eq!(
		serde_json::from_value::<SceneData>(projection)
			.unwrap()
			.entities[0],
		object
	);
	stored_json["schema_version"] = serde_json::json!(7);
	assert!(
		SceneData::from_json(&stored_json.to_string())
			.unwrap_err()
			.contains("Unsupported schema version")
	);
	assert!(
		engine_core::components::descriptors()
			.iter()
			.any(|descriptor| {
				descriptor.type_id == "engine.water_surface" && descriptor.max_per_object == 1
			})
	);
}

#[test]
fn water_must_be_a_standalone_root_and_cannot_enter_props_or_streamed_regions() {
	let object = surface(AssetId::generate());
	let mut scaled = object.clone();
	scaled.transform.scale = [2.0; 3];
	assert!(scene(vec![scaled]).validate().is_err());
	let mut mesh = object.clone();
	mesh.model_path = "models/mesh.glb".into();
	assert!(scene(vec![mesh]).validate().is_err());
	let mut collider = object.clone();
	collider.collider = Some(ColliderData::Box {
		half_extents: [1.0; 3],
		offset: [0.0; 3],
		interaction: Default::default(),
	});
	assert!(scene(vec![collider]).validate().is_err());
	let child = entity("child", [0.0; 3]).with_parent(Some(object.key.clone()));
	assert!(scene(vec![object.clone(), child]).validate().is_err());
	let parent = entity("parent", [0.0; 3]);
	assert!(
		scene(vec![
			parent.clone(),
			object.clone().with_parent(Some(parent.key)),
		])
		.validate()
		.is_err()
	);
	let prefab = PrefabData {
		schema_version: PrefabData::SCHEMA_VERSION,
		composition: Default::default(),
		entities: vec![object.clone()],
		gameplay: None,
		reference_slots: Default::default(),
	};
	assert!(PrefabData::from_json(&serde_json::to_string(&prefab).unwrap()).is_err());
	let region = WorldRegion {
		world: SceneId::new("world").unwrap(),
		scene: SceneId::new("region").unwrap(),
		bounds: RegionBounds {
			min: [-10.0; 3],
			max: [10.0; 3],
		},
		preload_distance: 6.0,
		release_distance: 9.0,
	};
	assert!(
		region
			.validate_content(&scene(vec![object]))
			.unwrap_err()
			.contains("Water Surface")
	);
}

#[test]
fn water_publication_checks_revisions_and_uses_one_undoable_edit() {
	let data = scene(vec![entity("other", [0.0; 3])]);
	let project = ProjectData::for_scene("Water", "scenes/water.json", &data).unwrap();
	let scene_id = project.startup_scene_id.clone();
	let mut engine = Engine::new(data, project).unwrap();
	let before = engine.session().authored_document();
	let original = AssetId::generate();
	let position = [8.0, 1.0, -7.0];
	let place = || WaterSurfaceEdit::Place {
		key: key("pond"),
		name: "Original pond".into(),
		position,
		settings: WaterSurfaceSettings {
			asset_id: original.clone(),
		},
	};
	assert!(
		engine
			.publish_water_surface(&scene_id, 0, place(), |_| Err("write failed".into()))
			.is_err()
	);
	assert_eq!(engine.session().authored_document(), before);
	assert_eq!(engine.session().revision(), 0);
	let placed = engine
		.publish_water_surface(&scene_id, 0, place(), |candidate| {
			assert_eq!(candidate.entities[1].transform.position, position);
			Ok(())
		})
		.unwrap();
	assert!(placed.changes.topology_changed);
	assert_eq!(engine.session().selection(), [key("pond")]);
	let replacement = AssetId::generate();
	let replace = || WaterSurfaceEdit::Replace {
		key: key("pond"),
		previous_asset_id: original.clone(),
		asset_id: replacement.clone(),
	};
	assert!(
		engine
			.publish_water_surface(&scene_id, 0, replace(), |_| panic!("stale publish"))
			.is_err()
	);
	assert!(
		engine
			.publish_water_surface(
				&scene_id,
				engine.session().revision(),
				WaterSurfaceEdit::Replace {
					key: key("pond"),
					previous_asset_id: AssetId::generate(),
					asset_id: replacement.clone(),
				},
				|_| panic!("wrong source publish"),
			)
			.is_err()
	);
	let before_update = engine.session().authored_document();
	let receipt = engine
		.publish_water_surface(
			&scene_id,
			engine.session().revision(),
			replace(),
			|_| Ok(()),
		)
		.unwrap();
	assert!(receipt.changes.topology_changed);
	let after_update = engine.session().authored_document();
	assert_eq!(after_update.entities[1].key, key("pond"));
	assert_eq!(after_update.entities[1].name, "Original pond");
	assert_eq!(after_update.entities[1].transform.position, position);
	assert_eq!(
		after_update.entities[1]
			.water_surface
			.as_ref()
			.unwrap()
			.settings
			.asset_id,
		replacement
	);
	command(&mut engine, EditorCommandDto::Undo).unwrap();
	assert_eq!(engine.session().authored_document(), before_update);
	command(&mut engine, EditorCommandDto::Redo).unwrap();
	assert_eq!(engine.session().authored_document(), after_update);
}

#[test]
fn generic_editor_commands_cannot_publish_or_duplicate_water() {
	let asset = AssetId::generate();
	let data = scene(vec![surface(asset.clone()), entity("other", [0.0; 3])]);
	let project = ProjectData::for_scene("Water", "scenes/water.json", &data).unwrap();
	let mut engine = Engine::new(data, project).unwrap();
	let before = engine.session().authored_document();
	assert!(
		command(
			&mut engine,
			EditorCommandDto::AddComponent {
				key: "other".into(),
				component: component(asset),
			}
		)
		.is_err()
	);
	assert!(
		command(
			&mut engine,
			EditorCommandDto::ReplaceComponent {
				key: "pond".into(),
				component: component(AssetId::generate()),
			}
		)
		.is_err()
	);
	assert!(
		command(
			&mut engine,
			EditorCommandDto::RemoveComponent {
				key: "pond".into(),
				component_id: ComponentId::new("water-surface").unwrap(),
			}
		)
		.is_err()
	);
	command(
		&mut engine,
		EditorCommandDto::Select {
			keys: vec!["pond".into()],
		},
	)
	.unwrap();
	assert!(
		command(
			&mut engine,
			EditorCommandDto::DuplicateSelection { offset: [0.0; 3] },
		)
		.is_err()
	);
	assert!(
		command(
			&mut engine,
			EditorCommandDto::SetTransforms {
				edits: vec![TransformEditDto {
					key: "pond".into(),
					transform: TransformDto {
						position: [1.0, 0.0, 0.0],
						..Default::default()
					},
				}],
				space: TransformSpace::Local,
				snap: false,
			}
		)
		.is_err()
	);
	assert_eq!(engine.session().authored_document(), before);
}
