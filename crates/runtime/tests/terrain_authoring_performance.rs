//! Opt-in CPU measurements for the production terrain stamp, mesh and asset paths.

use std::{
	fs,
	hint::black_box,
	path::{Path, PathBuf},
	time::Instant,
};

use engine_core::{
	asset_catalog::AssetId,
	terrain::{
		TerrainBrush, TerrainBrushOperation, TerrainPickSurface, TerrainStamp, TerrainTile, stamp,
		validate_terrain_tiles,
	},
};
use glam::Vec3;
use runtime::assets::{ImageAsset, TerrainRenderData, project_assets::prepare_terrain_revisions};
use serde_json::{Value, json};

const SIDE: u32 = 129;
const SPACING: f32 = 0.25;
const EXTENT: f32 = (SIDE - 1) as f32 * SPACING;
const SEAM: [f64; 2] = [(SIDE - 1) as f64, (SIDE - 1) as f64 * 0.5];
const INTERIOR: [f64; 2] = [32.0, 64.0];

#[test]
#[ignore = "records CPU timing for an authored terrain fixture in a Release build"]
fn terrain_authoring_performance() {
	let output = std::env::var_os("ENGINE_TERRAIN_PERF_OUTPUT")
		.map(PathBuf::from)
		.unwrap_or_else(|| {
			Path::new(env!("CARGO_MANIFEST_DIR"))
				.join("../../target/world-design-engine/m02-terrain-cpu.json")
		});
	if let Some(parent) = output.parent() {
		fs::create_dir_all(parent).unwrap();
	}
	let scratch = Scratch::create(&std::env::temp_dir());
	let neutral = make_tiles(SIDE, vec![]);
	let textured = make_tiles(SIDE, vec![identity(2), identity(3)]);
	let colors = [
		layer(256, [151, 107, 51, 255]),
		layer(256, [59, 132, 81, 255]),
	];
	let raise = TerrainBrush {
		radius: 2.0,
		strength: 0.35,
		operation: TerrainBrushOperation::Raise,
	};
	let paint = TerrainBrush {
		operation: TerrainBrushOperation::Paint {
			asset_id: textured[0].layers[1].clone(),
		},
		..raise.clone()
	};
	let across = stamp(&neutral.each_ref(), SEAM, 0.0, &raise).unwrap();
	let interior = stamp(&neutral.each_ref(), INTERIOR, 0.0, &raise).unwrap();
	let painted = stamp(&textured.each_ref(), SEAM, 0.0, &paint).unwrap();
	assert_eq!(across.tiles.len(), 2);
	assert_eq!(interior.tiles.len(), 1);
	assert_eq!(painted.tiles.len(), 2);
	let raised_tiles = edited(&neutral, &across);
	let interior_tiles = edited(&neutral, &interior);
	let painted_tiles = edited(&textured, &painted);
	let large = make_tiles(1025, vec![]);
	let full_material = build(&painted_tiles, &colors, 0);
	assert_eq!(full_material.mesh.vertices().len(), (SIDE * SIDE) as usize);
	assert_eq!(
		full_material.mesh.indices().len(),
		((SIDE - 1) * (SIDE - 1) * 6) as usize
	);
	let surfaces = [
		TerrainPickSurface::new(&raised_tiles[0], [0.0; 3]).unwrap(),
		TerrainPickSurface::new(&raised_tiles[1], [EXTENT, 0.0, 0.0]).unwrap(),
	];
	verify_route(&surfaces);
	prepare_terrain_revisions(&scratch.0, &neutral)
		.unwrap()
		.publish()
		.unwrap();

	let timing = json!({
		"raise_across_seam": measure(160, || stamp(&neutral.each_ref(), SEAM, 0.0, &raise).unwrap()),
		"paint_across_seam": measure(160, || stamp(&textured.each_ref(), SEAM, 0.0, &paint).unwrap()),
		"cold_neutral_two_meshes": measure(45, || [0, 1].map(|i| build(&neutral, &[], i))),
		"dirty_interior_neutral_one_mesh": measure(45, || build(&interior_tiles, &[], 0)),
		"dirty_seam_neutral_two_meshes": measure(45, || [0, 1].map(|i| build(&raised_tiles, &[], i))),
		"cold_two_textured_meshes": measure(45, || [0, 1].map(|i| build(&textured, &colors, i))),
		"dirty_seam_paint_two_textured_meshes": measure(45, || [0, 1].map(|i| build(&painted_tiles, &colors, i))),
		"publish_two_neutral_revisions": measure(16, || prepare_terrain_revisions(&scratch.0, &raised_tiles).unwrap().publish().unwrap()),
		"grid_support_route_129_probes": measure(160, || verify_route(&surfaces)),
		"large_neutral_one_mesh": measure(8, || build(&large, &[], 0)),
	});
	let baked = full_material.material.base_color_image.as_ref().unwrap();
	let report = json!({
		"fixture": {
			"name": "terrain-authoring-two-tiles-v1",
			"rows_per_tile": SIDE,
			"columns_per_tile": SIDE,
			"spacing": SPACING,
			"brush_radius": raise.radius,
			"brush_strength": raise.strength,
			"unique_samples_changed_across_seam": across.samples,
			"unique_samples_changed_interior": interior.samples,
			"unique_samples_painted_across_seam": painted.samples,
			"large_tile_dimensions": [1025, 1025],
			"two_neutral_source_bytes": neutral.iter().map(|tile| tile.to_bytes().unwrap().len()).sum::<usize>(),
			"two_paint_source_bytes": painted_tiles.iter().map(|tile| tile.to_bytes().unwrap().len()).sum::<usize>(),
			"large_neutral_source_bytes": large[0].to_bytes().unwrap().len(),
			"derived_mesh_payload_bytes_per_tile": size_of_val(full_material.mesh.vertices()) + size_of_val(full_material.mesh.indices()),
			"derived_base_color_bytes_per_tile": baked.pixels().len(),
			"shared_height_and_diagonal_allocations": {
				"heights": std::sync::Arc::ptr_eq(&painted_tiles[0].heights, &textured[0].heights),
				"diagonals": std::sync::Arc::ptr_eq(&painted_tiles[0].diagonals, &textured[0].diagonals),
			}
		},
		"timing_us": timing,
		"cache": "Two discarded warmups per arm. Fresh outputs on every derivation. Cached file system, flushed writes and growing catalog for publication. Dirty arms measure only the mesh work when the unaffected tile is reused.",
		"scope": "CPU calls only. Paint uses predecoded layers. Support probes exercise the heightfield shared with collision. Publication includes encoding, fingerprinting, file writes and atomic catalog install. Excludes window events, driver memory, GPU upload, and scene ref publication.",
		"profile": if cfg!(debug_assertions) { "debug" } else { "release" },
	});
	fs::write(&output, serde_json::to_vec_pretty(&report).unwrap()).unwrap();
	println!("Terrain CPU report: {}", output.display());
}

