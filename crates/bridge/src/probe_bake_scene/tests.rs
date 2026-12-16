use std::{
	fs,
	path::PathBuf,
	sync::atomic::{AtomicU64, Ordering},
};

use engine_core::{
	asset_catalog::AssetId,
	components::{ComponentId, TerrainTileComponent, TerrainTileSettings},
	probe_grid::{ProbeGridLayout, bake::probe_bake_fingerprint},
	scene_data::MaterialOverrideData,
	terrain::TerrainTile,
};
use serde_json::json;
use sha2::{Digest, Sha256};

use super::*;

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

struct Fixture(PathBuf);

impl Fixture {
	fn new() -> Self {
		let number = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
		let path = std::env::temp_dir().join(format!("probe-bake-{}-{number}", std::process::id()));
		fs::create_dir(&path).unwrap();
		Self(path)
	}
}

impl Drop for Fixture {
	fn drop(&mut self) {
		let _ = fs::remove_dir_all(&self.0);
	}
}

fn layout() -> ProbeGridLayout {
	ProbeGridLayout::new([0.0; 3], [2.0; 3], [2; 3]).unwrap()
}

fn scene(entities: Vec<EntityData>) -> SceneData {
	SceneData {
		schema_version: engine_core::scene_data::CURRENT_SCHEMA_VERSION,
		bindings: Default::default(),
		entities,
		camera: Default::default(),
		default_game_camera: None,
		environment: Default::default(),
		lights: Vec::new(),
		organization: Default::default(),
		navigation: None,
	}
}

fn entity(name: &str, model: &str) -> EntityData {
	EntityData::new(EntityKey::new(name).unwrap(), name, model)
}

fn write_model(root: &Path, colors: [[f32; 4]; 3]) {
	let vertices: Vec<_> = [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]
		.into_iter()
		.flat_map(f32::to_le_bytes)
		.collect();
	fs::write(root.join("source vertex.bin"), vertices).unwrap();
	let document = json!({
		"asset":{"version":"2.0"}, "buffers":[{"uri":"source%20vertex.bin","byteLength":36}],
		"bufferViews":[{"buffer":0,"byteLength":36}],
		"accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]}],
		"materials":[
			{"pbrMetallicRoughness":{"baseColorFactor":colors[0]}},
			{"alphaMode":"MASK","pbrMetallicRoughness":{"baseColorFactor":colors[1]}},
			{"alphaMode":"BLEND","pbrMetallicRoughness":{"baseColorFactor":colors[2]}}
		], "meshes":[{"primitives":[
			{"attributes":{"POSITION":0},"material":0}, {"attributes":{"POSITION":0},"material":1},
			{"attributes":{"POSITION":0},"material":2}
		]}]
	});
	fs::write(root.join("scene.gltf"), document.to_string()).unwrap();
}

#[test]
fn opaque_mesh_factors_and_world_positions_are_canonical_and_ignore_motion() {
	let fixture = Fixture::new();
	write_model(&fixture.0, [[0.8, 0.4, 0.2, 1.0], [1.0; 4], [1.0; 4]]);
	let mut parent = entity("stationary", "scene.gltf");
	parent.transform.position = [2.0, 0.0, 0.0];
	let mut a = entity("a-child", "scene.gltf").with_parent(Some(parent.key.clone()));
	a.transform.position = [1.0, 2.0, 0.0];
	a.material = Some(MaterialOverrideData {
		base_color_factor: [0.5, 0.5, 1.0, 1.0],
		binding: None,
		saturation: None,
		source_graph: None,
		pbr: None,
	});
	let mover = entity("mover", "missing.gltf");
	let child = entity("mover-child", "missing-too.gltf").with_parent(Some(mover.key.clone()));
	let mut hidden = entity("hidden", "missing-hidden.gltf");
	hidden.active = false;
	let dynamic = HashSet::from([mover.key.clone()]);
	let mut scene = scene(vec![child, parent, hidden, a, mover]);
	scene.lights.push(LightData::new(
		EntityKey::new("lamp").unwrap(),
		"Lamp",
		LightKind::Point,
	));
	let catalog = AssetCatalog::default();
	let prepared = prepare(&fixture.0, &scene, &catalog, &dynamic, || false).unwrap();
	let data = prepared.as_scene();
	assert_eq!(data.triangles.len(), 2);
	assert_eq!(data.triangles[0].albedo, [0.4, 0.2, 0.2]);
	assert_eq!(
		data.triangles[0].vertices,
		[[3., 2., 0.], [4., 2., 0.], [3., 3., 0.]]
	);
	assert_eq!(data.triangles[1].albedo, [0.8, 0.4, 0.2]);
	assert_eq!(data.lights.len(), 1);
	let initial = probe_bake_fingerprint(layout(), &data, || false).unwrap();
	scene.entities.reverse();
	let reordered = prepare(&fixture.0, &scene, &catalog, &dynamic, || false).unwrap();
	assert_eq!(
		probe_bake_fingerprint(layout(), &reordered.as_scene(), || false).unwrap(),
		initial
	);
	let child = scene
		.entities
		.iter_mut()
		.find(|entity| entity.key.as_str() == "a-child")
		.unwrap();
	child.transform.position[2] += 1.0;
	let changed = prepare(&fixture.0, &scene, &catalog, &dynamic, || false).unwrap();
	assert_ne!(
		probe_bake_fingerprint(layout(), &changed.as_scene(), || false).unwrap(),
		initial
	);
}

