mod support;

use engine_core::{
	Engine, SceneData,
	asset_catalog::AssetId,
	collider::ColliderInteraction,
	command::{EditorCommandDto as Command, EditorCommandRequest},
	components::{
		ComponentData, ComponentId, ComponentRecord, NO_MESH_PATH, TERRAIN_TILE_TYPE,
		TerrainTileSettings,
	},
	editor::PrefabData,
	project::{ProjectData, RegionBounds, WorldRegion},
	scene_catalog::SceneId,
	scene_data::{EntityData, MaterialOverrideData},
};
use serde_json::{Value, json};
use support::{entity, key, scene};

fn record() -> ComponentRecord {
	ComponentRecord {
		id: ComponentId::new("terrain").unwrap(),
		schema_version: 1,
		enabled: true,
		data: ComponentData::TerrainTile {
			settings: TerrainTileSettings {
				asset_id: AssetId::new("fae4e991-86f4-4525-b496-44acf35c5f25").unwrap(),
				max_walkable_slope_degrees: 55.0,
				interaction: ColliderInteraction::default(),
			},
		},
	}
}

fn tile() -> EntityData {
	let mut tile = EntityData::new(key("hill"), "Hill", NO_MESH_PATH).with_renderable(false);
	tile.put_component(record(), false).unwrap();
	tile
}

#[test]
fn terrain_component_roundtrips_as_a_catalog_reference_in_both_scene_forms() {
	let tile = tile();
	let document = scene(vec![tile.clone()]);
	let disk = document.to_json().unwrap();
	let json: Value = serde_json::from_str(&disk).unwrap();
	let component = &json["entities"][0]["components"][0];
	assert_eq!(component["data"]["kind"], "terrain_tile");
	assert_eq!(
		component["data"]["settings"]["max_walkable_slope_degrees"],
		55.0
	);
	assert!(json["entities"][0].get("terrain_tile").is_none());
	assert_eq!(SceneData::from_json(&disk).unwrap().entities[0], tile);
	let projection = serde_json::to_value(&tile).unwrap();
	assert_eq!(projection["terrain_tile"]["id"], "terrain");
	assert_eq!(projection["component_views"][0], *component);
	assert_eq!(
		serde_json::from_value::<EntityData>(projection).unwrap(),
		tile
	);
	assert!(
		engine_core::components::descriptors()
			.iter()
			.any(|entry| entry.type_id == TERRAIN_TILE_TYPE && entry.max_per_object == 1)
	);
	let mut old_schema = json;
	old_schema["schema_version"] = json!(7);
	assert!(
		SceneData::from_json(&old_schema.to_string())
			.unwrap_err()
			.contains("Unsupported schema version")
	);

	let ordinary = entity("ordinary", [0.0; 3]);
	let old = scene(vec![ordinary.clone()]).to_json().unwrap();
	assert!(!old.contains("terrain_tile"));
	assert_eq!(SceneData::from_json(&old).unwrap().entities[0], ordinary);
	assert!(
		serde_json::to_value(&ordinary)
			.unwrap()
			.get("terrain_tile")
			.is_none()
	);
}

#[test]
fn terrain_rejects_invalid_settings_and_scene_attachment() {
	for slope in [-1.0, 90.0, f32::NAN, f32::INFINITY] {
		let mut invalid = tile();
		invalid
			.terrain_tile
			.as_mut()
			.unwrap()
			.settings
			.max_walkable_slope_degrees = slope;
		assert!(scene(vec![invalid]).validate().is_err());
	}
	let mut sensor = tile();
	sensor
		.terrain_tile
		.as_mut()
		.unwrap()
		.settings
		.interaction
		.sensor = true;
	assert!(scene(vec![sensor]).validate().is_err());

	let mut tilted = tile();
	tilted.transform.rotation[1] = 0.1;
	assert!(scene(vec![tilted]).validate().is_err());
	let mut scaled = tile();
	scaled.transform.scale[0] = 2.0;
	assert!(scene(vec![scaled]).validate().is_err());
	let parent = entity("parent", [0.0; 3]);
	assert!(
		scene(vec![tile().with_parent(Some(parent.key.clone())), parent])
			.validate()
			.is_err()
	);
	let mut mesh = entity("mesh", [0.0; 3]);
	mesh.terrain_tile = tile().terrain_tile;
	assert!(scene(vec![mesh]).validate().is_err());

	let mut malformed = serde_json::to_value(record()).unwrap();
	malformed["data"]["settings"]["asset_id"] = json!("models/tile.terrain-tile");
	assert!(serde_json::from_value::<ComponentRecord>(malformed).is_err());
}

