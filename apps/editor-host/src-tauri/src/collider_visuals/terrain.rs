//! The collision overlay samples the exact heightfield triangles near the Scene focus.
use std::ops::Range;

use glam::{DVec3, Vec3};
use renderer::EditorLine;
use runtime::scene_data::HeightfieldData;

const MAX_DISTANCE_METRES: f64 = 24.0;
const MAX_GRID_RADIUS_CELLS: u32 = 8;
const SURFACE_BIAS_METRES: f32 = 0.002;
const WALKABLE: [f32; 4] = [0.35, 1.0, 0.55, 1.0];
const STEEP: [f32; 4] = [1.0, 0.52, 0.19, 1.0];

pub(super) struct TerrainOutline {
	pub origin: Vec3,
	pub scale: Vec3,
	pub field: HeightfieldData,
}

impl TerrainOutline {
	pub fn append(&self, lines: &mut Vec<EditorLine>, focus: Vec3, width: f32, limit: usize) {
		let field = &self.field;
		let columns = cell_range(
			focus.x,
			self.origin.x,
			field.cell_size[0] * self.scale.x,
			field.columns - 1,
		);
		let rows = cell_range(focus.z, self.origin.z, field.cell_size[1] * self.scale.z, field.rows - 1);
		let min_up = f64::from(field.max_walkable_slope_degrees.to_radians().cos());
		let local = |index| {
			let x = index % field.columns;
			let z = index / field.columns;
			DVec3::new(
				f64::from(x) * f64::from(field.cell_size[0]),
				f64::from(field.heights[index as usize]),
				f64::from(z) * f64::from(field.cell_size[1]),
			) * self.scale.as_dvec3()
		};
		for z in rows {
			for x in columns.clone() {
				if limit.saturating_sub(lines.len()) < 6 {
					return;
				}
				let Some(triangles) = field.cell_triangles(x, z) else {
					continue;
				};
				for triangle in triangles {
					let [a, b, c] = triangle.map(local);
					let normal = (b - a).cross(c - a).normalize();
					let color = if normal.y + 1.0e-6 >= min_up {
						WALKABLE
					} else {
						STEEP
					};
					let [a, b, c] = [a, b, c].map(|point| {
						(point.as_vec3() + self.origin + Vec3::Y * SURFACE_BIAS_METRES).to_array()
					});
					for (start, end) in [(a, b), (b, c), (c, a)] {
						lines.push(EditorLine {
							start,
							end,
							color,
							width,
							depth_test: true,
						});
					}
				}
			}
		}
	}
}

fn cell_range(focus: f32, origin: f32, spacing: f32, cells: u32) -> Range<u32> {
	let spacing = f64::from(spacing);
	let centre = (f64::from(focus) - f64::from(origin)) / spacing;
	let range = MAX_DISTANCE_METRES / spacing;
	let count = f64::from(cells);
	let nearest = centre.floor().clamp(0.0, count - 1.0) as u32;
	let start = ((centre - range).floor().clamp(0.0, count) as u32)
		.max(nearest.saturating_sub(MAX_GRID_RADIUS_CELLS));
	let end =
		((centre + range).ceil().clamp(0.0, count) as u32).min(nearest + MAX_GRID_RADIUS_CELLS + 1);
	start..end
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn terrain_outline_uses_cell_triangles_slope_and_depth_with_a_bounded_focus() {
		let outline = TerrainOutline {
			origin: Vec3::new(2.0, 1.0, 4.0),
			scale: Vec3::ONE,
			field: HeightfieldData {
				columns: 2,
				rows: 2,
				cell_size: [1.0, 1.0],
				offset: [0.0; 3],
				heights: [0.0, 0.0, 0.0, 2.0].into(),
				diagonals: [1].into(),
				max_walkable_slope_degrees: 35.0,
				interaction: Default::default(),
			},
		};
		let mut lines = Vec::new();
		outline.append(&mut lines, Vec3::ZERO, 1.5, 5);
		assert!(lines.is_empty());
		outline.append(&mut lines, Vec3::splat(100.0), 1.5, 6);
		assert!(lines.is_empty());
		outline.append(&mut lines, Vec3::ZERO, 1.5, 6);
		let mut stretched = Vec::new();
		TerrainOutline {
			origin: outline.origin,
			scale: Vec3::new(10.0, 1.0, 10.0),
			field: outline.field.clone(),
		}
		.append(&mut stretched, Vec3::ZERO, 1.5, 6);
		assert!(stretched.iter().all(|line| line.color == WALKABLE));
		assert_eq!(stretched[1].start[2], 14.0);
		assert_eq!(lines.len(), 6);
		assert!(lines.iter().all(|line| line.depth_test));
		assert!(lines[..3].iter().all(|line| line.color == WALKABLE));
		assert!(lines[3..].iter().all(|line| line.color == STEEP));
		assert_eq!(
			lines[1],
			EditorLine {
				start: [2.0, 1.0 + SURFACE_BIAS_METRES, 5.0],
				end: [3.0, 1.0 + SURFACE_BIAS_METRES, 4.0],
				color: WALKABLE,
				width: 1.5,
				depth_test: true,
			}
		);
	}
}
