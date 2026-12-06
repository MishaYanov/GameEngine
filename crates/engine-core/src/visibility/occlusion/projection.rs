use glam::{DMat4, DVec2, DVec4, Mat4};

// Bound arithmetic error for a four-term dot product plus conservative extra
// room for non-fused shader operations and device-specific division.
const DOT_ERROR_FACTOR: f64 = 12.0 * f32::EPSILON as f64;
const DIVIDE_ERROR_MARGIN: f64 = 4.0 * f32::EPSILON as f64;
// Vulkan provides at least four subpixel precision bits. Reserve two of those
// subpixel units around both rasterized triangles and occludee bounds.
const RASTER_MARGIN_PIXELS: f64 = 0.125;
const FLOAT_LIMIT: f64 = f32::MAX as f64 * 0.5;
const MIN_CLIP_W: f64 = 1.0e-6;
const FLUSH_MARGIN: f64 = 8.0 * f32::MIN_POSITIVE as f64;

#[derive(Clone, Copy)]
pub(super) struct OcclusionProjection {
	matrix: RoundedMatrix,
	half_grid: DVec2,
	raster_margin_ndc: DVec2,
}

#[derive(Clone, Copy)]
pub(super) struct MeshProjection {
	camera: OcclusionProjection,
	model: RoundedMatrix,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Projected {
	pub(super) cell: DVec2,
	pub(super) cell_error: DVec2,
	pub(super) near: f64,
	pub(super) far: f64,
}

#[derive(Clone, Copy)]
struct RoundedMatrix {
	central: DMat4,
	absolute: DMat4,
}

impl OcclusionProjection {
	pub(super) fn new(matrix: Mat4, viewport: [u32; 2], grid: [u32; 2]) -> Option<Self> {
		let [width, height] = viewport;
		if width < grid[0] || height < grid[1] || !valid_matrix(matrix) {
			return None;
		}
		let matrix = RoundedMatrix::new(matrix);
		let determinant = matrix.central.determinant();
		if !determinant.is_finite() || determinant == 0.0 {
			return None;
		}
		Some(Self {
			matrix,
			half_grid: DVec2::new(f64::from(grid[0]), f64::from(grid[1])) * 0.5,
			raster_margin_ndc: DVec2::new(
				2.0 * RASTER_MARGIN_PIXELS / f64::from(width),
				2.0 * RASTER_MARGIN_PIXELS / f64::from(height),
			),
		})
	}

	pub(super) fn for_mesh(self, model: Mat4) -> Option<MeshProjection> {
		// Ordinary mesh models are affine. Reject any projective transform so
		// a bounding box's interior cannot exceed its corner depth interval.
		if !valid_matrix(model) || model.row(3).to_array() != [0.0, 0.0, 0.0, 1.0] {
			return None;
		}
		Some(MeshProjection {
			camera: self,
			model: RoundedMatrix::new(model),
		})
	}
}

impl MeshProjection {
	pub(super) fn point(self, [x, y, z]: [f32; 3]) -> Option<Projected> {
		if [x, y, z].into_iter().any(|value| !valid_input(value)) {
			return None;
		}
		let input = DVec4::new(f64::from(x), f64::from(y), f64::from(z), 1.0);
		let (world, world_error) = self.model.transform(input, DVec4::ZERO)?;
		let (clip, clip_error) = self.camera.matrix.transform(world, world_error)?;
		let safe_w = clip.w - clip_error.w;
		if safe_w <= MIN_CLIP_W {
			return None;
		}
		let ndc = clip.truncate() / clip.w;
		let error =
			(clip_error.truncate() + ndc.abs() * clip_error.w) / safe_w + DIVIDE_ERROR_MARGIN;
		let xy = ndc.truncate();
		let cell_error_ndc = error.truncate() + self.camera.raster_margin_ndc;
		let near = ndc.z - error.z;
		let far = ndc.z + error.z;
		if near <= 0.0 || far >= 1.0 || (xy.abs() + cell_error_ndc).max_element() >= 1.0 {
			return None;
		}
		Some(Projected {
			cell: (xy + DVec2::ONE) * self.camera.half_grid,
			cell_error: cell_error_ndc * self.camera.half_grid,
			near,
			far,
		})
	}
}

fn valid_matrix(matrix: Mat4) -> bool {
	matrix.to_cols_array().into_iter().all(valid_input)
}

fn valid_input(value: f32) -> bool {
	// A GPU may flush subnormal operands to zero. Another large operand
	// could otherwise amplify that difference into visible coverage.
	value == 0.0 || value.is_normal()
}

impl RoundedMatrix {
	fn new(matrix: Mat4) -> Self {
		let central = matrix.as_dmat4();
		let absolute = DMat4::from_cols_array(&central.to_cols_array().map(f64::abs));
		Self { central, absolute }
	}

	fn transform(self, value: DVec4, input_error: DVec4) -> Option<(DVec4, DVec4)> {
		let magnitude = self.absolute * (value.abs() + input_error);
		// If a component can overflow during f32 evaluation, the double
		// precision result cannot establish visibility on the GPU.
		if !magnitude.is_finite() || magnitude.max_element() > FLOAT_LIMIT {
			return None;
		}
		let rounding = magnitude * DOT_ERROR_FACTOR + FLUSH_MARGIN;
		let propagated = self.absolute * input_error;
		Some((self.central * value, propagated + rounding))
	}
}
