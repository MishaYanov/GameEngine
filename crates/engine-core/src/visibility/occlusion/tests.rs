use super::*;
use glam::{
	Vec3,
	camera::rh::proj::vulkan::{orthographic, perspective},
};

const TRIANGLE: [[f32; 3]; 3] = [
	[-0.83, -0.81, 0.25],
	[0.81, -0.80, 0.25],
	[0.01, 0.83, 0.25],
];

fn bounds(min: [f32; 3], max: [f32; 3]) -> Bounds3 {
	Bounds3::new(min, max).unwrap()
}

fn fresh(matrix: Mat4) -> OcclusionGrid {
	let mut grid = OcclusionGrid::new(64, 36).unwrap();
	assert!(grid.begin_frame(matrix, [1280, 720]));
	grid
}

fn add(grid: &mut OcclusionGrid, positions: &[[f32; 3]; 3]) {
	grid.add_indexed_occluder(
		Mat4::IDENTITY,
		positions,
		&[0, 1, 2],
		OccluderFacing::DoubleSided,
	);
}

#[test]
fn only_fully_covered_farther_bounds_are_rejected() {
	let mut grid = fresh(Mat4::IDENTITY);
	add(&mut grid, &TRIANGLE);
	let at = |z| bounds([-0.01, -0.02, z], [0.01, 0.02, z + 0.000001]);
	assert!(!grid.occludes_bounds(Mat4::IDENTITY, at(0.20)));
	assert!(!grid.occludes_bounds(Mat4::IDENTITY, at(0.25005)));
	assert!(grid.occludes_bounds(Mat4::IDENTITY, at(0.251)));
	assert!(grid.occludes_bounds(Mat4::IDENTITY, at(0.9)));
	let hangs_past_the_wall = bounds([0.0, 0.0, 0.7], [0.7, 0.1, 0.9]);
	assert!(!grid.occludes_bounds(Mat4::IDENTITY, hangs_past_the_wall));
	assert_eq!(grid.stats().occluded_candidates, 2);
}

#[test]
fn partial_coverage_from_multiple_triangles_does_not_fill_a_thin_opening() {
	let mut grid = fresh(Mat4::IDENTITY);
	let rectangles = [
		[
			[-0.92, -0.92, 0.25],
			[-0.002, -0.92, 0.25],
			[-0.002, 0.92, 0.25],
			[-0.92, 0.92, 0.25],
		],
		[
			[0.002, -0.92, 0.25],
			[0.92, -0.92, 0.25],
			[0.92, 0.92, 0.25],
			[0.002, 0.92, 0.25],
		],
	];
	for vertices in rectangles {
		grid.add_indexed_occluder(
			Mat4::IDENTITY,
			&vertices,
			&[0, 1, 2, 0, 2, 3],
			OccluderFacing::DoubleSided,
		);
	}
	assert!(grid.stats().covered_cells > 100);
	let slit = bounds([-0.001, -0.015, 0.71], [0.001, 0.015, 0.9]);
	let blocked = bounds([0.10, 0.25, 0.71], [0.14, 0.28, 0.9]);
	assert!(!grid.occludes_bounds(Mat4::IDENTITY, slit));
	assert!(grid.occludes_bounds(Mat4::IDENTITY, blocked));
}

