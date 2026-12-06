//! Validated light-space geometry for the selected local shadow caster.

use glam::{Mat4, Vec3, Vec4};

pub(crate) const LOCAL_MAP_EDGE: u32 = 512;
const MIN_SPOT_HALF_ANGLE: f32 = 0.125_f32.to_radians();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub(crate) enum PointShadowFace {
	PositiveX,
	NegativeX,
	PositiveY,
	NegativeY,
	PositiveZ,
	NegativeZ,
}

impl PointShadowFace {
	pub(crate) const ALL: [Self; 6] = [
		Self::PositiveX,
		Self::NegativeX,
		Self::PositiveY,
		Self::NegativeY,
		Self::PositiveZ,
		Self::NegativeZ,
	];

	/// The dominant axis selects the layer. Exact corner and edge ties prefer X, then Y.
	#[cfg(test)]
	pub(crate) fn for_offset(offset: Vec3) -> Option<Self> {
		if !offset.is_finite() || offset == Vec3::ZERO {
			return None;
		}
		let weight = offset.abs();
		let face = if weight.x >= weight.y && weight.x >= weight.z {
			if offset.x >= 0.0 {
				Self::PositiveX
			} else {
				Self::NegativeX
			}
		} else if weight.y >= weight.z {
			if offset.y >= 0.0 {
				Self::PositiveY
			} else {
				Self::NegativeY
			}
		} else if offset.z >= 0.0 {
			Self::PositiveZ
		} else {
			Self::NegativeZ
		};
		Some(face)
	}

	pub(crate) const fn basis(self) -> (Vec3, Vec3) {
		match self {
			Self::PositiveX => (Vec3::X, Vec3::Y),
			Self::NegativeX => (Vec3::NEG_X, Vec3::Y),
			Self::PositiveY => (Vec3::Y, Vec3::NEG_Z),
			Self::NegativeY => (Vec3::NEG_Y, Vec3::Z),
			Self::PositiveZ => (Vec3::Z, Vec3::Y),
			Self::NegativeZ => (Vec3::NEG_Z, Vec3::Y),
		}
	}
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SpotCone {
	direction: Vec3,
	inner_half_angle: f32,
	outer_half_angle: f32,
}

impl SpotCone {
	/// Cone angles describe one side of the axis and use radians.
	pub(crate) fn new(
		direction: [f32; 3],
		inner_half_angle: f32,
		outer_half_angle: f32,
	) -> Result<Self, &'static str> {
		if !outer_half_angle.is_finite()
			|| outer_half_angle <= 0.0
			|| outer_half_angle >= std::f32::consts::FRAC_PI_2
			|| !(0.0..=outer_half_angle).contains(&inner_half_angle)
		{
			return Err("Spotlight requires ordered inner and outer half-angles below 90 degrees");
		}
		let direction = Vec3::from_array(direction)
			.try_normalize()
			.ok_or("Spotlight direction must be finite and nonzero")?;
		Ok(Self {
			direction,
			inner_half_angle,
			outer_half_angle,
		})
	}

	pub(crate) fn direction(self) -> Vec3 {
		self.direction
	}

	pub(crate) fn cosine_limits(self) -> [f32; 2] {
		[self.outer_half_angle.cos(), self.inner_half_angle.cos()]
	}

	#[cfg(test)]
	fn attenuation(self, light_to_point: Vec3) -> f32 {
		let alignment = self.direction.dot(light_to_point);
		let [outer, inner] = self.cosine_limits();
		let span = inner - outer;
		if span <= 1.0e-7 {
			return if alignment >= outer { 1.0 } else { 0.0 };
		}
		let normalized = ((alignment - outer) / span).clamp(0.0, 1.0);
		normalized * normalized * (3.0 - 2.0 * normalized)
	}
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ShadowLight {
	Point {
		position: [f32; 3],
		range: f32,
	},
	Spot {
		position: [f32; 3],
		range: f32,
		cone: SpotCone,
	},
}

pub(crate) struct LocalShadowViews {
	views: [LightView; 6],
	count: usize,
	light_index: u32,
}

impl LocalShadowViews {
	pub(crate) fn layer_count(&self) -> u32 {
		self.count as u32
	}

