use super::ColliderInteraction;
use crate::Bounds3;
use glam::{Mat4, Vec3};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Regular XZ grid. Heights run along local +X first, then +Z.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeightfieldData {
	pub columns: u32,
	pub rows: u32,
	pub cell_size: [f32; 2],
	pub offset: [f32; 3],
	pub heights: Arc<[f32]>,
	/// Zero connects (x,z) to (x+1,z+1). One connects the other two corners.
	#[serde(default, skip_serializing_if = "slice_empty")]
	pub diagonals: Arc<[u8]>,
	#[serde(default = "default_slope")]
	pub max_walkable_slope_degrees: f32,
	#[serde(default, skip_serializing_if = "ColliderInteraction::is_default")]
	pub interaction: ColliderInteraction,
}

fn slice_empty(v: &[u8]) -> bool {
	v.is_empty()
}
fn default_slope() -> f32 {
	45.
}

impl HeightfieldData {
	pub fn validate(&self) -> Result<(), String> {
		if !(2..=1025).contains(&self.columns) || !(2..=1025).contains(&self.rows) {
			return Err("Heightfield needs 2 to 1025 samples on each axis".into());
		}
		if self.heights.len() != self.columns as usize * self.rows as usize
			|| (!self.diagonals.is_empty()
				&& self.diagonals.len() != (self.columns - 1) as usize * (self.rows - 1) as usize)
			|| self.diagonals.iter().any(|&v| v > 1)
			|| !self
				.heights
				.iter()
				.chain(&self.offset)
				.all(|v| v.is_finite())
			|| !self.cell_size.iter().all(|v| v.is_finite() && *v > 0.)
			|| !(0.0..=89.0).contains(&self.max_walkable_slope_degrees)
			|| self.interaction.sensor
		{
			return Err("Heightfield needs finite complete grid data, positive spacing, a 0..=89 degree slope and solid interaction".into());
		}
		Ok(())
	}

	pub fn local_bounds(&self) -> Result<Bounds3, String> {
		if self.columns < 2 || self.rows < 2 {
			return Err("Heightfield bounds require at least one grid cell".into());
		}
		let low = self.heights.iter().copied().fold(f32::INFINITY, f32::min);
		let high = self
			.heights
			.iter()
			.copied()
			.fold(f32::NEG_INFINITY, f32::max);
		let [x, y, z] = self.offset;
		Bounds3::new(
			[x, y + low, z],
			[
				x + self.cell_size[0] * (self.columns - 1) as f32,
				y + high,
				z + self.cell_size[1] * (self.rows - 1) as f32,
			],
		)
	}

	pub(crate) fn world_scale(matrix: Mat4) -> Result<Vec3, String> {
		let scale = Vec3::new(matrix.x_axis.x, matrix.y_axis.y, matrix.z_axis.z);
		let off = [
			matrix.x_axis.y,
			matrix.x_axis.z,
			matrix.y_axis.x,
			matrix.y_axis.z,
			matrix.z_axis.x,
			matrix.z_axis.y,
		];
		if !matrix.is_finite() || scale.min_element() <= 0. || off.iter().any(|v| *v != 0.) {
			return Err("Terrain heightfield needs positive, world-axis-aligned scale. Bake rotation or shear into the source grid".into());
		}
		Ok(scale)
	}
}