#[test]
fn clipped_triangles_bad_indices_and_unknown_cameras_do_not_occlude() {
	let mut grid = fresh(Mat4::IDENTITY);
	for point in [
		[-1.1, 0.0, 0.25],
		[0.1, 1.5, 0.25],
		[0.1, 0.1, 0.0],
		[0.1, 0.1, 1.1],
		[f32::NAN, 0.0, 0.25],
	] {
		let mut clipped = TRIANGLE;
		clipped[0] = point;
		add(&mut grid, &clipped);
	}
	grid.add_indexed_occluder(
		Mat4::IDENTITY,
		&TRIANGLE,
		&[0, 1, 2, 0, 1, 40],
		OccluderFacing::DoubleSided,
	);
	grid.add_indexed_occluder(
		Mat4::IDENTITY,
		&TRIANGLE,
		&[0, 1, 2, 0],
		OccluderFacing::DoubleSided,
	);
	assert_eq!(grid.stats().covered_cells, 0);
	let behind = bounds([-0.02, 0.0, 0.65], [0.02, 0.02, 0.8]);
	assert!(!grid.occludes_bounds(Mat4::IDENTITY, behind));
	assert!(!grid.begin_frame(Mat4::ZERO, [1280, 720]));
	add(&mut grid, &TRIANGLE);
	assert!(!grid.occludes_bounds(Mat4::IDENTITY, behind));
	assert!(!grid.begin_frame(Mat4::IDENTITY, [8, 8]));
	assert!(grid.begin_frame(Mat4::IDENTITY, [1280, 720]));
	add(&mut grid, &TRIANGLE);
	assert!(grid.occludes_bounds(Mat4::IDENTITY, behind));
	let clipped = bounds([-0.02, 0.0, 0.65], [0.02, 0.02, 1.1]);
	assert!(!grid.occludes_bounds(Mat4::IDENTITY, clipped));
}

#[test]
fn winding_selects_the_submitted_front_face_even_when_mirrored() {
	for (scale, enabled) in [
		(1.0, OccluderFacing::Clockwise),
		(-1.0, OccluderFacing::CounterClockwise),
	] {
		let model = Mat4::from_scale(Vec3::new(scale, 1.0, 1.0));
		let subject = bounds([-0.02, 0.0, 0.62], [0.02, 0.03, 0.7]);
		for facing in [
			OccluderFacing::Clockwise,
			OccluderFacing::CounterClockwise,
			OccluderFacing::DoubleSided,
		] {
			let mut grid = fresh(Mat4::IDENTITY);
			grid.add_indexed_occluder(model, &TRIANGLE, &[0, 1, 2], facing);
			assert_eq!(
				grid.occludes_bounds(Mat4::IDENTITY, subject),
				facing == enabled || facing == OccluderFacing::DoubleSided
			);
		}
	}
}

#[test]
fn perspective_camera_crossing_and_large_cancellation_keep_visibility() {
	let p = perspective(1.0, 16.0 / 9.0, 0.1, 30.0);
	let subject = bounds([-0.02, -0.03, -8.0], [0.02, 0.03, -7.5]);
	let blocker = [[-2.4, -1.5, -3.0], [2.4, -1.5, -3.0], [0.0, 1.5, -3.0]];
	let mut grid = fresh(p);
	add(&mut grid, &blocker);
	assert!(grid.occludes_bounds(Mat4::IDENTITY, subject));
	let beyond_wall = p * Mat4::from_translation(Vec3::new(0.0, 0.0, 3.15));
	assert!(grid.begin_frame(beyond_wall, [1280, 720]));
	add(&mut grid, &blocker);
	assert!(!grid.occludes_bounds(Mat4::IDENTITY, subject));
	let crossing = [blocker[0], blocker[1], [0.0, 1.5, 0.1]];
	assert!(grid.begin_frame(p, [1280, 720]));
	add(&mut grid, &crossing);
	assert!(!grid.occludes_bounds(Mat4::IDENTITY, subject));

	let huge = Vec3::splat(1e7);
	let mut grid = fresh(Mat4::from_translation(-huge));
	grid.add_indexed_occluder(
		Mat4::from_translation(huge),
		&TRIANGLE,
		&[0, 1, 2],
		OccluderFacing::DoubleSided,
	);
	assert_eq!(
		grid.stats().covered_cells,
		0,
		"Large intermediate rounding cannot prove screen coverage"
	);
}

