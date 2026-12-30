//! Triangle-interpolated one-sided terrain. Sweeps visit the crossed grid and
//! diagonal boundaries, so a long move cannot skip a narrow ridge.
use crate::{Bounds3, collider::HeightfieldData};
use glam::{DVec2, DVec3, Mat4, Vec3};

// Include sub-millimetre contact error when stepping from another collider onto terrain.
const START_CONTACT_TOLERANCE: f64 = 0.0001;

#[derive(Clone)]
pub(crate) struct TerrainSurface {
	grid: HeightfieldData,
	origin: DVec3,
	spacing: DVec2,
	y_scale: f64,
	min_up: f32,
}

#[cfg(test)]
mod tests {
	use super::*;
	fn field(columns: u32, heights: &[f32], diagonals: &[u8]) -> HeightfieldData {
		HeightfieldData {
			columns,
			rows: 2,
			cell_size: [1., 1.],
			offset: [0.; 3],
			heights: heights.into(),
			diagonals: diagonals.into(),
			max_walkable_slope_degrees: 45.,
			interaction: Default::default(),
		}
	}
	#[test]
	fn actual_diagonal_controls_saddle_interpolation_and_upward_contact_is_open() {
		for (diagonal, expected) in [(0, 0.5), (1, 0.)] {
			let grid = field(2, &[0., 0., 0., 1.], &[diagonal]);
			let surface = TerrainSurface::new(&grid, Mat4::IDENTITY).unwrap();
			assert!((surface.height(0.5, 0.5).unwrap() - expected).abs() < 1e-6);
			assert!(
				surface
					.sweep(DVec3::new(0.5, -1., 0.5), DVec3::Y * 3., 0.)
					.is_none()
			);
		}
	}
	#[test]
	fn terrain_sweep_retains_shallow_contact_at_a_collider_seam() {
		let grid = field(2, &[0.; 4], &[]);
		let surface = TerrainSurface::new(&grid, Mat4::IDENTITY).unwrap();
		for delta in [DVec3::new(0., -0.1, 0.), DVec3::new(0.1, -0.1, 0.)] {
			assert_eq!(surface.sweep(DVec3::new(0.5, -0.00004, 0.5), delta, 0.), Some((0., -Vec3::Y)));
			assert!(surface.sweep(DVec3::new(0.5, -0.0002, 0.5), delta, 0.).is_none());
		}
		assert!(surface.sweep(DVec3::new(0.5, -0.00004, 0.5), DVec3::Y, 0.).is_none());
	}
	#[test]
	fn fast_horizontal_crossing_catches_an_intermediate_ridge_and_scale_changes_world_grade() {
		let grid = field(5, &[0., 0., 2., 0., 0., 0., 0., 2., 0., 0.], &[]);
		let matrix = Mat4::from_scale_rotation_translation(
			Vec3::new(2., 3., 4.),
			glam::Quat::IDENTITY,
			Vec3::new(2., 5., -1.),
		);
		let surface = TerrainSurface::new(&grid, matrix).unwrap();
		let (t, n) = surface
			.sweep(DVec3::new(2., 8., 1.), DVec3::X * 8., 0.)
			.unwrap();
		assert!((t - 0.375).abs() < 1e-6 && !surface.walkable(n));
		assert_eq!(surface.height(6., 1.), Some(11.));
		assert!(TerrainSurface::new(&grid, Mat4::from_rotation_x(0.1)).is_err());
		let mut invalid = grid;
		invalid.diagonals = vec![2; 4].into();
		assert!(invalid.validate().is_err());
	}
}

impl TerrainSurface {
	pub(crate) fn new(grid: &HeightfieldData, matrix: Mat4) -> Result<Self, String> {
		let scale = HeightfieldData::world_scale(matrix)?;
		let origin = matrix.transform_point3(Vec3::from_array(grid.offset));
		let spacing = DVec2::new(
			f64::from(grid.cell_size[0]) * f64::from(scale.x),
			f64::from(grid.cell_size[1]) * f64::from(scale.z),
		);
		if !origin.is_finite() || !spacing.is_finite() || spacing.min_element() <= 0. {
			return Err("Heightfield transform exceeds world coordinate limits".into());
		}
		Ok(Self {
			grid: grid.clone(),
			origin: origin.as_dvec3(),
			spacing,
			y_scale: f64::from(scale.y),
			min_up: grid.max_walkable_slope_degrees.to_radians().cos(),
		})
	}

