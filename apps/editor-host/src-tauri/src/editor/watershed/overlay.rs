//! Bounded display of drainage directions and retained concentrations.

use glam::Vec3;
use renderer::{EditorLine, EditorVisuals, MAX_EDITOR_LINES};
use runtime::terrain::{DrainageDirection, DrainageField, WatershedGrid};

const MAX_FLOW_MARKS: usize = 512;
const MAX_OUTLET_MARKS: usize = 256;
const MAX_DELTA_MARKS: usize = 512;
const MAX_LINES: usize = MAX_FLOW_MARKS * 3 + MAX_OUTLET_MARKS * 2;
const OUTLET_COLOR: [f32; 4] = [1.0, 0.74, 0.27, 1.0];
const SINK_COLOR: [f32; 4] = [0.58, 0.52, 1.0, 0.90];
const RAISE_COLOR: [f32; 4] = [1.0, 0.46, 0.33, 1.0];
const LOWER_COLOR: [f32; 4] = [0.32, 0.95, 0.56, 1.0];

pub(super) fn flow_lines(
	grid: WatershedGrid<'_>,
	field: &DrainageField,
	origin: [f32; 3],
	outlets: &[[u32; 2]],
) -> Vec<EditorLine> {
	let width = grid.columns as usize;
	let height = grid.rows as usize;
	let [spacing_x, spacing_z] = grid.cell_size;
	let height_bias = (spacing_x.min(spacing_z) * 0.04).clamp(0.015, 0.12);
	let diagonal = grid.cell_size[0].min(grid.cell_size[1]) * 0.22;
	let position = |x: usize, z: usize| {
		Vec3::new(
			origin[0] + x as f32 * spacing_x,
			origin[1] + grid.heights[z * width + x] + height_bias,
			origin[2] + z as f32 * spacing_z,
		)
	};
	let mut lines = Vec::new();
	for &[x, z] in outlets
		.iter()
		.step_by(outlets.len().div_ceil(MAX_OUTLET_MARKS).max(1))
	{
		cross(
			&mut lines,
			position(x as usize, z as usize),
			diagonal,
			OUTLET_COLOR,
			2.2,
		);
	}
	let x_marks = ((MAX_FLOW_MARKS as f64 * width as f64 / height as f64).sqrt() as usize)
		.clamp(1, width.min(MAX_FLOW_MARKS));
	let z_marks = (MAX_FLOW_MARKS / x_marks).clamp(1, height);
	for row in 0..z_marks {
		for column in 0..x_marks {
			let x = (width - 1) * column / (x_marks - 1).max(1);
			let z = (height - 1) * row / (z_marks - 1).max(1);
			let index = z * width + x;
			let direction = field.directions[index];
			let start = position(x, z);
			if direction == DrainageDirection::Sink && field.accumulation[index] > 1 {
				cross(&mut lines, start, diagonal, SINK_COLOR, 1.6);
			}
			if let Some([dx, dz]) = direction.downstream_offset() {
				let Some(next_x) = x
					.checked_add_signed(dx as isize)
					.filter(|&next| next < width)
				else {
					continue;
				};
				let Some(next_z) = z
					.checked_add_signed(dz as isize)
					.filter(|&next| next < height)
				else {
					continue;
				};
				arrow(
					&mut lines,
					start,
					position(next_x, next_z),
					field.moisture[index],
				);
			}
		}
	}
	debug_assert!(lines.len() <= MAX_LINES);
	lines
}

/// Draw height differences from the displayed surface. Each lattice sample
/// belongs to the preview once, including samples on shared tile borders.
pub(super) fn append_erosion_deltas(
	lines: &mut Vec<EditorLine>,
	grid: WatershedGrid<'_>,
	after: &[f32],
	origin: [f32; 3],
) {
	let changed = || {
		grid.heights
			.iter()
			.zip(after)
			.enumerate()
			.filter(|(_, (before, after))| before != after)
	};
	let stride = changed().count().div_ceil(MAX_DELTA_MARKS).max(1);
	let width = grid.columns as usize;
	let [spacing_x, spacing_z] = grid.cell_size;
	for (index, (&before, &after)) in changed().step_by(stride) {
		let base = Vec3::new(
			origin[0] + (index % width) as f32 * spacing_x,
			origin[1] + before + 0.02,
			origin[2] + (index / width) as f32 * spacing_z,
		);
		let delta = after - before;
		let color = if delta > 0.0 {
			RAISE_COLOR
		} else {
			LOWER_COLOR
		};
		line(lines, base, base + Vec3::Y * delta.abs(), color, 2.0);
	}
}