#[test]
fn budget_exhaustion_stays_visible_and_can_be_reset_without_allocating() {
	let mut grid = fresh(Mat4::IDENTITY);
	add(&mut grid, &TRIANGLE);
	let indices = [0, 1, 2].repeat(MAX_OCCLUDER_TRIANGLES as usize + 1);
	grid.add_indexed_occluder(
		Mat4::IDENTITY,
		&TRIANGLE,
		&indices,
		OccluderFacing::DoubleSided,
	);
	assert!(grid.stats().budget_exhausted);
	let subject = bounds([-0.02, 0.0, 0.65], [0.02, 0.02, 0.8]);
	assert!(!grid.occludes_bounds(Mat4::IDENTITY, subject));
	let existing_allocation = grid.depth.as_ptr();
	assert!(grid.begin_frame(Mat4::IDENTITY, [1280, 720]));
	assert_eq!(existing_allocation, grid.depth.as_ptr());
	add(&mut grid, &TRIANGLE);
	for _ in 0..MAX_CANDIDATES {
		assert!(grid.occludes_bounds(Mat4::IDENTITY, subject));
	}
	assert!(!grid.occludes_bounds(Mat4::IDENTITY, subject));
	assert!(grid.stats().budget_exhausted);
	assert!(OcclusionGrid::new(u32::MAX, 2).is_err());
	assert!(OcclusionGrid::new(128, 128).is_err());
}

#[test]
fn raster_and_candidate_cell_work_are_bounded_independently() {
	let mut grid = fresh(Mat4::IDENTITY);
	let subject = bounds([-0.55, -0.55, 0.62], [0.55, 0.55, 0.7]);
	for _ in 0..MAX_RASTER_CELLS {
		add(&mut grid, &TRIANGLE);
		if grid.stats().budget_exhausted {
			break;
		}
	}
	assert!(grid.stats().budget_exhausted);
	assert!(grid.stats().raster_cells_tested <= MAX_RASTER_CELLS);
	assert!(grid.stats().occluder_triangles < MAX_OCCLUDER_TRIANGLES);
	assert!(!grid.occludes_bounds(Mat4::IDENTITY, subject));
	assert!(grid.begin_frame(Mat4::IDENTITY, [1280, 720]));
	add(&mut grid, &TRIANGLE);
	for _ in 0..MAX_CANDIDATES {
		assert!(!grid.occludes_bounds(Mat4::IDENTITY, subject));
		if grid.stats().budget_exhausted {
			break;
		}
	}
	assert!(grid.stats().budget_exhausted);
	assert!(grid.stats().candidate_cells_tested <= MAX_CANDIDATE_CELLS);
	assert!(grid.stats().candidates < MAX_CANDIDATES);
}

#[test]
fn conservative_rejections_agree_with_an_independent_subpixel_depth_oracle() {
	let mut grid = fresh(Mat4::IDENTITY);
	let near = TRIANGLE.map(|[x, y, _]| [x + y * 0.05, y, 0.3 + x * 0.1]);
	let far = TRIANGLE.map(|[x, y, _]| [-x, -y * 0.75, 0.5 + y * 0.11]);
	let scene = [near, far];
	for triangle in scene {
		add(&mut grid, &triangle);
	}
	let mut rng = 0x1b92_2ca3_u32;
	let mut scalar = || {
		rng = rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
		(rng >> 8) as f32 / ((1_u32 << 24) - 1) as f32
	};
	for _ in 0..2000 {
		let x = scalar() * 1.5 - 0.75;
		let y = scalar() * 1.5 - 0.75;
		let z = 0.15 + scalar() * 0.75;
		let width = 0.001 + scalar() * 0.060;
		let height = 0.001 + scalar() * 0.060;
		let subject = bounds([x, y, z], [x + width, y + height, z + 0.01]);
		if !grid.occludes_bounds(Mat4::IDENTITY, subject) {
			continue;
		}
		for u in 0..=6 {
			for v in 0..=6 {
				let x = f64::from(x) + f64::from(width) * f64::from(u) / 6.0;
				let y = f64::from(y) + f64::from(height) * f64::from(v) / 6.0;
				assert!(
					scene
						.iter()
						.any(|&triangle| exact_opaque_depth(triangle, x, y)
							.is_some_and(|depth| depth < f64::from(z))),
					"a reference surface remains visible at ({x}, {y}, {z})"
				);
			}
		}
	}
	assert!(grid.stats().occluded_candidates > 300);
}

