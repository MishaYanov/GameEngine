use super::*;
use crate::{
	inspect_scene_dependencies, prepare_project, stage_prepared_project, validate_export_snapshot,
};
use engine_core::{
	EntityKey,
	asset_catalog::{CATALOG_FILE, MeshIdentity, MeshSignature, MeshSubassetId, PersistentAsset},
	biome::{BiomeAssignment, BiomePaletteItem, BiomeRule},
	collider::ColliderInteraction,
	components::{ComponentId, NO_MESH_PATH, TerrainTileComponent, TerrainTileSettings},
	project::RegionBounds,
	terrain::{DrainageAsset, DrainageSource, TerrainTile, WatershedTiles, compute_drainage},
};

const SCENE_PATH: &str = "scenes/field.json";
const MODEL_PATH: &str = "models/plant.glb";
const RULE_PATH: &str = "biomes/field.biome.json";
const OLD_RULE_PATH: &str = "biomes/prior.biome.json";
const DRAINAGE_PATH: &str = "biomes/field.terrain-drainage";
const TILE_PATH: &str = "biomes/field.terrain-tile";
const MODEL_BYTES: &[u8] =
	include_bytes!("../../../../apps/editor-host/src-tauri/assets/primitives/cube.glb");

struct Fixture {
	parent: PathBuf,
	root: PathBuf,
	scene: SceneData,
	project: ProjectData,
	rule: BiomeRule,
	model: PersistentAsset,
	revision: PersistentAsset,
}

impl Fixture {
	fn new() -> Self {
		let parent = std::env::temp_dir()
			.canonicalize()
			.unwrap()
			.join(format!("biome-package-{}", AssetId::generate().as_str()));
		fs::create_dir(&parent).unwrap();
		let root = parent.join("assets");
		fs::create_dir(&root).unwrap();
		for directory in ["scenes", "models", "biomes"] {
			fs::create_dir(root.join(directory)).unwrap();
		}
		let mut scene = SceneData::from_json(include_str!(
			"../../../../apps/game/assets/scenes/robots.json"
		))
		.unwrap();
		scene.entities.clear();
		scene.bindings.clear();
		scene.default_game_camera = None;
		scene.camera.follow = None;
		fs::write(root.join(SCENE_PATH), scene.to_json().unwrap()).unwrap();
		let project = ProjectData::for_scene("Biome packaging", SCENE_PATH, &scene).unwrap();
		let mesh = MeshSubassetId::generate();
		let mut model = asset(MODEL_PATH, AssetKind::Model, MODEL_BYTES, vec![]);
		model.meshes = vec![MeshSignature {
			index: 0,
			name: "Cube".into(),
			primitives: 1,
			identity: Some(MeshIdentity {
				id: mesh.clone(),
				geometry_sha256: "a".repeat(64),
				source_key: None,
			}),
		}];
		fs::write(root.join(MODEL_PATH), MODEL_BYTES).unwrap();
		let rule = BiomeRule {
			schema_version: 1,
			rule_id: AssetId::generate(),
			seed: 12,
			density_per_square_metre: 0.2,
			minimum_spacing_metres: 0.4,
			palette: vec![BiomePaletteItem {
				model: model.id.clone(),
				mesh,
				weight: 1.0,
			}],
			scale_range: [1.0, 1.25],
			yaw_range_degrees: [0.0, 180.0],
			surface_layers: 1,
			elevation: [-1.0, 2.0],
			slope_degrees: [0.0, 40.0],
			moisture: None,
		};
		let bytes = serde_json::to_vec(&rule).unwrap();
		let revision = asset(
			RULE_PATH,
			AssetKind::BiomeRule,
			&bytes,
			vec![model.id.clone()],
		);
		fs::write(root.join(RULE_PATH), bytes).unwrap();
		let fixture = Self {
			parent,
			root,
			scene,
			project,
			rule,
			model,
			revision,
		};
		fixture.write_catalog(vec![fixture.model.clone(), fixture.revision.clone()]);
		fixture
	}

