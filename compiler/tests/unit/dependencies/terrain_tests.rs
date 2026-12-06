use super::*;
use crate::{prepare_project, stage_prepared_project, validate_export_snapshot};
use engine_core::{
	EntityKey,
	asset_catalog::{CATALOG_FILE, PersistentAsset},
	collider::ColliderInteraction,
	components::{ComponentId, NO_MESH_PATH, TerrainTileComponent, TerrainTileSettings},
	terrain::{DrainageAsset, DrainageSource, TerrainTile, WatershedTiles, compute_drainage},
};

const SCENE_PATH: &str = "scenes/main.json";
const TILE_PATH: &str = "tiles/current.terrain-tile";
const OLD_TILE_PATH: &str = "tiles/previous.terrain-tile";
const EAST_TILE_PATH: &str = "tiles/east.terrain-tile";
const OLD_DRAINAGE_PATH: &str = "tiles/old.terrain-drainage";
const TEXTURE_PATH: &str = "textures/ground.png";
const TEXTURE: &[u8] = include_bytes!("../../../../apps/game/assets/textures/crate.png");

struct Fixture {
	parent: PathBuf,
	root: PathBuf,
	project: ProjectData,
	tile: TerrainTile,
	entry: PersistentAsset,
	texture: PersistentAsset,
}

impl Fixture {
	fn new() -> Self {
		let parent = std::env::temp_dir()
			.canonicalize()
			.unwrap()
			.join(format!("terrain-package-{}", AssetId::generate().as_str()));
		fs::create_dir(&parent).unwrap();
		let root = parent.join("assets");
		fs::create_dir_all(root.join("scenes")).unwrap();
		fs::create_dir(root.join("tiles")).unwrap();
		fs::create_dir(root.join("textures")).unwrap();
		let mut scene = SceneData::from_json(include_str!(
			"../../../../apps/game/assets/scenes/robots.json"
		))
		.unwrap();
		scene.entities.clear();
		scene.default_game_camera = None;
		scene.bindings.clear();
		scene.camera.follow = None;
		fs::write(root.join(SCENE_PATH), scene.to_json().unwrap()).unwrap();
		let project = ProjectData::for_scene("Terrain package", SCENE_PATH, &scene).unwrap();
		let texture = asset(TEXTURE_PATH, AssetKind::Texture, TEXTURE, vec![]);
		fs::write(root.join(TEXTURE_PATH), TEXTURE).unwrap();
		let tile = TerrainTile {
			terrain_id: AssetId::generate(),
			grid: [0, 0],
			columns: 2,
			rows: 2,
			cell_size: [1.0, 1.0],
			layers: vec![texture.id.clone()],
			heights: vec![0.0, 0.0, 0.5, 0.5].into(),
			diagonals: vec![0].into(),
			weights: vec![[255, 0, 0, 0]; 4].into(),
		};
		let bytes = tile.to_bytes().unwrap();
		fs::write(root.join(TILE_PATH), &bytes).unwrap();
		let entry = asset(
			TILE_PATH,
			AssetKind::TerrainTile,
			&bytes,
			tile.layers.clone(),
		);
		Self {
			parent,
			root,
			project,
			tile,
			entry,
			texture,
		}
	}

	fn write_tile(&self, path: &str, tile: &TerrainTile) -> PersistentAsset {
		let bytes = tile.to_bytes().unwrap();
		fs::write(self.root.join(path), &bytes).unwrap();
		asset(path, AssetKind::TerrainTile, &bytes, tile.layers.clone())
	}

	fn write_catalog(&self, entries: Vec<PersistentAsset>) {
		let catalog = AssetCatalog {
			assets: entries,
			..Default::default()
		};
		fs::write(self.root.join(CATALOG_FILE), catalog.to_json().unwrap()).unwrap();
	}

	fn write_scene(&self, placements: &[(&PersistentAsset, [f32; 3])]) {
		let path = self.root.join(SCENE_PATH);
		let mut scene = SceneData::from_json(&fs::read_to_string(&path).unwrap()).unwrap();
		scene.entities = placements
			.iter()
			.enumerate()
			.map(|(index, (asset, position))| {
				let key = EntityKey::new(format!("ground-{index}")).unwrap();
				let mut entity =
					EntityData::new(key, "Terrain", NO_MESH_PATH).with_renderable(false);
				entity.transform.position = *position;
				entity.terrain_tile = Some(Box::new(TerrainTileComponent {
					id: ComponentId::generate(),
					enabled: true,
					settings: TerrainTileSettings {
						asset_id: asset.id.clone(),
						max_walkable_slope_degrees: 45.0,
						interaction: ColliderInteraction::default(),
					},
				}));
				entity
			})
			.collect();
		fs::write(path, scene.to_json().unwrap()).unwrap();
	}

