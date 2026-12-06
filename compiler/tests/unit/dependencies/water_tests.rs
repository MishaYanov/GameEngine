use super::*;
use crate::{
	inspect_scene_dependencies, prepare_project, stage_prepared_project, validate_export_snapshot,
};
use engine_core::{
	EntityKey,
	asset_catalog::{CATALOG_FILE, PersistentAsset},
	components::{ComponentId, NO_MESH_PATH, WaterSurfaceComponent, WaterSurfaceSettings},
	water::{RiverPoint, WaterRecipe, WaterShape},
};

const SCENE: &str = "scenes/pond.json";
const CURRENT: &str = "waters/pond.water.json";
const OLD: &str = "waters/old.water.json";
const PATTERN: &str = "textures/pond-pattern.png";
const PNG: &[u8] = include_bytes!("../../../../apps/game/assets/textures/crate.png");

struct Fixture {
	parent: PathBuf,
	root: PathBuf,
	project: ProjectData,
	scene: SceneData,
	recipe: WaterRecipe,
	water: PersistentAsset,
	pattern: PersistentAsset,
}

impl Fixture {
	fn new() -> Self {
		let parent = std::env::temp_dir()
			.canonicalize()
			.unwrap()
			.join(format!("water-package-{}", AssetId::generate().as_str()));
		fs::create_dir(&parent).unwrap();
		let root = parent.join("assets");
		fs::create_dir(&root).unwrap();
		for directory in ["scenes", "waters", "textures"] {
			fs::create_dir(root.join(directory)).unwrap();
		}
		let pattern = asset(PATTERN, AssetKind::Texture, PNG, Vec::new());
		fs::write(root.join(PATTERN), PNG).unwrap();
		let recipe = WaterRecipe {
			schema_version: 1,
			shape: WaterShape::Body {
				boundary: vec![[0., 0.], [2., 0.], [2., 2.], [0., 2.]],
				elevation: 0.25,
			},
			color_linear: [0.1, 0.3, 0.5],
			opacity: 0.65,
			surface_pattern: Some(pattern.id.clone()),
		};
		let bytes = serde_json::to_vec(&recipe).unwrap();
		let water = asset(
			CURRENT,
			AssetKind::WaterRecipe,
			&bytes,
			vec![pattern.id.clone()],
		);
		fs::write(root.join(CURRENT), &bytes).unwrap();
		let mut scene = SceneData::from_json(include_str!(
			"../../../../apps/game/assets/scenes/robots.json"
		))
		.unwrap();
		scene.default_game_camera = None;
		scene.camera.follow = None;
		scene.bindings.clear();
		let mut pond = EntityData::new(EntityKey::new("pond").unwrap(), "Pond", NO_MESH_PATH)
			.with_renderable(false);
		pond.water_surface = Some(Box::new(WaterSurfaceComponent {
			id: ComponentId::generate(),
			enabled: true,
			settings: WaterSurfaceSettings {
				asset_id: water.id.clone(),
			},
		}));
		scene.entities = vec![pond];
		fs::write(root.join(SCENE), scene.to_json().unwrap()).unwrap();
		let project = ProjectData::for_scene("Water package fixture", SCENE, &scene).unwrap();
		let fixture = Self {
			parent,
			root,
			project,
			scene,
			recipe,
			water,
			pattern,
		};
		fixture.write_catalog(vec![fixture.water.clone(), fixture.pattern.clone()]);
		fixture
	}

	fn write_catalog(&self, assets: Vec<PersistentAsset>) {
		let catalog = AssetCatalog {
			assets,
			..Default::default()
		};
		fs::write(self.root.join(CATALOG_FILE), catalog.to_json().unwrap()).unwrap();
	}
}

impl Drop for Fixture {
	fn drop(&mut self) {
		if self
			.parent
			.canonicalize()
			.is_ok_and(|path| path == self.parent)
		{
			let _ = fs::remove_dir_all(&self.parent);
		}
	}
}

fn asset(path: &str, kind: AssetKind, bytes: &[u8], dependencies: Vec<AssetId>) -> PersistentAsset {
	PersistentAsset {
		id: AssetId::generate(),
		path: path.into(),
		kind,
		bytes: bytes.len() as u64,
		fingerprint: format!("{:x}", Sha256::digest(bytes)),
		revision: 1,
		dependencies,
		aliases: Vec::new(),
		source_path: None,
		meshes: Vec::new(),
	}
}