	/// The ordered light list must match the one packed into the lighting uniform.
	/// Directional entries use None so a stale selected index fails validation.
	pub(crate) fn selected(
		index: Option<usize>,
		lights: &[Option<ShadowLight>],
	) -> Result<Option<Self>, &'static str> {
		let Some(index) = index else { return Ok(None) };
		let light = lights
			.get(index)
			.copied()
			.flatten()
			.ok_or("Select an enabled Point or Spot light for local shadows")?;
		let light_index = u32::try_from(index)
			.ok()
			.and_then(|index| index.checked_add(1))
			.ok_or("Too many local shadow lights")?;
		let (views, count) = match light {
			ShadowLight::Point { position, range } => {
				let clip = ClipDepth::new(range)?;
				let mut views =
					[LightView::from_point_face(position, clip, PointShadowFace::ALL[0])?; 6];
				for (view, face) in views.iter_mut().zip(PointShadowFace::ALL).skip(1) {
					*view = LightView::from_point_face(position, clip, face)?;
				}
				(views, 6)
			}
			ShadowLight::Spot {
				position,
				range,
				cone,
			} => {
				let clip = ClipDepth::new(range)?;
				let up = if cone.direction().y.abs() <= 0.99 {
					Vec3::Y
				} else {
					Vec3::Z
				};
				// Very narrow cones can round to equal cosines in f32. The map
				// covers at least this cone, while the light shader uses authored cutoffs.
				let half_angle = cone.outer_half_angle.max(MIN_SPOT_HALF_ANGLE);
				let view = LightView::new(position, clip, cone.direction(), up, half_angle)?;
				([view; 6], 1)
			}
		};
		Ok(Some(Self {
			views,
			count,
			light_index,
		}))
	}

	pub(crate) fn view_projections(&self) -> impl ExactSizeIterator<Item = Mat4> + '_ {
		self.views[..self.count]
			.iter()
			.map(|view| view.world_view_projection)
	}

	pub(crate) fn view_projection(&self, layer: usize) -> Mat4 {
		self.views[layer].world_view_projection
	}

	/// Camera-set local shadow block shared with the lighting shaders.
	pub(crate) fn uniform(&self) -> LocalShadowUniform {
		let view = self.views[0];
		let mut uniform = LocalShadowUniform::default();
		for (output, matrix) in uniform
			.view_projections
			.iter_mut()
			.zip(self.view_projections())
		{
			*output = matrix.to_cols_array();
		}
		uniform.source_position_range = view.origin.extend(view.clip.far).to_array();
		uniform.light_info = [
			self.light_index as f32,
			self.count as f32,
			view.clip.near,
			1.0 / LOCAL_MAP_EDGE as f32,
		];
		uniform
	}
}

#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub(crate) struct LocalShadowUniform {
	view_projections: [[f32; 16]; 6],
	source_position_range: [f32; 4],
	// One-based light index (zero disables), layer count, near distance, inverse image edge.
	light_info: [f32; 4],
}

impl Default for LocalShadowUniform {
	fn default() -> Self {
		Self {
			view_projections: [Mat4::IDENTITY.to_cols_array(); 6],
			source_position_range: [0.0; 4],
			light_info: [0.0; 4],
		}
	}
}

#[derive(Debug, Clone, Copy)]
struct ClipDepth {
	near: f32,
	far: f32,
}

impl ClipDepth {
	fn new(far: f32) -> Result<Self, &'static str> {
		if !far.is_finite() || far <= 0.0 {
			return Err("Local shadow light requires a finite positive range");
		}
		let near = (far * 0.002).clamp(0.001, 0.05).min(far * 0.5);
		if near <= 0.0 || near >= far {
			return Err("Local shadow light range is too small for its projection");
		}
		Ok(Self { near, far })
	}

	#[cfg(test)]
	fn distance_at_depth(self, ndc_depth: f32) -> f32 {
		// Divide by a sum of positive terms near the far endpoint. This
		// avoids large cancellation in the usual inverse projection formula.
		self.near / ((1.0 - ndc_depth) + ndc_depth * (self.near / self.far))
	}
}