	fn problems(&self) -> Vec<crate::DependencyProblem> {
		let scene =
			SceneData::from_json(&fs::read_to_string(self.root.join(SCENE_PATH)).unwrap()).unwrap();
		crate::inspect_scene_dependencies(
			&self.project,
			&self.project.startup_scene_id,
			&scene,
			&self.root,
		)
		.unwrap()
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
		aliases: vec![],
		revision: 1,
		fingerprint: format!("{:x}", Sha256::digest(bytes)),
		bytes: bytes.len() as u64,
		source_path: None,
		meshes: vec![],
		dependencies,
	}
}

#[test]
fn legacy_scene_terrain_preparation_does_not_open_an_asset_root() {
	let fixture = Fixture::new();
	let scene =
		SceneData::from_json(&fs::read_to_string(fixture.root.join(SCENE_PATH)).unwrap()).unwrap();
	let unused = fixture.parent.join("nonexistent-asset-root");
	assert!(
		bridge::terrain_asset::prepare_scene(&unused, &scene)
			.unwrap()
			.is_empty()
	);
	assert!(bridge::terrain_asset::prepare_colliders(&unused, &scene).is_ok());
}

#[test]
fn terrain_revision_and_exact_layers_survive_the_compiler_package_snapshot() {
	let fixture = Fixture::new();
	let bytes = fixture.tile.to_bytes().unwrap();
	let old = fixture.write_tile(OLD_TILE_PATH, &fixture.tile);
	let mosaic =
		WatershedTiles::new(vec![(old.id.clone(), Arc::new(fixture.tile.clone()))]).unwrap();
	let source = DrainageSource::new(old.id.clone(), &old.fingerprint).unwrap();
	let flow = compute_drainage(mosaic.grid(), &[], || false).unwrap();
	let derived = DrainageAsset::new(
		mosaic.drainage_layout(),
		vec![source],
		None,
		Vec::new(),
		flow,
	)
	.unwrap();
	let derived_bytes = derived.to_bytes().unwrap();
	fs::write(fixture.root.join(OLD_DRAINAGE_PATH), &derived_bytes).unwrap();
	let derived = asset(
		OLD_DRAINAGE_PATH,
		AssetKind::TerrainDrainage,
		&derived_bytes,
		vec![old.id.clone()],
	);
	fixture.write_catalog(vec![
		fixture.entry.clone(),
		fixture.texture.clone(),
		old.clone(),
		derived.clone(),
	]);
	let position = [-20.0, 2.0, 15.0];
	fixture.write_scene(&[(&fixture.entry, position)]);
	let (catalog, catalog_source) = catalog::capture_catalog(&fixture.root).unwrap();
	let mut closure = Closure::new(&fixture.project, &fixture.root, catalog);
	closure.scene_file(Path::new(SCENE_PATH)).unwrap();
	assert!(
		closure
			.file(Path::new(TILE_PATH))
			.unwrap_err()
			.contains("Unsupported dependency format")
	);
	closure
		.record_expected(&derived.id, AssetKind::TerrainDrainage)
		.unwrap();
	assert!(closure.ids.contains(&old.id));
	assert!(closure.ids.contains(&derived.id));
	let prepared = prepare_project(&fixture.project, &fixture.root).unwrap();
	assert!(catalog_source.is_some());
	let staged = stage_prepared_project(&prepared, fixture.parent.to_str().unwrap()).unwrap();
	validate_export_snapshot(&staged, None).unwrap();
	let staged_root = staged.path().join("assets");
	assert_eq!(fs::read(staged_root.join(TILE_PATH)).unwrap(), bytes);
	assert_eq!(fs::read(staged_root.join(TEXTURE_PATH)).unwrap(), TEXTURE);
	assert!(!staged_root.join(OLD_TILE_PATH).exists());
	assert!(!staged_root.join(OLD_DRAINAGE_PATH).exists());
	let scene =
		SceneData::from_json(&fs::read_to_string(staged_root.join(SCENE_PATH)).unwrap()).unwrap();
	let tiles = bridge::terrain_asset::prepare_scene(&staged_root, &scene).unwrap();
	assert_eq!(tiles.len(), 1);
	assert_eq!(tiles[0].asset, fixture.entry);
	assert_eq!(tiles[0].entity_key, scene.entities[0].key);
	assert_eq!(tiles[0].position, position);
	assert_eq!(tiles[0].tile.to_bytes().unwrap(), bytes);
	let (texture, image) =
		bridge::terrain_asset::read_layer(&staged_root, &fixture.texture.id).unwrap();
	assert_eq!(texture, fixture.texture);
	assert_eq!(
		image.rgba8.len(),
		image.width as usize * image.height as usize * 4
	);
	fs::write(staged_root.join(OLD_TILE_PATH), bytes).unwrap();
	assert!(
		validate_export_snapshot(&staged, None)
			.unwrap_err()
			.contains("Unsupported packaged asset format")
	);
}