	fn assignment(&self) -> BiomeAssignment {
		BiomeAssignment {
			rule_id: self.rule.rule_id.clone(),
			rule_revision: self.revision.id.clone(),
			scene_id: self.project.startup_scene_id.clone(),
			bounds: RegionBounds {
				min: [0.0, -1.0, 0.0],
				max: [1.0, 2.0, 1.0],
			},
			drainage: None,
			exclusions: Vec::new(),
			exclusion_areas: Vec::new(),
		}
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
fn biome_package_keeps_only_the_assigned_rule_revision_and_its_palette() {
	let mut fixture = Fixture::new();
	let bytes = serde_json::to_vec(&fixture.rule).unwrap();
	let old = asset(
		OLD_RULE_PATH,
		AssetKind::BiomeRule,
		&bytes,
		vec![fixture.model.id.clone()],
	);
	fs::write(fixture.root.join(OLD_RULE_PATH), &bytes).unwrap();
	fixture.write_catalog(vec![fixture.model.clone(), fixture.revision.clone(), old]);
	let assignment = fixture.assignment();
	fixture.project.biome_assignments.push(assignment);
	let prepared = prepare_project(&fixture.project, &fixture.root).unwrap();
	let staged = stage_prepared_project(&prepared, fixture.parent.to_str().unwrap()).unwrap();
	validate_export_snapshot(&staged, None).unwrap();
	let root = staged.path().join("assets");
	assert_eq!(fs::read(root.join(RULE_PATH)).unwrap(), bytes);
	assert_eq!(fs::read(root.join(MODEL_PATH)).unwrap(), MODEL_BYTES);
	assert!(!root.join(OLD_RULE_PATH).exists());
	let loaded = bridge::biome_asset::load_project(&root, &fixture.revision.id).unwrap();
	assert_eq!(loaded.rule, fixture.rule);
	assert_eq!(
		loaded.palette[0].reference().asset_id.as_ref(),
		Some(&fixture.model.id)
	);
	assert_eq!(
		loaded.palette[0].reference().mesh_id.as_ref(),
		Some(&fixture.rule.palette[0].mesh)
	);
	assert_eq!(loaded.palette[0].mesh_index, 0);
	fs::write(root.join(OLD_RULE_PATH), &bytes).unwrap();
	assert!(
		validate_export_snapshot(&staged, None)
			.unwrap_err()
			.contains("Unsupported packaged asset format")
	);
}

#[test]
fn biome_rejects_deleted_mesh_ledger_and_changed_model_bytes() {
	let mut fixture = Fixture::new();
	let assignment = fixture.assignment();
	fixture.project.biome_assignments.push(assignment);
	let wrong_model = PersistentAsset {
		meshes: vec![],
		..fixture.model.clone()
	};
	fixture.write_catalog(vec![wrong_model, fixture.revision.clone()]);
	let error = bridge::biome_asset::load_project(&fixture.root, &fixture.revision.id).unwrap_err();
	assert!(error.contains("has no biome mesh"), "{error}");
	let problems = inspect_scene_dependencies(
		&fixture.project,
		&fixture.project.startup_scene_id,
		&fixture.scene,
		&fixture.root,
	)
	.unwrap();
	assert_eq!(problems.len(), 1);
	assert_eq!(problems[0].code, "biome_assignment_invalid");
	let error = prepare_project(&fixture.project, &fixture.root)
		.err()
		.unwrap();
	assert!(error.contains("has no biome mesh"), "{error}");

	fixture.write_catalog(vec![fixture.model.clone(), fixture.revision.clone()]);
	let mut changed = MODEL_BYTES.to_vec();
	*changed.last_mut().unwrap() ^= 1;
	fs::write(fixture.root.join(MODEL_PATH), changed).unwrap();
	let error = bridge::biome_asset::load_project(&fixture.root, &fixture.revision.id).unwrap_err();
	assert!(
		error.contains("changed outside its catalog revision"),
		"{error}"
	);
}

#[test]
fn biome_palette_rejects_a_glb_with_untracked_buffers() {
	let fixture = Fixture::new();
	let json = br#"{"asset":{"version":"2.0"},"buffers":[{"byteLength":4,"uri":"plant.bin"}]}"#;
	let length = json.len().next_multiple_of(4);
	let mut glb = Vec::new();
	glb.extend_from_slice(b"glTF");
	glb.extend_from_slice(&2u32.to_le_bytes());
	glb.extend_from_slice(&(20 + length as u32).to_le_bytes());
	glb.extend_from_slice(&(length as u32).to_le_bytes());
	glb.extend_from_slice(b"JSON");
	glb.extend_from_slice(json);
	glb.resize(20 + length, b' ');
	let model = PersistentAsset {
		bytes: glb.len() as u64,
		fingerprint: format!("{:x}", Sha256::digest(&glb)),
		..fixture.model.clone()
	};
	fs::write(fixture.root.join(MODEL_PATH), glb).unwrap();
	fixture.write_catalog(vec![model, fixture.revision.clone()]);
	let error = bridge::biome_asset::load_project(&fixture.root, &fixture.revision.id).unwrap_err();
	assert!(error.contains("embed its buffers and images"), "{error}");
}

#[test]
fn biome_drainage_matches_current_exact_tiles_and_survives_relocated_origin() {
	let mut fixture = Fixture::new();
	let tile = TerrainTile {
		terrain_id: AssetId::generate(),
		grid: [-2, 3],
		columns: 2,
		rows: 2,
		cell_size: [1.0; 2],
		layers: Vec::new(),
		heights: [0.0, 0.5, 0.5, 1.0].into(),
		diagonals: [0].into(),
		weights: [[255, 0, 0, 0]; 4].into(),
	};
	let tile_bytes = tile.to_bytes().unwrap();
	fs::write(fixture.root.join(TILE_PATH), &tile_bytes).unwrap();
	let entry = asset(TILE_PATH, AssetKind::TerrainTile, &tile_bytes, vec![]);
	let watershed = WatershedTiles::new(vec![(entry.id.clone(), Arc::new(tile))]).unwrap();
	let sources = vec![DrainageSource::new(entry.id.clone(), &entry.fingerprint).unwrap()];
	let outlets = vec![[0, 0]];
	let field = compute_drainage(watershed.grid(), &outlets, || false).unwrap();
	let drainage = DrainageAsset::new(
		watershed.drainage_layout(),
		sources.clone(),
		None,
		outlets,
		field,
	)
	.unwrap();
	let bytes = drainage.to_bytes().unwrap();
	fs::write(fixture.root.join(DRAINAGE_PATH), &bytes).unwrap();
	let drainage_record = asset(
		DRAINAGE_PATH,
		AssetKind::TerrainDrainage,
		&bytes,
		vec![entry.id.clone()],
	);
	fixture.write_catalog(vec![
		fixture.model.clone(),
		fixture.revision.clone(),
		entry.clone(),
		drainage_record.clone(),
	]);

	let mut ground = EntityData::new(EntityKey::new("ground").unwrap(), "Ground", NO_MESH_PATH)
		.with_renderable(false);
	ground.transform.position = [20.0, 2.0, -10.0];
	ground.terrain_tile = Some(Box::new(TerrainTileComponent {
		id: ComponentId::generate(),
		enabled: true,
		settings: TerrainTileSettings {
			asset_id: entry.id,
			max_walkable_slope_degrees: 45.0,
			interaction: ColliderInteraction::default(),
		},
	}));
	fixture.scene.entities.push(ground);
	let mut tiles = bridge::terrain_asset::prepare_scene(&fixture.root, &fixture.scene).unwrap();
	let prepared =
		bridge::biome_asset::prepare_current_drainage(&fixture.root, &drainage_record.id, &tiles)
			.unwrap();
	assert_eq!(prepared.origin_xz, [20.0, -10.0]);
	assert_eq!(prepared.sources, sources);
	assert_eq!(
		prepared.moisture().unwrap().sample([20.0, -10.0]),
		Some(1.0)
	);
	assert_eq!(prepared.moisture().unwrap().sample([1.0, 1.0]), None);
	tiles[0].asset.id = AssetId::generate();
	let error =
		bridge::biome_asset::prepare_current_drainage(&fixture.root, &drainage_record.id, &tiles)
			.unwrap_err();
	assert!(error.contains("current terrain revisions"), "{error}");

	let mut assignment = fixture.assignment();
	assignment.drainage = Some(drainage_record.id.clone());
	fixture.project.biome_assignments.push(assignment);
	let problem = prepare_project(&fixture.project, &fixture.root)
		.err()
		.unwrap();
	assert!(problem.contains("drainage does not match"), "{problem}");

	fixture.rule.moisture = Some([0.0, 0.5]);
	let wet_bytes = serde_json::to_vec(&fixture.rule).unwrap();
	let wet_rule = PersistentAsset {
		bytes: wet_bytes.len() as u64,
		fingerprint: format!("{:x}", Sha256::digest(&wet_bytes)),
		..fixture.revision.clone()
	};
	fs::write(fixture.root.join(RULE_PATH), wet_bytes).unwrap();
	let mut catalog =
		AssetCatalog::from_json(&fs::read_to_string(fixture.root.join(CATALOG_FILE)).unwrap())
			.unwrap();
	let index = catalog
		.assets
		.iter()
		.position(|asset| asset.id == wet_rule.id)
		.unwrap();
	catalog.assets[index] = wet_rule;
	fixture.write_catalog(catalog.assets);
	// The saved scene no longer uses this tile. Export retains the historical source as evidence.
	let prepared = prepare_project(&fixture.project, &fixture.root).unwrap();
	let staged = stage_prepared_project(&prepared, fixture.parent.to_str().unwrap()).unwrap();
	assert_eq!(
		fs::read(staged.path().join("assets").join(TILE_PATH)).unwrap(),
		tile_bytes
	);
}