pub(super) fn append(lines: &[EditorLine], visuals: &mut EditorVisuals, dpi: f64) {
	let available = MAX_EDITOR_LINES.saturating_sub(visuals.lines.len());
	visuals
		.lines
		.extend(lines.iter().take(available).map(|line| EditorLine {
			width: (line.width * dpi as f32).clamp(0.1, 32.0),
			..*line
		}));
}

fn arrow(lines: &mut Vec<EditorLine>, start: Vec3, end: Vec3, moisture: f32) {
	let delta = end - start;
	let tip = start + delta * 0.72;
	let back = start + delta * 0.53;
	let side = Vec3::new(-delta.z, 0.0, delta.x) * 0.16;
	let color = [0.18, 0.71 + moisture * 0.23, 0.96, 0.55 + moisture * 0.45];
	let width = 1.15 + moisture * 1.05;
	line(lines, start, tip, color, width);
	line(lines, back + side, tip, color, width);
	line(lines, back - side, tip, color, width);
}

fn cross(lines: &mut Vec<EditorLine>, center: Vec3, radius: f32, color: [f32; 4], width: f32) {
	for axis in [Vec3::X, Vec3::Z] {
		line(
			lines,
			center - axis * radius,
			center + axis * radius,
			color,
			width,
		);
	}
}

fn line(lines: &mut Vec<EditorLine>, start: Vec3, end: Vec3, color: [f32; 4], width: f32) {
	if start.is_finite() && end.is_finite() && start != end {
		lines.push(EditorLine {
			start: start.to_array(),
			end: end.to_array(),
			color,
			width,
			depth_test: true,
		});
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use runtime::terrain::compute_drainage;

	#[test]
	fn overlay_keeps_marked_outlets_and_depth_tests_flow_under_its_budget() {
		let heights: Vec<_> = (0..257 * 257).map(|index| (index % 257) as f32).collect();
		let grid = WatershedGrid {
			columns: 257,
			rows: 257,
			cell_size: [1.0; 2],
			heights: &heights,
		};
		let outlets = [[0, 0], [0, 200]];
		let field = compute_drainage(grid, &outlets, || false).unwrap();
		let lines = flow_lines(grid, &field, [10.0, 2.0, 4.0], &outlets);
		assert!((4..=MAX_LINES).contains(&lines.len()));
		assert_eq!(
			lines
				.iter()
				.filter(|line| line.color == OUTLET_COLOR)
				.count(),
			4
		);
		assert!(lines.iter().all(|line| line.depth_test));
		let mut visuals = EditorVisuals::default();
		append(&lines, &mut visuals, 1.25);
		visuals.validate().unwrap();
		assert_eq!(visuals.lines.len(), lines.len());
		assert_eq!(visuals.lines[0].width, 1.25 * lines[0].width);
	}

	#[test]
	fn delta_bars_show_both_signs_and_measure_sample_changes_once() {
		let grid = WatershedGrid {
			columns: 3,
			rows: 2,
			cell_size: [1.0; 2],
			heights: &[0.0, 1.0, 2.0, 0.0, 1.0, 2.0],
		};
		let mut lines = Vec::new();
		append_erosion_deltas(&mut lines, grid, &[0.0, 3.0, 2.0, 0.0, 0.0, 2.0], [0.0; 3]);
		assert_eq!(lines.len(), 2);
		assert_eq!(lines[0].color, RAISE_COLOR);
		assert_eq!(lines[1].color, LOWER_COLOR);
		assert!((lines[0].end[1] - lines[0].start[1] - 2.0).abs() < 1.0e-6);
		assert!((lines[1].end[1] - lines[1].start[1] - 1.0).abs() < 1.0e-6);
		assert!(lines.iter().all(|line| line.depth_test));
	}
}