#[test]
fn terrain_compiler_preflight_rejects_inconsistent_layout_and_layer_bytes() {
	let fixture = Fixture::new();
	let mut east_tile = TerrainTile {
		grid: [1, 0],
		..fixture.tile.clone()
	};
	let mut east_entry = fixture.write_tile(EAST_TILE_PATH, &east_tile);
	fixture.write_catalog(vec![
		fixture.entry.clone(),
		fixture.texture.clone(),
		east_entry.clone(),
	]);
	let west = [-20.0, 2.0, 15.0];
	let east = [-19.0, 2.0, 15.0];
	fixture.write_scene(&[(&east_entry, east), (&fixture.entry, west)]);
	assert!(prepare_project(&fixture.project, &fixture.root).is_ok());

	fixture.write_scene(&[(&east_entry, [-18.75, 2.0, 15.0]), (&fixture.entry, west)]);
	let error = prepare_project(&fixture.project, &fixture.root)
		.err()
		.unwrap();
	assert!(
		error.contains("shared grid origin") || error.contains("shared world border"),
		"{error}"
	);
	let problems = fixture.problems();
	assert_eq!(problems.len(), 1);
	assert_eq!(problems[0].code, "terrain_layout_invalid");

	east_tile.heights = [0.25, 0.0, 0.5, 0.5].into();
	east_entry = fixture.write_tile(EAST_TILE_PATH, &east_tile);
	fixture.write_catalog(vec![
		fixture.entry.clone(),
		fixture.texture.clone(),
		east_entry.clone(),
	]);
	fixture.write_scene(&[(&east_entry, east), (&fixture.entry, west)]);
	let error = prepare_project(&fixture.project, &fixture.root)
		.err()
		.unwrap();
	assert!(
		error.contains("inconsistent shared heights or paint weights"),
		"{error}"
	);

	let invalid_png = b"not a PNG";
	fs::write(fixture.root.join(TEXTURE_PATH), invalid_png).unwrap();
	let invalid_entry = PersistentAsset {
		bytes: invalid_png.len() as u64,
		fingerprint: format!("{:x}", Sha256::digest(invalid_png)),
		..fixture.texture.clone()
	};
	fixture.write_catalog(vec![fixture.entry.clone(), invalid_entry]);
	fixture.write_scene(&[(&fixture.entry, west)]);
	let error = prepare_project(&fixture.project, &fixture.root)
		.err()
		.unwrap();
	assert!(error.contains("Terrain layer"), "{error}");
	let problems = fixture.problems();
	assert_eq!(problems.len(), 1);
	assert_eq!(problems[0].code, "terrain_asset_invalid");
	assert_eq!(problems[0].owner.as_ref().unwrap().key.as_str(), "ground-0");
	assert_eq!(
		problems[0].target.as_ref().unwrap().asset_id.as_ref(),
		Some(&fixture.entry.id)
	);
}

#[test]
fn terrain_asset_rejects_stale_bytes_and_inaccurate_layer_metadata() {
	let fixture = Fixture::new();
	let mut wrong_entry = fixture.entry.clone();
	wrong_entry.dependencies.clear();
	let catalog = AssetCatalog {
		assets: vec![wrong_entry, fixture.texture.clone()],
		..Default::default()
	};
	let mut closure = Closure::new(&fixture.project, &fixture.root, catalog);
	let message = closure
		.record_expected(&fixture.entry.id, AssetKind::TerrainTile)
		.unwrap_err();
	assert!(message.contains("layer references differ"), "{message}");
	assert!(closure.files.is_empty());

	let wrong_kind = PersistentAsset {
		kind: AssetKind::Model,
		..fixture.texture.clone()
	};
	let catalog = AssetCatalog {
		assets: vec![fixture.entry.clone(), wrong_kind],
		..Default::default()
	};
	let mut closure = Closure::new(&fixture.project, &fixture.root, catalog);
	let message = closure
		.record_expected(&fixture.entry.id, AssetKind::TerrainTile)
		.unwrap_err();
	assert!(message.contains("requires a Texture asset"), "{message}");
	assert!(closure.files.is_empty());

	let mut bytes = fixture.tile.to_bytes().unwrap();
	bytes[0] ^= 1;
	fs::write(fixture.root.join(TILE_PATH), bytes).unwrap();
	let message = bridge::terrain_asset::read(&fixture.root, &fixture.entry).unwrap_err();
	assert!(
		message.contains("changed outside its catalog revision"),
		"{message}"
	);
}
