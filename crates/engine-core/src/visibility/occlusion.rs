//! Conservative camera-only software occlusion for static opaque triangles.

use glam::{DVec2, Mat4};

use crate::Bounds3;

mod projection;
use projection::{MeshProjection, OcclusionProjection, Projected};

const MAX_GRID_AXIS: u32 = 128;
const MAX_GRID_CELLS: u32 = 8_192;
const MAX_OCCLUDER_TRIANGLES: u32 = 16_384;
const MAX_RASTER_CELLS: u32 = 196_608;
const MAX_CANDIDATES: u32 = 16_384;
const MAX_CANDIDATE_CELLS: u32 = 262_144;
const DEPTH_EPSILON: f64 = 1.0e-4;

/// Front face in a positive-height Vulkan framebuffer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OccluderFacing {
	CounterClockwise,
	Clockwise,
	DoubleSided,
}

/// Camera occlusion work for the current frame.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct OcclusionStats {
	pub occluder_triangles: u32,
	pub projected_triangles: u32,
	pub raster_cells_tested: u32,
	pub covered_cells: u32,
	pub candidates: u32,
	pub candidate_cells_tested: u32,
	pub occluded_candidates: u32,
	/// Triangles are collected before querying. Exhaustion disables further rejection.
	pub budget_exhausted: bool,
}

/// Reusable depth grid. Build it from complete opaque surfaces before testing
/// camera visibility. Uncertain projection keeps the geometry visible.
pub struct OcclusionGrid {
	width: u32,
	height: u32,
	depth: Box<[f32]>,
	projection: Option<OcclusionProjection>,
	stats: OcclusionStats,
	query_started: bool,
}

struct Rect {
	x: [u32; 2],
	y: [u32; 2],
}

#[derive(Clone, Copy)]
struct Edge {
	origin: DVec2,
	vector: DVec2,
	origin_error: DVec2,
	vector_error: DVec2,
}

impl OcclusionGrid {
	/// The supported grid is at most 128 samples per axis and 8,192 cells.
	pub fn new(width: u32, height: u32) -> Result<Self, &'static str> {
		if !(1..=MAX_GRID_AXIS).contains(&width)
			|| !(1..=MAX_GRID_AXIS).contains(&height)
			|| width * height > MAX_GRID_CELLS
		{
			return Err("Occlusion grid size exceeds its axis or cell limit");
		}
		Ok(Self {
			width,
			height,
			depth: vec![f32::INFINITY; (width * height) as usize].into_boxed_slice(),
			projection: None,
			stats: OcclusionStats::default(),
			query_started: false,
		})
	}

	/// Reset without allocating. The physical viewport sizes the raster safety
	/// margin. Invalid camera or dimensions disable rejection for this frame.
	pub fn begin_frame(&mut self, view_projection: Mat4, viewport_px: [u32; 2]) -> bool {
		self.depth.fill(f32::INFINITY);
		self.stats = OcclusionStats::default();
		self.query_started = false;
		self.projection =
			OcclusionProjection::new(view_projection, viewport_px, [self.width, self.height]);
		self.projection.is_some()
	}

	/// Add indexed geometry in its local mesh coordinates. The caller chooses
	/// static opaque triangles drawn with this exact model and face convention.
	/// Clipped, invalid, and subpixel-uncertain triangles add no coverage.
	/// Add all occluders before the first call to `occludes_bounds`.
	pub fn add_indexed_occluder(
		&mut self,
		model: Mat4,
		positions: &[[f32; 3]],
		indices: &[u32],
		facing: OccluderFacing,
	) {
		if self.query_started || self.stats.budget_exhausted {
			return;
		}
		let Some(mesh) = self.projection.and_then(|project| project.for_mesh(model)) else {
			return;
		};
		let (triangles, remainder) = indices.as_chunks::<3>();
		if triangles.len() > (MAX_OCCLUDER_TRIANGLES - self.stats.occluder_triangles) as usize {
			self.stats.budget_exhausted = true;
			return;
		}
		if !remainder.is_empty()
			|| indices
				.iter()
				.any(|&index| index as usize >= positions.len())
		{
			self.stats.occluder_triangles += triangles.len() as u32;
			return;
		}
		for &triangle in triangles {
			self.stats.occluder_triangles += 1;
			let projected = triangle.map(|index| mesh.point(positions[index as usize]));
			if let [Some(a), Some(b), Some(c)] = projected {
				self.raster_triangle([a, b, c], facing);
				if self.stats.budget_exhausted {
					return;
				}
			}
		}
	}

	/// Reject only when every touched cell contains a certain visible surface
	/// strictly closer than the projected full-detail bounds.
	pub fn occludes_bounds(&mut self, model: Mat4, bounds: Bounds3) -> bool {
		self.query_started = true;
		if self.stats.budget_exhausted {
			return false;
		}
		if self.stats.candidates == MAX_CANDIDATES {
			self.stats.budget_exhausted = true;
			return false;
		}
		self.stats.candidates += 1;
		if self.stats.covered_cells == 0 {
			return false;
		}
		let Some(mesh) = self.projection.and_then(|project| project.for_mesh(model)) else {
			return false;
		};
		let Some((points, nearest)) = projected_bounds(mesh, bounds) else {
			return false;
		};
		let Some(rect) = Rect::from_points(&points, self.width, self.height) else {
			return false;
		};
		let work = rect.cells();
		if work > MAX_CANDIDATE_CELLS - self.stats.candidate_cells_tested {
			self.stats.budget_exhausted = true;
			return false;
		}
		self.stats.candidate_cells_tested += work;
		for y in rect.y[0]..rect.y[1] {
			for x in rect.x[0]..rect.x[1] {
				let covered_depth = f64::from(self.depth[(y * self.width + x) as usize]);
				if nearest <= covered_depth + DEPTH_EPSILON {
					return false;
				}
			}
		}
		self.stats.occluded_candidates += 1;
		true
	}

	pub fn stats(&self) -> OcclusionStats {
		self.stats
	}

	fn raster_triangle(&mut self, points: [Projected; 3], facing: OccluderFacing) {
		let [a, b, c] = points;
		let counter_clockwise = match Edge::new(a, b).certain_side(c.cell, c.cell_error) {
			Some(sign) => sign < 0.0,
			None => return,
		};
		if matches!(facing, OccluderFacing::CounterClockwise) && !counter_clockwise
			|| matches!(facing, OccluderFacing::Clockwise) && counter_clockwise
		{
			return;
		}
		let Some(rect) = Rect::from_points(&points, self.width, self.height) else {
			return;
		};
		let work = rect.cells();
		if work > MAX_RASTER_CELLS - self.stats.raster_cells_tested {
			self.stats.budget_exhausted = true;
			return;
		}
		self.stats.projected_triangles += 1;
		self.stats.raster_cells_tested += work;
		let edges = if counter_clockwise {
			[Edge::new(b, a), Edge::new(c, b), Edge::new(a, c)]
		} else {
			[Edge::new(a, b), Edge::new(b, c), Edge::new(c, a)]
		};
		let farthest = points
			.into_iter()
			.map(|point| point.far)
			.fold(0.0_f64, f64::max);
		let farthest = (farthest as f32).next_up();
		for y in rect.y[0]..rect.y[1] {
			for x in rect.x[0]..rect.x[1] {
				let low = DVec2::new(f64::from(x), f64::from(y));
				if edges.iter().all(|edge| edge.contains_cell(low)) {
					let cell = &mut self.depth[(y * self.width + x) as usize];
					self.stats.covered_cells += u32::from(cell.is_infinite());
					*cell = cell.min(farthest);
				}
			}
		}
	}
}

