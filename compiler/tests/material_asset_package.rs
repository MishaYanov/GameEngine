//! Exercise shared material preparation both before and after package staging.

use std::{fs, path::PathBuf};

use engine_core::{
	EntityKey, SceneData,
	asset_catalog::{AssetCatalog, AssetId, AssetKind, CATALOG_FILE, PersistentAsset},
	material::definition::{MaterialBinding, MaterialDefinition, MaterialValue},
	project::ProjectData,
	scene_data::{CURRENT_SCHEMA_VERSION, EntityData, MaterialOverrideData},
};
use sha2::{Digest, Sha256};

const SCENE: &str = "scenes/main.json";
const MATERIAL: &str = "paint.material.json";
const DEFAULT_IMAGE: &str = "default.png";
const OVERRIDE_IMAGE: &str = "override.png";
const PNG: &[u8] = include_bytes!("fixtures/sky-panorama-4x2.png");
const CUBE: &[u8] = include_bytes!("../../apps/game/assets/props/cube.glb");

struct Fixture {
	directory: PathBuf,
	project: ProjectData,
	scene: SceneData,
	catalog: AssetCatalog,
	id: AssetId,
}

impl Fixture {
	fn new() -> Self {
		let directory =
			std::env::temp_dir().join(format!("material-package-{}", AssetId::generate().as_str()));
		let root = directory.join("assets");
		fs::create_dir_all(root.join("scenes")).unwrap();
		fs::create_dir(directory.join("exports")).unwrap();
		fs::write(root.join("cube.glb"), CUBE).unwrap();
		let store = |path: &str, kind: AssetKind, contents: &[u8]| {
			fs::write(root.join(path), contents).unwrap();
			PersistentAsset {
				id: AssetId::generate(),
				path: path.into(),
				kind,
				revision: 1,
				fingerprint: format!("{:x}", Sha256::digest(contents)),
				bytes: contents.len() as u64,
				aliases: Vec::new(),
				source_path: None,
				meshes: Vec::new(),
				dependencies: Vec::new(),
			}
		};
		let image = store(DEFAULT_IMAGE, AssetKind::Texture, PNG);
		let local = store(OVERRIDE_IMAGE, AssetKind::Texture, PNG);
		let unused = store("unused.png", AssetKind::Texture, PNG);
		let mut definition = MaterialDefinition::default();
		definition
			.parameters
			.insert("mask".into(), MaterialValue::Texture(image.id.clone()));
		let mut material = store(
			MATERIAL,
			AssetKind::Material,
			definition.to_json().unwrap().as_bytes(),
		);
		material.dependencies = definition.texture_dependencies();
		let id = material.id.clone();
		let owner = |name: &str, overrides| {
			let mut entity = EntityData::new(EntityKey::new(name).unwrap(), name, "cube.glb");
			entity.material = Some(MaterialOverrideData {
				base_color_factor: [1.0; 4],
				binding: Some(MaterialBinding {
					asset_id: id.clone(),
					overrides,
				}),
				saturation: None,
				source_graph: None,
				pbr: None,
			});
			entity
		};
		let scene = SceneData {
			schema_version: CURRENT_SCHEMA_VERSION,
			entities: vec![
				owner("shared", Default::default()),
				owner(
					"local",
					[("mask".into(), MaterialValue::Texture(local.id.clone()))].into(),
				),
			],
			bindings: Default::default(),
			camera: Default::default(),
			default_game_camera: None,
			environment: Default::default(),
			lights: Vec::new(),
			organization: Default::default(),
			navigation: None,
		};
		let project = ProjectData::for_scene("Paint", SCENE, &scene).unwrap();
		let catalog = AssetCatalog {
			schema_version: 1,
			assets: vec![material, image, local, unused],
		};
		let fixture = Self {
			directory,
			project,
			scene,
			catalog,
			id,
		};
		fixture.save();
		fixture
	}

	fn root(&self) -> PathBuf {
		self.directory.join("assets")
	}

	fn save(&self) {
		fs::write(
			self.root().join(CATALOG_FILE),
			self.catalog.to_json().unwrap(),
		)
		.unwrap();
		fs::write(self.root().join(SCENE), self.scene.to_json().unwrap()).unwrap();
	}

	fn reject(&self, expected: &str) {
		let root = self.root();
		let error = bridge::material_asset::prepare_scene(&root, &self.scene).unwrap_err();
		assert!(error.contains(expected), "{error}");
		let error = compiler::prepare_project(&self.project, &root)
			.err()
			.unwrap();
		assert!(error.contains(expected), "{error}");
	}
}

impl Drop for Fixture {
	fn drop(&mut self) {
		let _ = fs::remove_dir_all(&self.directory);
	}
}