#[derive(Debug, Clone, Copy)]
struct LightView {
	origin: Vec3,
	clip: ClipDepth,
	world_view_projection: Mat4,
}

impl LightView {
	fn from_point_face(
		position: [f32; 3],
		clip: ClipDepth,
		face: PointShadowFace,
	) -> Result<Self, &'static str> {
		let (direction, up) = face.basis();
		Self::new(position, clip, direction, up, std::f32::consts::FRAC_PI_4)
	}

	fn new(
		position: [f32; 3],
		clip: ClipDepth,
		direction: Vec3,
		up: Vec3,
		half_angle: f32,
	) -> Result<Self, &'static str> {
		let origin = Vec3::from_array(position);
		if !origin.is_finite() {
			return Err("Local shadow light requires a finite position");
		}
		let view = glam::camera::rh::view::look_to_mat4(origin, direction, up);
		// Use stable depth coefficients even when far is very large. This
		// includes Vulkan's Y inversion and maps near/far to depths zero/one.
		let scale = half_angle.tan().recip();
		let depth = (1.0 - clip.near / clip.far).recip();
		let projection = Mat4::from_cols(
			Vec4::new(scale, 0.0, 0.0, 0.0),
			Vec4::new(0.0, -scale, 0.0, 0.0),
			Vec4::new(0.0, 0.0, -depth, -1.0),
			Vec4::new(0.0, 0.0, -(clip.near * depth), 0.0),
		);
		let world_view_projection = projection * view;
		if !world_view_projection.is_finite() {
			return Err("Local shadow transform overflows the projection");
		}
		Ok(Self {
			origin,
			clip,
			world_view_projection,
		})
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use glam::Vec2;

	fn source() -> [f32; 3] {
		[0.0; 3]
	}

	fn point() -> LocalShadowViews {
		LocalShadowViews::selected(
			Some(1),
			&[
				None,
				Some(ShadowLight::Point {
					position: source(),
					range: 48.0,
				}),
			],
		)
		.unwrap()
		.unwrap()
	}

	#[test]
	fn spot_selection_and_equal_cone_angles_are_supported() {
		let cone = SpotCone::new([0.0, -2.0, 0.0], 0.5, 0.5).unwrap();
		assert_eq!(cone.cosine_limits(), [0.5_f32.cos(); 2]);
		assert_eq!(cone.direction(), Vec3::NEG_Y);
		assert_eq!(cone.attenuation(Vec3::NEG_Y), 1.0);
		assert_eq!(cone.attenuation(Vec3::X), 0.0);
		assert!(SpotCone::new(source(), 0.0, 0.5).is_err());
		assert!(SpotCone::new([1.0, 0.0, 0.0], 0.6, 0.5).is_err());
		assert!(SpotCone::new([1.0, 0.0, 0.0], 0.0, std::f32::consts::FRAC_PI_2).is_err());
		let light = ShadowLight::Spot {
			position: source(),
			range: 32.0,
			cone,
		};
		let views = LocalShadowViews::selected(Some(1), &[None, Some(light)])
			.unwrap()
			.unwrap();
		assert_eq!(views.view_projections().len(), 1);
		assert_eq!(views.uniform().light_info, [2.0, 1.0, 0.05, 1.0 / 512.0]);
		let ndc = views.views[0]
			.world_view_projection
			.project_point3(Vec3::new(7.0 * 0.5_f32.tan(), -7.0, 0.0));
		assert!((ndc.x.abs() - 1.0).abs() < 1.0e-6);
		assert!(LocalShadowViews::selected(Some(0), &[None]).is_err());
		assert!(LocalShadowViews::selected(Some(1), &[Some(light)]).is_err());
		assert!(
			LocalShadowViews::selected(None, &[Some(light)])
				.unwrap()
				.is_none()
		);
	}

	#[test]
	fn cube_axes_project_to_face_centers_with_matching_vulkan_depth() {
		let views = point();
		assert_eq!(views.uniform().light_info, [2.0, 6.0, 0.05, 1.0 / 512.0]);
		for (face, view) in PointShadowFace::ALL.into_iter().zip(&views.views) {
			let (forward, up) = face.basis();
			let right = forward.cross(up);
			assert_eq!(PointShadowFace::for_offset(forward), Some(face));
			let project = |v| view.world_view_projection.project_point3(v);
			assert!((project(forward * view.clip.near).z - 0.0).abs() < 1.0e-6);
			assert!((project(forward * view.clip.far).z - 1.0).abs() < 1.0e-6);
			let below_right = project(forward * 8.0 + (right - up) * 2.0);
			assert!(
				below_right
					.truncate()
					.abs_diff_eq(Vec2::splat(0.25), 1.0e-6)
			);
			assert!((view.clip.distance_at_depth(below_right.z) - 8.0).abs() < 1.0e-4);
		}
	}

	#[test]
	fn cube_seams_choose_adjacent_layers_and_share_view_depth() {
		let views = point();
		let seam = Vec3::new(8.0, 8.0, 3.0);
		let project = |face: PointShadowFace, v| {
			views.views[face as usize]
				.world_view_projection
				.project_point3(v)
		};
		let x = project(PointShadowFace::PositiveX, seam);
		let y = project(PointShadowFace::PositiveY, seam);
		assert_eq!(
			PointShadowFace::for_offset(seam),
			Some(PointShadowFace::PositiveX)
		);
		assert!((x.y.abs() - 1.0).abs() < 1.0e-6);
		assert!((y.x.abs() - 1.0).abs() < 1.0e-6);
		assert!((x.z - y.z).abs() < 1.0e-6);
		for (offset, face) in [
			(Vec3::new(0.01, 0.0, 0.0), PointShadowFace::PositiveX),
			(Vec3::new(0.0, 0.01, 0.0), PointShadowFace::PositiveY),
		] {
			assert_eq!(PointShadowFace::for_offset(seam + offset), Some(face));
			assert!(project(face, seam + offset).truncate().abs().max_element() < 1.0);
		}
		assert_eq!(PointShadowFace::for_offset(Vec3::ZERO), None);
		assert_eq!(PointShadowFace::for_offset(Vec3::splat(f32::NAN)), None);
		for (first, axis) in PointShadowFace::ALL.into_iter().enumerate() {
			for neighbor in PointShadowFace::ALL.into_iter().skip(first + 1) {
				let a = axis.basis().0;
				let b = neighbor.basis().0;
				if a.dot(b) != 0.0 {
					continue;
				}
				let seam = 7.0 * (a + b) + a.cross(b);
				let a_ndc = project(axis, seam);
				let b_ndc = project(neighbor, seam);
				assert!((a_ndc.truncate().abs().max_element() - 1.0).abs() < 1.0e-6);
				assert!((b_ndc.truncate().abs().max_element() - 1.0).abs() < 1.0e-6);
				assert!((a_ndc.z - b_ndc.z).abs() < 1.0e-6);
				assert_eq!(PointShadowFace::for_offset(seam + a * 0.001), Some(axis));
				assert_eq!(
					PointShadowFace::for_offset(seam + b * 0.001),
					Some(neighbor)
				);
			}
		}
	}

	#[test]
	fn off_center_light_round_trips_and_resource_contract_is_bounded() {
		let origin = Vec3::new(26.0, 17.0, -13.0);
		let light = ShadowLight::Point {
			position: origin.to_array(),
			range: 32.0,
		};
		let views = LocalShadowViews::selected(Some(0), &[Some(light)])
			.unwrap()
			.unwrap();
		let world = origin + Vec3::new(-1.0, -0.5, 3.0);
		let matrix = views.views[PointShadowFace::PositiveZ as usize].world_view_projection;
		assert!(
			matrix
				.inverse()
				.project_point3(matrix.project_point3(world))
				.abs_diff_eq(world, 2e-4)
		);
		assert_eq!(size_of::<LocalShadowUniform>(), 416);
		assert_eq!(std::mem::offset_of!(LocalShadowUniform, light_info), 400);
		assert_eq!(LOCAL_MAP_EDGE.ilog2(), 9);
		assert_eq!(LOCAL_MAP_EDGE * LOCAL_MAP_EDGE * 6 * 2, 3 * 1024 * 1024);
	}
}