#[test]
fn terrain_tint_is_an_opaque_scene_material_that_roundtrips() {
	let mut terrain = tile();
	let material = MaterialOverrideData {
		base_color_factor: [0.25, 0.5, 0.75, 1.0],
		binding: None,
		saturation: None,
		source_graph: None,
		pbr: None,
	};
	terrain.material = Some(material.clone());
	let disk = scene(vec![terrain]).to_json().unwrap();
	let saved: Value = serde_json::from_str(&disk).unwrap();
	assert_eq!(saved["entities"][0]["terrain_tint"], json!([0.25, 0.5, 0.75]));
	let mut reopened = SceneData::from_json(&disk).unwrap();
	assert_eq!(reopened.entities[0].material.as_ref(), Some(&material));
	reopened.entities[0].material.as_mut().unwrap().binding =
		Some(engine_core::material::definition::MaterialBinding {
			asset_id: AssetId::generate(),
			overrides: Default::default(),
		});
	assert!(reopened.to_json().unwrap_err().contains("binding"));
	reopened.entities[0].material.as_mut().unwrap().binding = None;
	reopened.entities[0].material.as_mut().unwrap().saturation = Some(0.0);
	assert!(reopened.to_json().unwrap_err().contains("saturation"));
	for (channel, invalid) in [(3, 0.5), (0, -0.1), (1, f32::NAN)] {
		let mut invalid_material = material.clone();
		invalid_material.base_color_factor[channel] = invalid;
		reopened.entities[0].material = Some(invalid_material);
		assert!(reopened.validate().is_err());
	}
	let mut unattached = saved;
	unattached["entities"][0]["components"] = json!([]);
	assert!(SceneData::from_json(&unattached.to_string()).is_err());
}

#[test]
fn terrain_tiles_are_excluded_from_regions_and_prefabs() {
	let document = scene(vec![tile()]);
	let region = WorldRegion {
		world: SceneId::new("world").unwrap(),
		scene: SceneId::new("cell").unwrap(),
		bounds: RegionBounds {
			min: [0.0; 3],
			max: [10.0; 3],
		},
		preload_distance: 15.0,
		release_distance: 20.0,
	};
	assert!(
		region
			.validate_content(&document)
			.unwrap_err()
			.contains("Terrain Tile")
	);
	let prefab = PrefabData {
		schema_version: PrefabData::SCHEMA_VERSION,
		entities: document.entities,
		gameplay: None,
		reference_slots: Default::default(),
		composition: Default::default(),
	};
	assert!(prefab.validate().unwrap_err().contains("Terrain Tiles"));
}

#[test]
fn generic_component_commands_preserve_the_authored_tile_revision() {
	let document = scene(vec![tile()]);
	let project = ProjectData::for_scene("Terrain", "scenes/main.json", &document).unwrap();
	let mut engine = Engine::new(document, project).unwrap();
	let before = engine.session().authored_document();
	let revision = engine.session().revision();
	for command in [
		Command::AddComponent {
			key: "hill".into(),
			component: record(),
		},
		Command::ReplaceComponent {
			key: "hill".into(),
			component: record(),
		},
		Command::RemoveComponent {
			key: "hill".into(),
			component_id: record().id,
		},
		Command::SetComponentEnabled {
			key: "hill".into(),
			component_id: record().id,
			enabled: false,
		},
	] {
		let error = engine
			.execute(EditorCommandRequest {
				expected_revision: revision,
				command,
			})
			.unwrap_err();
		assert!(error.to_string().contains("terrain editor"));
		assert_eq!(engine.session().revision(), revision);
		assert_eq!(engine.session().authored_document(), before);
	}
}