#[test]
fn water_packaging_reopens_the_selected_recipe_and_pattern() {
	let fixture = Fixture::new();
	let bytes = serde_json::to_vec(&fixture.recipe).unwrap();
	fs::write(fixture.root.join(OLD), &bytes).unwrap();
	let old = asset(
		OLD,
		AssetKind::WaterRecipe,
		&bytes,
		vec![fixture.pattern.id.clone()],
	);
	fixture.write_catalog(vec![fixture.water.clone(), fixture.pattern.clone(), old]);
	let (catalog, _) = catalog::capture_catalog(&fixture.root).unwrap();
	let mut closure = Closure::new(&fixture.project, &fixture.root, catalog);
	assert!(
		closure
			.file(Path::new(CURRENT))
			.unwrap_err()
			.contains("Unsupported dependency format")
	);
	let prepared = prepare_project(&fixture.project, &fixture.root).unwrap();
	let staged = stage_prepared_project(&prepared, fixture.parent.to_str().unwrap()).unwrap();
	validate_export_snapshot(&staged, None).unwrap();
	let root = staged.path().join("assets");
	assert_eq!(fs::read(root.join(CURRENT)).unwrap(), bytes);
	assert!(!root.join(OLD).exists());
	let scene = SceneData::from_json(&fs::read_to_string(root.join(SCENE)).unwrap()).unwrap();
	let prepared = bridge::water_asset::prepare_scene(&root, &scene).unwrap();
	assert_eq!(prepared.len(), 1);
	assert_eq!(prepared[0].asset, fixture.water);
	assert_eq!(prepared[0].entity_key.as_str(), "pond");
	assert_eq!(prepared[0].recipe.as_ref(), &fixture.recipe);
	let (pattern, image) = bridge::water_asset::read_pattern(&root, &fixture.pattern.id).unwrap();
	assert_eq!(pattern, fixture.pattern);
	assert_eq!(image.rgba8.len(), (image.width * image.height * 4) as usize);
	fs::write(root.join(OLD), &bytes).unwrap();
	assert!(
		validate_export_snapshot(&staged, None)
			.unwrap_err()
			.contains("Unsupported packaged asset format")
	);
}

#[test]
fn water_preflight_rejects_invalid_geometry_and_pattern_bytes() {
	let fixture = Fixture::new();
	let pattern_invalid = b"invalid png";
	fs::write(fixture.root.join(PATTERN), pattern_invalid).unwrap();
	let mut pattern = asset(PATTERN, AssetKind::Texture, pattern_invalid, Vec::new());
	pattern.id = fixture.pattern.id.clone();
	fixture.write_catalog(vec![fixture.water.clone(), pattern]);
	let error = prepare_project(&fixture.project, &fixture.root)
		.err()
		.unwrap();
	assert!(error.contains("Water pattern"), "{error}");
	let problems = inspect_scene_dependencies(
		&fixture.project,
		&fixture.project.startup_scene_id,
		&fixture.scene,
		&fixture.root,
	)
	.unwrap();
	assert_eq!(problems.len(), 1);
	assert_eq!(problems[0].code, "water_recipe_invalid");
	assert_eq!(problems[0].owner.as_ref().unwrap().key.as_str(), "pond");

	let invalid = WaterRecipe {
		shape: WaterShape::Body {
			boundary: vec![[0., 0.], [2., 2.], [0., 2.], [2., 0.]],
			elevation: 0.,
		},
		..fixture.recipe.clone()
	};
	let bytes = serde_json::to_vec(&invalid).unwrap();
	fs::write(fixture.root.join(CURRENT), &bytes).unwrap();
	let mut water = asset(
		CURRENT,
		AssetKind::WaterRecipe,
		&bytes,
		vec![fixture.pattern.id.clone()],
	);
	water.id = fixture.water.id.clone();
	fixture.write_catalog(vec![water, fixture.pattern.clone()]);
	let error = prepare_project(&fixture.project, &fixture.root)
		.err()
		.unwrap();
	assert!(error.contains("intersect"), "{error}");
}

#[test]
fn water_assets_are_immutable_and_dependencies_match_the_recipe() {
	let fixture = Fixture::new();
	let (mut catalog, _) = catalog::capture_catalog(&fixture.root).unwrap();
	let mut changed = fixture.water.clone();
	changed.fingerprint = "0".repeat(64);
	assert!(
		catalog
			.replace(changed)
			.unwrap_err()
			.contains("new asset identity")
	);

	let mut undeclared = fixture.water.clone();
	undeclared.dependencies.clear();
	fixture.write_catalog(vec![undeclared, fixture.pattern.clone()]);
	let error = bridge::water_asset::load_project(&fixture.root, &fixture.water.id).unwrap_err();
	assert!(error.contains("pattern differs"), "{error}");

	let altered = b"tampered";
	fs::write(fixture.root.join(CURRENT), altered).unwrap();
	let error = bridge::water_asset::read(&fixture.root, &fixture.water).unwrap_err();
	assert!(
		error.contains("changed outside its catalog revision"),
		"{error}"
	);
}