struct Scratch(PathBuf);

impl Scratch {
	fn create(parent: &Path) -> Self {
		let path = parent.join(format!("m02-terrain-{}", AssetId::generate().as_str()));
		fs::create_dir(&path).unwrap();
		Self(path.canonicalize().unwrap())
	}
}

impl Drop for Scratch {
	fn drop(&mut self) {
		// This fixture writes flat, generated files only.
		if let Ok(entries) = fs::read_dir(&self.0) {
			for entry in entries.flatten() {
				let _ = fs::remove_file(entry.path());
			}
		}
		let _ = fs::remove_dir(&self.0);
	}
}

fn identity(index: u8) -> AssetId {
	AssetId::new(format!("00000000-0000-4000-8000-{index:012}")).unwrap()
}

fn make_tiles(side: u32, layers: Vec<AssetId>) -> [TerrainTile; 2] {
	[0, 1].map(|grid| TerrainTile {
		terrain_id: identity(1),
		grid: [grid, 0],
		rows: side,
		columns: side,
		cell_size: [SPACING; 2],
		layers: layers.clone(),
		heights: vec![0.0; (side * side) as usize].into(),
		diagonals: (0..(side - 1) * (side - 1))
			.map(|i| (i % 2) as u8)
			.collect(),
		weights: vec![[255, 0, 0, 0]; (side * side) as usize].into(),
	})
}

fn layer(side: u32, base: [u8; 4]) -> ImageAsset {
	let pixels = (0..side * side)
		.flat_map(|index| {
			let shift = (index / side + 3 * (index % side)) as u8 % 32;
			[base[0] + shift, base[1] + shift, base[2] + shift, base[3]]
		})
		.collect();
	ImageAsset::from_rgba8(side, side, pixels).unwrap()
}

fn edited(tiles: &[TerrainTile; 2], edit: &TerrainStamp) -> [TerrainTile; 2] {
	let mut result = tiles.clone();
	for (index, tile) in &edit.tiles {
		result[*index] = tile.clone();
	}
	validate_terrain_tiles(result.iter()).unwrap();
	result
}

fn build(tiles: &[TerrainTile; 2], layers: &[ImageAsset], index: usize) -> TerrainRenderData {
	let neighbors = if index == 0 {
		[None, Some(&tiles[1]), None, None]
	} else {
		[Some(&tiles[0]), None, None, None]
	};
	TerrainRenderData::build(&tiles[index], neighbors, layers).unwrap()
}

fn verify_route(surfaces: &[TerrainPickSurface; 2]) -> f32 {
	let mut peak = 0.0_f32;
	for sample in 0..129 {
		let x = 0.25 + (2.0 * EXTENT - 0.5) * sample as f32 / 128.0;
		let origin = Vec3::new(x, 5.0, EXTENT * 0.5);
		let ground = surfaces
			.iter()
			.filter_map(|surface| surface.ray(origin, Vec3::NEG_Y, 10.0))
			.map(|(distance, normal)| {
				assert!(normal.y > 0.7);
				origin.y - distance
			})
			.max_by(f32::total_cmp)
			.expect("route segment has continuous ground support");
		peak = peak.max(ground);
	}
	assert!((peak - 0.35).abs() < 1.0e-5);
	peak
}

fn measure<T>(samples: usize, mut run: impl FnMut() -> T) -> Value {
	for _ in 0..2 {
		drop(black_box(run()));
	}
	let mut times = Vec::with_capacity(samples);
	for _ in 0..samples {
		let start = Instant::now();
		let value = black_box(run());
		times.push(start.elapsed().as_secs_f64() * 1_000_000.0);
		drop(value);
	}
	times.sort_unstable_by(f64::total_cmp);
	json!({
		"count": samples,
		"median": times[(samples * 50).div_ceil(100) - 1],
		"p95": times[(samples * 95).div_ceil(100) - 1],
		"max": times[samples - 1],
	})
}