#[test]
fn subnormal_operands_cannot_supply_coverage_on_flush_to_zero_hardware() {
	let subnormal = f32::MIN_POSITIVE * 0.1;
	let mut grid = fresh(Mat4::IDENTITY);
	let model = Mat4::from_scale(Vec3::new(subnormal, subnormal, 1.0));
	let positions = TRIANGLE.map(|[x, y, z]| [x * 1e38, y * 1e38, z]);
	grid.add_indexed_occluder(model, &positions, &[0, 1, 2], OccluderFacing::DoubleSided);
	assert_eq!(grid.stats().covered_cells, 0);
	let mut triangle = TRIANGLE;
	triangle[2][0] = subnormal;
	add(&mut grid, &triangle);
	assert_eq!(grid.stats().covered_cells, 0);
	let mut camera = Mat4::IDENTITY;
	camera.x_axis.y = subnormal;
	assert!(!grid.begin_frame(camera, [1280, 720]));
}

fn exact_opaque_depth(triangle: [[f32; 3]; 3], x: f64, y: f64) -> Option<f64> {
	let [[ax, ay, az], [bx, by, bz], [cx, cy, cz]] = triangle.map(|v| v.map(f64::from));
	let denominator = (by - cy) * (ax - cx) + (cx - bx) * (ay - cy);
	let a = ((by - cy) * (x - cx) + (cx - bx) * (y - cy)) / denominator;
	let b = ((cy - ay) * (x - cx) + (ax - cx) * (y - cy)) / denominator;
	let c = 1.0 - a - b;
	(a >= 0.0 && b >= 0.0 && c >= 0.0).then_some(a * az + b * bz + c * cz)
}

#[test]
fn broad_triangle_at_far_vertex_depth_cannot_hide_a_foreground_object() {
	let mut grid = fresh(orthographic(-1.0, 1.0, -1.0, 1.0, 0.1, 20.0));
	let mut sloped = TRIANGLE.map(|[x, y, _]| [x, y, -2.0]);
	sloped[2][2] = -9.0;
	add(&mut grid, &sloped);
	let near = bounds([-0.01, -0.03, -7.0], [0.01, 0.02, -6.5]);
	let far = bounds([-0.01, -0.03, -13.0], [0.01, 0.02, -12.5]);
	assert!(!grid.occludes_bounds(Mat4::IDENTITY, near));
	assert!(grid.occludes_bounds(Mat4::IDENTITY, far));
}

#[test]
#[ignore = "opt-in release CPU measurement for a fixed occlusion fixture"]
fn grid_build_and_candidate_query_timing() {
	use std::{hint::black_box, time::Instant};

	let start = || Instant::now();
	let mut grid = fresh(Mat4::IDENTITY);
	let mut build = [0.0; 64];
	let mut query = [0.0; 64];
	let vertices = TRIANGLE.map(|[x, y, z]| [x * 0.48, y * 0.38, z]);
	let cases = (0..4096)
		.map(|index| {
			let x = (index % 64) as f32 / 50.0 - 0.65;
			let y = (index / 64) as f32 / 50.0 - 0.65;
			bounds([x, y, 0.65], [x + 0.012, y + 0.015, 0.72])
		})
		.collect::<Vec<_>>();
	for i in 0..build.len() {
		let begun = start();
		assert!(grid.begin_frame(Mat4::IDENTITY, [1280, 720]));
		for row in -2..=2 {
			for column in -3..=3 {
				let translation =
					Mat4::from_translation(Vec3::new(column as f32 * 0.17, row as f32 * 0.28, 0.0));
				grid.add_indexed_occluder(
					translation,
					black_box(&vertices),
					&[0, 1, 2],
					OccluderFacing::DoubleSided,
				);
			}
		}
		build[i] = begun.elapsed().as_secs_f64() * 1e6;
		let begun = start();
		for &bounds in &cases {
			black_box(grid.occludes_bounds(Mat4::IDENTITY, black_box(bounds)));
		}
		query[i] = begun.elapsed().as_secs_f64() * 1e6;
	}
	build.sort_by(f64::total_cmp);
	query.sort_by(f64::total_cmp);
	let stats = grid.stats();
	assert!(!stats.budget_exhausted);
	assert!(stats.occluded_candidates > 100);
	println!(
		"64x36 {:?}; build p95 {:.1} us; query p95 {:.1} us",
		stats, build[60], query[60]
	);
}