#[test]
fn water_scene_preparation_shares_recipes_and_skips_legacy_asset_access() {
	let fixture = Fixture::new();
	let mut scene = fixture.scene.clone();
	let mut second = scene.entities[0].clone();
	second.key = EntityKey::new("other-pond").unwrap();
	second.transform.position = [3.0, 0.0, 3.0];
	scene.entities.push(second);
	let mut reads = 0;
	let surfaces = bridge::water_asset::prepare_scene_with(&scene, |_| {
		reads += 1;
		Ok((fixture.water.clone(), fixture.recipe.clone()))
	})
	.unwrap();
	assert_eq!(reads, 1);
	assert_eq!(surfaces[1].position, [3.0, 0.0, 3.0]);
	assert!(Arc::ptr_eq(&surfaces[0].recipe, &surfaces[1].recipe));
	assert!(Arc::ptr_eq(&surfaces[0].geometry, &surfaces[1].geometry));

	scene.entities.clear();
	let unused = fixture.parent.join("missing-asset-root");
	assert!(
		bridge::water_asset::prepare_scene(&unused, &scene)
			.unwrap()
			.is_empty()
	);
}

#[test]
fn water_scene_budgets_and_translated_bounds_apply_before_staging() {
	let fixture = Fixture::new();
	let mut scene = fixture.scene.clone();
	scene.entities[0].transform.position = [99_999.0, 0.0, 0.0];
	fs::write(fixture.root.join(SCENE), scene.to_json().unwrap()).unwrap();
	let error = prepare_project(&fixture.project, &fixture.root)
		.err()
		.unwrap();
	assert!(
		error.contains("extends beyond the supported Scene coordinate range"),
		"{error}"
	);
	assert!(bridge::water_asset::prepare_scene(&fixture.root, &scene).is_err());

	let surface = &fixture.scene.entities[0];
	scene.entities = (0..=2048)
		.map(|index| {
			let mut entity = surface.clone();
			entity.key = EntityKey::new(format!("pond-{index}")).unwrap();
			entity
		})
		.collect();
	let error = bridge::water_asset::prepare_scene_with(&scene, |_| {
		Ok((fixture.water.clone(), fixture.recipe.clone()))
	})
	.unwrap_err();
	assert!(error.contains("at most 2048"), "{error}");

	scene.entities.truncate(97);
	for entity in &mut scene.entities {
		entity.water_surface.as_mut().unwrap().settings.asset_id = AssetId::generate();
	}
	let error = bridge::water_asset::prepare_scene_with(&scene, |id| {
		let asset = PersistentAsset {
			id: id.clone(),
			path: format!("waters/{}.water.json", id.as_str()),
			bytes: engine_core::water::MAX_WATER_RECIPE_BYTES as u64,
			..fixture.water.clone()
		};
		Ok((asset, fixture.recipe.clone()))
	})
	.unwrap_err();
	assert!(error.contains("exceeds 24 MiB"), "{error}");
}

#[test]
fn water_scene_bounds_geometry_processing_and_cancels_in_flight() {
	let fixture = Fixture::new();
	let mut scene = fixture.scene.clone();
	let mut checks = 0;
	let interrupted = bridge::water_asset::prepare_scene_cancellable(&fixture.root, &scene, || {
		checks += 1;
		checks == 5
	})
	.unwrap();
	assert_eq!(checks, 5);
	assert!(interrupted.is_none());

	let body = WaterRecipe {
		shape: WaterShape::Body {
			boundary: (0..256)
				.map(|index| {
					let angle = std::f32::consts::TAU * index as f32 / 256.0;
					[angle.cos() * 2.0, angle.sin() * 2.0]
				})
				.collect(),
			elevation: 0.0,
		},
		..fixture.recipe.clone()
	};
	assert!(body.geometry().is_ok());
	let reference = scene.entities[0].clone();
	let mut make_entity = |index| {
		let mut entity = reference.clone();
		entity.key = EntityKey::new(format!("water-{index}")).unwrap();
		entity
	};
	scene.entities = (0..16)
		.map(|index| {
			let mut entity = make_entity(index);
			entity.water_surface.as_mut().unwrap().settings.asset_id = AssetId::generate();
			entity
		})
		.collect();
	let error = bridge::water_asset::prepare_scene_with(&scene, |id| {
		let record = PersistentAsset {
			id: id.clone(),
			..fixture.water.clone()
		};
		Ok((record, body.clone()))
	})
	.unwrap_err();
	assert!(error.contains("geometry work budget"), "{error}");

	let river = WaterRecipe {
		shape: WaterShape::River {
			points: (0..256)
				.map(|index| RiverPoint {
					position: [index as f32, 0.0, 0.0],
					width: 1.0,
					speed: 1.0,
				})
				.collect(),
		},
		..fixture.recipe.clone()
	};
	scene.entities = (0..1200).map(&mut make_entity).collect();
	let error = bridge::water_asset::prepare_scene_with(&scene, |_| {
		Ok((fixture.water.clone(), river.clone()))
	})
	.unwrap_err();
	assert!(error.contains("triangle budget"), "{error}");
}