impl Rect {
	fn from_points(points: &[Projected], width: u32, height: u32) -> Option<Self> {
		let (min, max) = points.iter().fold(
			(DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY)),
			|(min, max), point| {
				(
					min.min(point.cell - point.cell_error),
					max.max(point.cell + point.cell_error),
				)
			},
		);
		if !min.is_finite()
			|| !max.is_finite()
			|| min.x < 0.0
			|| min.y < 0.0
			|| max.x >= f64::from(width)
			|| max.y >= f64::from(height)
		{
			return None;
		}
		Some(Self {
			x: [min.x.floor() as u32, max.x.floor() as u32 + 1],
			y: [min.y.floor() as u32, max.y.floor() as u32 + 1],
		})
	}

	fn cells(&self) -> u32 {
		(self.x[1] - self.x[0]) * (self.y[1] - self.y[0])
	}
}

impl Edge {
	fn new(a: Projected, b: Projected) -> Self {
		Self {
			origin: a.cell,
			vector: b.cell - a.cell,
			origin_error: a.cell_error,
			vector_error: a.cell_error + b.cell_error,
		}
	}

	fn certain_side(&self, point: DVec2, point_error: DVec2) -> Option<f64> {
		let relative = point - self.origin;
		let sign = self.vector.perp_dot(relative);
		let error = self.error(relative.abs(), self.origin_error + point_error);
		(sign.abs() > error).then_some(sign)
	}

	fn error(&self, relative_absolute: DVec2, relative_error: DVec2) -> f64 {
		let cross_bound = |a: DVec2, b: DVec2| a.x * b.y + a.y * b.x;
		cross_bound(self.vector.abs(), relative_error)
			+ cross_bound(self.vector_error, relative_absolute + relative_error)
			+ 1e-12
	}

	fn contains_cell(&self, low: DVec2) -> bool {
		let high = low + DVec2::ONE;
		let near_corner = DVec2::new(
			if self.vector.y <= 0.0 { low.x } else { high.x },
			if self.vector.x >= 0.0 { low.y } else { high.y },
		);
		let relative_bound = (low - self.origin).abs().max((high - self.origin).abs());
		self.vector.perp_dot(near_corner - self.origin)
			> self.error(relative_bound, self.origin_error)
	}
}

fn projected_bounds(mesh: MeshProjection, bounds: Bounds3) -> Option<([Projected; 8], f64)> {
	// The affine clip volume is convex and all corner W intervals are positive.
	// The perspective divide therefore takes its coordinate extrema at corners.
	let min = bounds.min();
	let max = bounds.max();
	let mut projected = [Projected::default(); 8];
	let mut nearest = 1.0_f64;
	for (corner, target) in projected.iter_mut().enumerate() {
		let point = std::array::from_fn(|axis| {
			if corner & (1 << axis) == 0 {
				min[axis]
			} else {
				max[axis]
			}
		});
		let point = mesh.point(point)?;
		nearest = nearest.min(point.near);
		*target = point;
	}
	Some((projected, nearest))
}

#[cfg(test)]
mod tests;