#[test]
fn one_definition_and_both_texture_revisions_reach_the_player() {
	let fixture = Fixture::new();
	let root = fixture.root();
	let prepared = compiler::prepare_project(&fixture.project, &root).unwrap();
	let destination = fixture.directory.join("exports");
	let staged =
		compiler::stage_prepared_project(&prepared, destination.to_str().unwrap()).unwrap();
	let packaged = staged.path().join("assets");
	let scene = SceneData::from_json(&fs::read_to_string(packaged.join(SCENE)).unwrap()).unwrap();
	let library = bridge::material_asset::prepare_scene(&packaged, &scene).unwrap();
	assert_eq!(library.len(), 1);
	let (source, definition) = bridge::material_asset::load_project(&root, &fixture.id).unwrap();
	assert_eq!(library[&fixture.id], definition);
	let (staged_asset, _) = bridge::material_asset::load_project(&packaged, &fixture.id).unwrap();
	assert_eq!(staged_asset, source);
	for (entity, path) in scene.entities.iter().zip([DEFAULT_IMAGE, OVERRIDE_IMAGE]) {
		let binding = entity.material.as_ref().unwrap().binding.as_ref().unwrap();
		let values = library[&binding.asset_id].resolve(binding).unwrap();
		assert_eq!(
			values["mask"],
			MaterialValue::Texture(fixture.catalog.by_path(path).unwrap().id.clone())
		);
		assert_eq!(fs::read(packaged.join(path)).unwrap(), PNG);
	}
	assert!(!packaged.join("unused.png").exists());
}

#[test]
fn an_invalid_second_owner_is_reported_even_when_hidden() {
	let mut fixture = Fixture::new();
	let owner = &mut fixture.scene.entities[1];
	owner.renderable = false;
	owner
		.material
		.as_mut()
		.unwrap()
		.binding
		.as_mut()
		.unwrap()
		.overrides
		.insert("mask".into(), MaterialValue::Integer(1));
	fixture.save();
	fixture.reject("wrong type");
	let problems = compiler::inspect_scene_dependencies(
		&fixture.project,
		&fixture.project.startup_scene_id,
		&fixture.scene,
		&fixture.root(),
	)
	.unwrap();
	let problem = problems
		.iter()
		.find(|problem| problem.code == "material_binding_invalid")
		.unwrap();
	assert_eq!(problem.owner.as_ref().unwrap().key.as_str(), "local");
	assert_eq!(
		problem.target.as_ref().unwrap().asset_id.as_ref(),
		Some(&fixture.id)
	);
}

#[test]
fn mismatched_metadata_and_texture_types_fail_before_export() {
	let mut fixture = Fixture::new();
	let current = fixture.catalog.assets[0].dependencies.clone();
	fixture.catalog.assets[0].dependencies.clear();
	fixture.save();
	fixture.reject("dependency metadata");
	fixture.catalog.assets[0].dependencies = current;
	fixture.scene.entities[1]
		.material
		.as_mut()
		.unwrap()
		.binding
		.as_mut()
		.unwrap()
		.overrides
		.insert("mask".into(), MaterialValue::Texture(fixture.id.clone()));
	fixture.save();
	fixture.reject("PNG Texture");
}

#[test]
fn equal_length_edits_invalidate_staging_and_asset_loading() {
	for path in [MATERIAL, DEFAULT_IMAGE, OVERRIDE_IMAGE] {
		let fixture = Fixture::new();
		let root = fixture.root();
		let prepared = compiler::prepare_project(&fixture.project, &root).unwrap();
		let mut bytes = fs::read(root.join(path)).unwrap();
		bytes[0] ^= 1;
		fs::write(root.join(path), bytes).unwrap();
		fixture.reject("changed");
		let destination = fixture.directory.join("exports");
		assert!(
			compiler::stage_prepared_project(&prepared, destination.to_str().unwrap()).is_err()
		);
	}
}

#[test]
fn a_matching_hash_cannot_turn_a_corrupt_image_into_a_texture() {
	let mut fixture = Fixture::new();
	let invalid = b"invalid texture";
	let texture = fixture
		.catalog
		.assets
		.iter_mut()
		.find(|asset| asset.path == DEFAULT_IMAGE)
		.unwrap();
	texture.bytes = invalid.len() as u64;
	texture.fingerprint = format!("{:x}", Sha256::digest(invalid));
	fs::write(fixture.root().join(DEFAULT_IMAGE), invalid).unwrap();
	fixture.save();
	fixture.reject("Invalid material texture");
}

#[test]
fn projects_without_bindings_do_not_need_a_material_catalog() {
	let mut fixture = Fixture::new();
	for owner in &mut fixture.scene.entities {
		owner.material.as_mut().unwrap().binding = None;
	}
	let missing = fixture.directory.join("absent");
	assert!(
		bridge::material_asset::prepare_scene(&missing, &fixture.scene)
			.unwrap()
			.is_empty()
	);
}