	pub(super) fn walkable(&self, normal: Vec3) -> bool {
		-normal.y + 1e-6 >= self.min_up
	}
	pub(super) fn max_grade(&self) -> f32 {
		(1. - self.min_up * self.min_up).max(0.).sqrt() / self.min_up
	}

	fn grid_point(&self, p: DVec3) -> DVec2 {
		DVec2::new(p.x - self.origin.x, p.z - self.origin.z) / self.spacing
	}
	fn dimensions(&self) -> DVec2 {
		DVec2::new(
			f64::from(self.grid.columns - 1),
			f64::from(self.grid.rows - 1),
		)
	}
	fn cell(&self, grid: DVec2) -> (usize, usize) {
		(
			(grid.x.floor() as usize).min(self.grid.columns as usize - 2),
			(grid.y.floor() as usize).min(self.grid.rows as usize - 2),
		)
	}
	fn flipped(&self, x: usize, z: usize) -> bool {
		self.grid
			.diagonals
			.get(z * (self.grid.columns as usize - 1) + x)
			== Some(&1)
	}
	/// Returns world-space surface height and horizontal gradient in this triangle.
	fn plane(&self, x: usize, z: usize, p: DVec2) -> (f64, DVec2) {
		let row = self.grid.columns as usize;
		let i = z * row + x;
		let h = |j: usize| f64::from(self.grid.heights[j]) * self.y_scale;
		let (a, b, c, d) = (h(i), h(i + 1), h(i + row), h(i + row + 1));
		let uv = p - DVec2::new(x as f64, z as f64);
		let (base, gx, gz) = if self.flipped(x, z) {
			if uv.x + uv.y <= 1. {
				(a, b - a, c - a)
			} else {
				(b + c - d, d - c, d - b)
			}
		} else if uv.x >= uv.y {
			(a, b - a, d - b)
		} else {
			(a, d - c, c - a)
		};
		(
			self.origin.y + base + gx * uv.x + gz * uv.y,
			DVec2::new(gx, gz) / self.spacing,
		)
	}

	pub(crate) fn height(&self, x: f32, z: f32) -> Option<f32> {
		let p = self.grid_point(DVec3::new(f64::from(x), 0., f64::from(z)));
		if p.min_element() < 0. || p.cmpgt(self.dimensions()).any() {
			return None;
		}
		let (ix, iz) = self.cell(p);
		Some(self.plane(ix, iz, p).0 as f32)
	}

	pub(crate) fn height_and_slope(&self, x: f32, z: f32) -> Option<(f32, f32)> {
		let p = self.grid_point(DVec3::new(f64::from(x), 0.0, f64::from(z)));
		if p.min_element() < 0.0 || p.cmpgt(self.dimensions()).any() {
			return None;
		}
		let (ix, iz) = self.cell(p);
		let (height, gradient) = self.plane(ix, iz, p);
		Some((height as f32, gradient.length().atan().to_degrees() as f32))
	}

	pub(super) fn foot(bounds: Bounds3) -> Vec3 {
		let a = Vec3::from_array(bounds.min());
		let b = Vec3::from_array(bounds.max());
		Vec3::new(a.x * 0.5 + b.x * 0.5, a.y, a.z * 0.5 + b.z * 0.5)
	}

	/// Uses the same exposed side and triangle-plane padding as the swept probe.
	pub(super) fn penetrates_sphere(&self, center: DVec3, radius: f64) -> bool {
		let p = self.grid_point(center);
		if p.min_element() < 0. || p.cmpgt(self.dimensions()).any() {
			return false;
		}
		let (x, z) = self.cell(p);
		let (height, gradient) = self.plane(x, z, p);
		let gap = center.y - height;
		gap >= 0. && gap < radius * (1. + gradient.length_squared()).sqrt()
	}

