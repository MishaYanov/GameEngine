use super::*;
use engine_core::asset_catalog::CATALOG_FILE;
use std::sync::atomic::{AtomicU64, Ordering};

struct Fixture {
	root: PathBuf,
	scene: SceneData,
	entry: SceneDescriptor,
}

impl Fixture {
	fn new() -> Self {
		static NEXT: AtomicU64 = AtomicU64::new(0);
		let root = Path::new(env!("CARGO_MANIFEST_DIR"))
			.join("../target")
			.join(format!(
				"qa-preflight-catalog-{}-{}",
				std::process::id(),
				NEXT.fetch_add(1, Ordering::Relaxed),
			));
		fs::create_dir(&root).unwrap();
		let root = root.canonicalize().unwrap();
		let scene = SceneData {
			schema_version: engine_core::scene_data::CURRENT_SCHEMA_VERSION,
			bindings: Default::default(),
			entities: Vec::new(),
			camera: Default::default(),
			default_game_camera: None,
			environment: Default::default(),
			lights: Vec::new(),
			organization: Default::default(),
			navigation: None,
		};
		fs::write(root.join("scene.json"), scene.to_json().unwrap()).unwrap();
		fs::write(
			root.join(CATALOG_FILE),
			AssetCatalog::default().to_json().unwrap(),
		)
			.unwrap();
		let entry = SceneDescriptor::new(SceneId::new("main").unwrap(), "scene.json").unwrap();
		Self { root, scene, entry }
	}
}

impl Drop for Fixture {
	fn drop(&mut self) {
		let _ = fs::remove_dir_all(&self.root);
	}
}

#[test]
fn one_validation_pass_reuses_its_catalog_but_the_next_pass_reads_again() {
	let fixture = Fixture::new();
	let catalog = OnceCell::new();
	validate_model_references(&fixture.scene, &fixture.root, &HashSet::new(), &catalog).unwrap();
	fs::write(fixture.root.join(CATALOG_FILE), "invalid catalog").unwrap();
	validate_model_references(&fixture.scene, &fixture.root, &HashSet::new(), &catalog).unwrap();
	assert!(
		validate_model_references(
			&fixture.scene,
			&fixture.root,
			&HashSet::new(),
			&OnceCell::new(),
		)
			.is_err()
	);
}

#[test]
fn catalog_read_stays_after_scene_and_behavior_validation_and_caches_errors() {
	let fixture = Fixture::new();
	fs::write(fixture.root.join(CATALOG_FILE), "invalid catalog").unwrap();
	let catalog = OnceCell::new();
	let packaged = HashSet::from([Path::new("scene.json")]);
	let target = engine_core::EntityKey::new("missing").unwrap();
	let error = validate_catalog_scene(
		&[&target],
		&fixture.root,
		&fixture.entry,
		&packaged,
		None,
		&catalog,
	)
		.unwrap_err();
	assert!(error.contains("Behavior 0 targets missing entity"));
	assert!(catalog.get().is_none());
	let error = validate_catalog_scene(
		&[],
		&fixture.root,
		&fixture.entry,
		&packaged,
		None,
		&catalog,
	)
		.unwrap_err();
	assert!(error.starts_with("Scene \"main\" (\"scene.json\"): "));
	fs::write(
		fixture.root.join(CATALOG_FILE),
		AssetCatalog::default().to_json().unwrap(),
	)
		.unwrap();
	assert_eq!(
		validate_catalog_scene(
			&[],
			&fixture.root,
			&fixture.entry,
			&packaged,
			None,
			&catalog,
		)
			.unwrap_err(),
		error
	);
	validate_catalog_scene(
		&[],
		&fixture.root,
		&fixture.entry,
		&packaged,
		None,
		&OnceCell::new(),
	)
		.unwrap();
}
