//! End-to-end project asset publication without a renderer.

use std::{fs, path::PathBuf};

use engine_core::{
	EntityKey,
	asset_catalog::{AssetId, AssetKind, CATALOG_FILE},
	editor::PrefabData,
	material::definition::{MaterialBinding, MaterialDefinition, MaterialValue},
	scene_data::{EntityData, MaterialOverrideData},
};
use runtime::assets::project_assets::{
	prepare_material, prepare_particle_sprite_import, prepare_prefab,
};

const PATH: &str = "paint.material.json";
const IMAGE: &[u8] = include_bytes!("../../../compiler/tests/fixtures/sky-panorama-4x2.png");

struct Fixture(PathBuf);

impl Fixture {
	fn new() -> Self {
		let root =
			std::env::temp_dir().join(format!("material-publish-{}", AssetId::generate().as_str()));
		fs::create_dir(&root).unwrap();
		Self(root)
	}

	fn texture(&self, destination: &str) -> AssetId {
		let source = self.0.join("external.png");
		fs::write(&source, IMAGE).unwrap();
		prepare_particle_sprite_import(&self.0, &source, destination)
			.unwrap()
			.publish()
			.unwrap()
			.id
	}
}

impl Drop for Fixture {
	fn drop(&mut self) {
		let _ = fs::remove_dir_all(&self.0);
	}
}

#[test]
fn material_publication_keeps_identity_and_rejects_stale_edits() {
	let fixture = Fixture::new();
	let root = &fixture.0;
	let mut definition = MaterialDefinition::default();
	assert!(prepare_material(root, "paint.json", None, &definition).is_err());
	let create = prepare_material(root, PATH, None, &definition).unwrap();
	assert!(!root.join(PATH).exists());
	assert!(!root.join(CATALOG_FILE).exists());
	let created = create.publish().unwrap();
	assert_eq!(created.kind, AssetKind::Material);
	assert_eq!(created.revision, 1);
	let previous = Some((&created.id, created.fingerprint.as_str()));
	let stale = prepare_material(root, PATH, previous, &definition).unwrap();
	definition
		.parameters
		.insert("saturation".into(), MaterialValue::Float(0.25));
	let changed = prepare_material(root, PATH, previous, &definition)
		.unwrap()
		.publish()
		.unwrap();
	assert_eq!(created.id, changed.id);
	assert_eq!(changed.revision, 2);
	assert!(stale.publish().is_err());
	assert!(prepare_material(root, PATH, previous, &definition).is_err());
	assert_eq!(
		bridge::material_asset::load_project(root, &created.id).unwrap(),
		(changed, definition)
	);
}

#[test]
fn texture_revisions_are_checked_before_and_during_material_publication() {
	let fixture = Fixture::new();
	let root = &fixture.0;
	let id = fixture.texture("shared.png");
	let mut definition = MaterialDefinition::default();
	for parameter in ["paint", "paint_detail"] {
		definition
			.parameters
			.insert(parameter.into(), MaterialValue::Texture(id.clone()));
	}
	let catalog = fs::read(root.join(CATALOG_FILE)).unwrap();
	let prepared = prepare_material(root, PATH, None, &definition).unwrap();
	assert_eq!(prepared.asset().dependencies, [id]);
	let mut changed = IMAGE.to_vec();
	changed[0] ^= 1;
	fs::write(root.join("shared.png"), changed).unwrap();
	assert!(prepared.publish().is_err());
	assert!(prepare_material(root, PATH, None, &definition).is_err());
	assert!(!root.join(PATH).exists());
	assert_eq!(fs::read(root.join(CATALOG_FILE)).unwrap(), catalog);
}

#[test]
fn prefab_dependencies_contain_the_material_and_local_texture() {
	let fixture = Fixture::new();
	let root = &fixture.0;
	let default_image = fixture.texture("default.png");
	let local_image = fixture.texture("local.png");
	let mut definition = MaterialDefinition::default();
	definition
		.parameters
		.insert("mask".into(), MaterialValue::Texture(default_image));
	let material = prepare_material(root, PATH, None, &definition)
		.unwrap()
		.publish()
		.unwrap();
	let mut entity =
		EntityData::new(EntityKey::new("cube").unwrap(), "Cube", "cube.glb").with_renderable(false);
	entity.material = Some(MaterialOverrideData {
		base_color_factor: [1.0; 4],
		binding: Some(MaterialBinding {
			asset_id: material.id.clone(),
			overrides: [("mask".into(), MaterialValue::Texture(local_image.clone()))].into(),
		}),
		saturation: None,
		source_graph: None,
		pbr: None,
	});
	let mut prefab = PrefabData {
		schema_version: PrefabData::SCHEMA_VERSION,
		entities: vec![entity],
		gameplay: None,
		reference_slots: Default::default(),
		composition: Default::default(),
	};
	let prepared = prepare_prefab(root, "cube.json", &prefab).unwrap();
	let mut expected = [material.id, local_image];
	expected.sort();
	assert_eq!(prepared.asset().dependencies, expected);
	prefab.entities[0]
		.material
		.as_mut()
		.unwrap()
		.binding
		.as_mut()
		.unwrap()
		.overrides
		.insert("mask".into(), MaterialValue::Boolean(true));
	assert!(prepare_prefab(root, "invalid.json", &prefab).is_err());
}