	pub(super) fn overlap(&self, bounds: Bounds3) -> Option<(Vec3, f32)> {
		let foot = Self::foot(bounds);
		let y = self.height(foot.x, foot.z)?;
		if y < foot.y || y > bounds.max()[1] {
			return None;
		}
		let p = self.grid_point(foot.as_dvec3());
		let (x, z) = self.cell(p);
		let (_, g) = self.plane(x, z, p);
		let n = DVec3::new(g.x, -1., g.y).normalize().as_vec3();
		Some((n, (y - foot.y) * -n.y))
	}

	/// Sweeps a vertical sole, or a camera with spherical padding, from the
	/// exposed side. Underground passages remain accessible from below.
	pub(crate) fn sweep(&self, origin: DVec3, delta: DVec3, radius: f64) -> Option<(f64, Vec3)> {
		let p = self.grid_point(origin);
		let d = DVec2::new(delta.x, delta.z) / self.spacing;
		let size = self.dimensions();
		// The common rain/ground probe crosses a single triangle vertically.
		// It needs no traversal scratch allocation.
		if d == DVec2::ZERO {
			if delta.y >= -1e-8 || p.min_element() < 0. || p.cmpgt(size).any() {
				return None;
			}
			let (x, z) = self.cell(p);
			let (h, g) = self.plane(x, z, p);
			let n = DVec3::new(g.x, -1., g.y).normalize();
			let gap = origin.y - h - radius / -n.y;
			return (gap >= -START_CONTACT_TOLERANCE && gap + delta.y <= 0.0000001)
				.then(|| ((-gap / delta.y).clamp(0., 1.), n.as_vec3()));
		}
		let (mut near, mut far) = (0.0_f64, 1.0_f64);
		for k in 0..2 {
			if d[k] == 0. {
				if p[k] < 0. || p[k] > size[k] {
					return None;
				}
			} else {
				let a = -p[k] / d[k];
				let b = (size[k] - p[k]) / d[k];
				near = near.max(a.min(b));
				far = far.min(a.max(b));
			}
		}
		if near > far {
			return None;
		}
		let mut times = vec![near, far];
		for k in 0..2 {
			if d[k] == 0. {
				continue;
			}
			let a = p[k] + d[k] * near;
			let b = p[k] + d[k] * far;
			let first = a.min(b).ceil().max(1.) as i32;
			let last = a.max(b).floor().min(size[k] - 1.) as i32;
			for line in first..=last {
				let t = (f64::from(line) - p[k]) / d[k];
				if t > near && t < far {
					times.push(t);
				}
			}
		}
		times.sort_unstable_by(f64::total_cmp);
		for span in times.windows(2) {
			let (a, b) = (span[0], span[1]);
			if b <= a {
				continue;
			}
			let (x, z) = self.cell(p + d * ((a + b) * 0.5));
			let flipped = self.flipped(x, z);
			let sign = if flipped { 1. } else { -1. };
			let total = d.x + sign * d.y;
			let local = p - DVec2::new(x as f64, z as f64);
			let diagonal = ((if flipped { 1. } else { 0. }) - local.x - sign * local.y) / total;
			let split = if diagonal > a && diagonal < b {
				diagonal
			} else {
				b
			};
			for (start, end) in [(a, split), (split, b)] {
				if end <= start {
					continue;
				}
				let mid = (start + end) * 0.5;
				let (h, g) = self.plane(x, z, p + d * mid);
				let n = DVec3::new(g.x, -1., g.y).normalize();
				let speed = delta.y - g.x * delta.x - g.y * delta.z;
				if speed >= -1e-8 {
					continue;
				}
				let gap = origin.y + delta.y * mid - h - radius / -n.y;
				let at_start = gap + (start - mid) * speed;
				let at_end = gap + (end - mid) * speed;
				if at_start >= -START_CONTACT_TOLERANCE && at_end <= 0.0000001 {
					return Some(((mid - gap / speed).clamp(start, end), n.as_vec3()));
				}
			}
		}
		None
	}
}