fn record(id: AssetId, path: &str, kind: AssetKind, bytes: &[u8]) -> PersistentAsset {
	PersistentAsset {
		id,
		path: path.into(),
		kind,
		aliases: Vec::new(),
		revision: 1,
		fingerprint: format!("{:x}", Sha256::digest(bytes)),
		bytes: bytes.len() as u64,
		source_path: None,
		meshes: Vec::new(),
		dependencies: Vec::new(),
	}
}

#[test]
fn probes_pin_shared_color_and_resolve_saturation_per_owner() {
	use engine_core::material::definition::{MaterialBinding, MaterialDefinition, MaterialValue};
	let fixture = Fixture::new();
	write_model(&fixture.0, [[0.5, 1.0, 1.0, 1.0]; 3]);
	let id = AssetId::generate();
	let path = "paint.material.json";
	let set_color = |red| {
		let mut definition = MaterialDefinition::default();
		definition.parameters.insert(
			"base_color".into(),
			MaterialValue::Color([red, 0.0, 0.0, 1.0]),
		);
		definition
			.parameters
			.insert("saturation".into(), MaterialValue::Float(0.0));
		let bytes = definition.to_json().unwrap().into_bytes();
		fs::write(fixture.0.join(path), &bytes).unwrap();
		let mut catalog = AssetCatalog::default();
		catalog
			.replace(record(id.clone(), path, AssetKind::Material, &bytes))
			.unwrap();
		(catalog, bytes)
	};
	let owner = |name, saturation| {
		entity(name, "scene.gltf").with_material(Some(MaterialOverrideData {
			base_color_factor: [0.5, 1.0, 1.0, 1.0],
			binding: Some(MaterialBinding {
				asset_id: id.clone(),
				overrides: Default::default(),
			}),
			saturation,
			source_graph: None,
			pbr: None,
		}))
	};
	let scene = scene(vec![owner("gray", None), owner("red", Some(1.0))]);
	let (catalog, expected) = set_color(0.5);
	let mut receipts = 0;
	let prepared = prepare_with_model_check(
		&fixture.0,
		&scene,
		&catalog,
		&HashSet::new(),
		|| false,
		|relative, bytes| {
			if relative == Path::new(path) {
				assert_eq!(bytes, expected);
				receipts += 1;
			}
			Ok(())
		},
	)
	.unwrap();
	assert_eq!(receipts, 1);
	let data = prepared.as_scene();
	assert_eq!(data.triangles[0].albedo, [0.2126 * 0.125; 3]);
	assert_eq!(data.triangles[1].albedo, [0.125, 0.0, 0.0]);
	let initial = probe_bake_fingerprint(layout(), &data, || false).unwrap();
	let (revised, _) = set_color(1.0);
	assert!(prepare(&fixture.0, &scene, &catalog, &HashSet::new(), || false).is_err());
	let changed = prepare(&fixture.0, &scene, &revised, &HashSet::new(), || false).unwrap();
	assert_ne!(
		probe_bake_fingerprint(layout(), &changed.as_scene(), || false).unwrap(),
		initial
	);
}

#[test]
fn exact_tile_faces_and_grid_bytes_share_the_catalog() {
	let fixture = Fixture::new();
	let tile = TerrainTile {
		terrain_id: AssetId::generate(),
		grid: [0, 0],
		columns: 2,
		rows: 2,
		cell_size: [1.0; 2],
		layers: vec![],
		heights: vec![0.0, 0.2, 0.0, 0.2].into(),
		diagonals: vec![1].into(),
		weights: vec![[255, 0, 0, 0]; 4].into(),
	};
	let bytes = tile.to_bytes().unwrap();
	let tile_path = "bake.terrain-tile";
	let tile_id = AssetId::generate();
	fs::write(fixture.0.join(tile_path), &bytes).unwrap();
	let mut catalog = AssetCatalog::default();
	catalog
		.replace(record(
			tile_id.clone(),
			tile_path,
			AssetKind::TerrainTile,
			&bytes,
		))
		.unwrap();
	let mut ground = entity("ground", engine_core::components::NO_MESH_PATH).with_renderable(false);
	ground.terrain_tile = Some(Box::new(TerrainTileComponent {
		id: ComponentId::new("terrain").unwrap(),
		enabled: true,
		settings: TerrainTileSettings {
			asset_id: tile_id,
			max_walkable_slope_degrees: 45.0,
			interaction: Default::default(),
		},
	}));
	ground.transform.position = [2.0, 3.0, 4.0];
	let scene = scene(vec![ground]);
	let prepared = prepare(&fixture.0, &scene, &catalog, &HashSet::new(), || false).unwrap();
	let actual = prepared.as_scene();
	let faces = tile.cell_triangles(0, 0).unwrap();
	assert_eq!(actual.triangles.len(), faces.len());
	for (actual, expected) in actual.triangles.iter().zip(faces) {
		assert_eq!(
			actual.vertices,
			expected.map(|index| {
				let [x, y, z] = tile.sample_position(index % 2, index / 2).unwrap();
				[x + 2.0, y + 3.0, z + 4.0]
			})
		);
	}
	let grid = ProbeGrid::new(
		layout(),
		probe_bake_fingerprint(layout(), &actual, || false).unwrap(),
		vec![[0.0; 3]; 8],
	)
	.unwrap();
	let bytes = grid.to_bytes();
	let path = "bake.probe-grid";
	let asset = record(AssetId::generate(), path, AssetKind::ProbeGrid, &bytes);
	fs::write(fixture.0.join(path), &bytes).unwrap();
	assert_eq!(read(&fixture.0, &asset).unwrap(), (bytes, grid));
	fs::write(fixture.0.join(path), [0; 40]).unwrap();
	assert!(
		read(&fixture.0, &asset)
			.unwrap_err()
			.contains("changed outside")
	);
}

#[test]
fn cancellation_and_scene_face_limit_precede_output_allocation() {
	let fixture = Fixture::new();
	let error = prepare(
		&fixture.0,
		&scene(Vec::new()),
		&AssetCatalog::default(),
		&HashSet::new(),
		|| true,
	)
	.unwrap_err();
	assert!(error.contains("cancelled"));
	let mut faces = Vec::new();
	assert!(reserve_faces(&mut faces, MAX_PROBE_BAKE_TRIANGLES + 1).is_err());
	assert_eq!(faces.capacity(), 0);
}

#[test]
fn changed_static_model_sidecar_changes_the_bake_fingerprint() {
	let fixture = Fixture::new();
	write_model(&fixture.0, [[1.0; 4]; 3]);
	let scene = scene(vec![entity("plane", "scene.gltf")]);
	let catalog = AssetCatalog::default();
	let fingerprint = || {
		let prepared = prepare(&fixture.0, &scene, &catalog, &HashSet::new(), || false).unwrap();
		probe_bake_fingerprint(layout(), &prepared.as_scene(), || false).unwrap()
	};
	let initial = fingerprint();
	let path = fixture.0.join("source vertex.bin");
	let mut bytes = fs::read(&path).unwrap();
	bytes[0..4].copy_from_slice(&0.25_f32.to_le_bytes());
	fs::write(path, bytes).unwrap();
	assert_ne!(fingerprint(), initial);
}

#[test]
fn dependency_check_receives_captured_primary_and_sidecar_bytes() {
	let fixture = Fixture::new();
	write_model(&fixture.0, [[1.0; 4]; 3]);
	let scene = scene(vec![
		entity("one", "scene.gltf"),
		entity("two", "scene.gltf"),
	]);
	let catalog = AssetCatalog::default();
	let paths = [Path::new("scene.gltf"), Path::new("source vertex.bin")];
	let expected = paths.map(|path| fs::read(fixture.0.join(path)).unwrap());
	let mut observed = Vec::new();
	let prepared = prepare_with_model_check(
		&fixture.0,
		&scene,
		&catalog,
		&HashSet::new(),
		|| false,
		|path, bytes| {
			let index = paths.iter().position(|expected| *expected == path).unwrap();
			assert_eq!(expected[index], bytes);
			observed.push(path.to_owned());
			Ok(())
		},
	)
	.unwrap();
	assert_eq!(prepared.as_scene().triangles.len(), 2);
	assert_eq!(
		observed, paths,
		"two instances reuse the captured model mesh"
	);

	let mut changed = expected[1].clone();
	changed[0..4].copy_from_slice(&0.25_f32.to_le_bytes());
	fs::write(fixture.0.join(paths[1]), changed).unwrap();
	let rejected = prepare_with_model_check(
		&fixture.0,
		&scene,
		&catalog,
		&HashSet::new(),
		|| false,
		|path, bytes| {
			let index = paths.iter().position(|expected| *expected == path).unwrap();
			if expected[index] == bytes {
				Ok(())
			} else {
				Err(format!("{} differs from the frozen input", path.display()))
			}
		},
	)
	.unwrap_err();
	assert!(rejected.contains("source vertex.bin differs from the frozen input"));
}
