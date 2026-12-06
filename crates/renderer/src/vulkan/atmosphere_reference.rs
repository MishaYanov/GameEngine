//! Validated atmosphere input and reference math for height fog rendering.

#[cfg(test)]
use glam::Vec2;
use glam::{Mat4, Vec3};

#[cfg(test)]
const HDR_LIMIT: f32 = 65_504.0;
#[cfg(test)]
const TAU_OPAQUE: f64 = 80.0;
#[cfg(test)]
const BACKGROUND_DEPTH: f32 = 1.0;

/// Integration step count used for a half-resolution fog pass.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VolumetricQuality {
	Low,
	High,
}

impl VolumetricQuality {
	pub(crate) const fn steps(self) -> u32 {
		match self {
			Self::Low => 16,
			Self::High => 32,
		}
	}
}

/// Height-dependent medium properties in linear RGB and scene units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VolumetricFog {
	pub tint_linear: [f32; 3],
	pub density: f32,
	pub height_falloff: f32,
	pub base_height: f32,
	pub start_distance: f32,
	pub end_distance: f32,
	pub scattering_intensity: f32,
	pub phase_anisotropy: f32,
	pub quality: VolumetricQuality,
}

impl VolumetricFog {
	pub fn validate(self) -> Result<(), &'static str> {
		let normalized = (0.0..=1.0).contains(&self.density)
			&& (0.0..=1.0).contains(&self.height_falloff)
			&& (0.0..=1.0).contains(&self.scattering_intensity)
			&& self
				.tint_linear
				.into_iter()
				.all(|channel| (0.0..=1.0).contains(&channel));
		if !normalized || !(-0.8..=0.8).contains(&self.phase_anisotropy) {
			return Err(
				"Fog tint, density, falloff, and scattering require 0–1, and phase anisotropy requires -0.8–0.8",
			);
		}
		if !self.base_height.is_finite()
			|| !(0.0..self.end_distance).contains(&self.start_distance)
			|| !self.end_distance.is_finite()
		{
			return Err("Fog requires finite base height and ordered nonnegative distances");
		}
		Ok(())
	}
}

/// The directional source and its optional shadow projection.
#[derive(Clone, Copy)]
pub(crate) struct AtmosphereSun {
	pub(crate) radiance: [f32; 3],
	pub(crate) direction: [f32; 3],
	pub(crate) shadow_projection: Option<Mat4>,
}

/// std140 layout shared by the integration and resolve passes.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct AtmosphereUniform {
	inverse_view_projection: [f32; 16],
	sun_view_projection: [f32; 16],
	tint_density: [f32; 4],
	falloff_base_start_end: [f32; 4],
	scattering_phase: [f32; 4],
	broad_radiance: [f32; 4],
	sun_radiance: [f32; 4],
	sun_direction: [f32; 4],
	content_rect: [i32; 4],
	quality_and_projection: [u32; 4],
}

impl AtmosphereUniform {
	pub(crate) fn new(
		profile: VolumetricFog,
		view_projection: Mat4,
		content_rect: [i32; 4],
		broad_radiance: [f32; 3],
		sun: Option<AtmosphereSun>,
	) -> Result<Self, &'static str> {
		profile.validate()?;
		let determinant = view_projection.determinant();
		if !determinant.is_finite() || determinant == 0.0 {
			return Err("Volumetric fog requires an invertible camera matrix");
		}
		let inverse = view_projection.inverse();
		if !inverse.is_finite() {
			return Err("Volumetric fog requires a finite inverse camera matrix");
		}
		let [x, y, width, height] = content_rect;
		if x < 0
			|| y < 0 || width <= 0
			|| height <= 0
			|| x.checked_add(width).is_none()
			|| y.checked_add(height).is_none()
			|| width == i32::MAX
			|| height == i32::MAX
		{
			return Err("Volumetric fog requires a bounded nonempty render region");
		}
		let sun = sun.and_then(|sun| {
			Some(AtmosphereSun {
				direction: Vec3::from_array(sun.direction).try_normalize()?.to_array(),
				..sun
			})
		});
		let sun_projection = sun
			.and_then(|sun| sun.shadow_projection)
			.filter(Mat4::is_finite);
		let row = |[r, g, b]: [f32; 3]| [r, g, b, 0.0];
		let [r, g, b] = profile.tint_linear;
		let perspective = view_projection
			.transpose()
			.w_axis
			.truncate()
			.length_squared()
			> f32::EPSILON;
		Ok(Self {
			inverse_view_projection: inverse.to_cols_array(),
			sun_view_projection: sun_projection.unwrap_or(Mat4::IDENTITY).to_cols_array(),
			tint_density: [r, g, b, profile.density],
			falloff_base_start_end: [
				profile.height_falloff,
				profile.base_height,
				profile.start_distance,
				profile.end_distance,
			],
			scattering_phase: [
				profile.scattering_intensity,
				profile.phase_anisotropy,
				0.0,
				0.0,
			],
			broad_radiance: row(broad_radiance),
			sun_radiance: row(sun.map_or([0.0; 3], |sun| sun.radiance)),
			sun_direction: row(sun.map_or([0.0; 3], |sun| sun.direction)),
			content_rect,
			quality_and_projection: [
				profile.quality.steps(),
				u32::from(perspective),
				u32::from(sun_projection.is_some()),
				0,
			],
		})
	}
}

/// A Vulkan depth ray directed from the perspective eye or the orthographic near plane.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FogRay {
	pub(crate) origin: Vec3,
	pub(crate) direction: Vec3,
	pub(crate) end: f32,
}

#[cfg(test)]
impl FogRay {
	pub(crate) fn from_depth(
		inverse_projection: Mat4,
		perspective: bool,
		ndc: Vec2,
		depth: f32,
		end: f32,
	) -> Option<Self> {
		if !inverse_projection.is_finite()
			|| !ndc.is_finite()
			|| !(0.0..=BACKGROUND_DEPTH).contains(&depth)
			|| !end.is_finite()
			|| end <= 0.0
		{
			return None;
		}
		let unproject = |depth| {
			let clip = inverse_projection * ndc.extend(depth).extend(1.0);
			let point = clip.truncate() / clip.w;
			point.is_finite().then_some(point)
		};
		let near = unproject(0.0)?;
		let (origin, direction) = if perspective {
			let eye = inverse_projection.z_axis;
			let origin = eye.truncate() / eye.w;
			(origin, (near - origin).try_normalize()?)
		} else {
			(near, inverse_projection.z_axis.truncate().try_normalize()?)
		};
		let end = if depth == BACKGROUND_DEPTH {
			end
		} else {
			let displacement = unproject(depth)?.as_dvec3() - origin.as_dvec3();
			let distance = displacement.dot(direction.as_dvec3());
			distance.clamp(0.0, f64::from(end)) as f32
		};
		Some(Self {
			origin,
			direction,
			end,
		})
	}
}

#[derive(Clone, Copy, Debug)]
#[cfg(test)]
pub(crate) struct FogLighting {
	/// Hemispherically averaged broad radiance from ambient and sky.
	pub(crate) broad_rgb: Vec3,
	/// Direction in which the selected light's photons travel.
	pub(crate) sun_direction: Vec3,
	pub(crate) sun_rgb: Vec3,
}

#[derive(Clone, Copy, Debug)]
#[cfg(test)]
pub(crate) struct FogResult {
	pub(crate) radiance: Vec3,
	pub(crate) transmission: f32,
}

#[cfg(test)]
impl FogRay {
	pub(crate) fn integrate(
		self,
		fog: VolumetricFog,
		light: FogLighting,
		visibility: impl Fn(Vec3) -> f32,
	) -> FogResult {
		let begin = fog.start_distance;
		let end = self.end.min(fog.end_distance);
		if fog.density <= 0.0 || end <= begin {
			return FogResult {
				radiance: Vec3::ZERO,
				transmission: 1.0,
			};
		}
		let steps = fog.quality.steps();
		let width = (f64::from(end) - f64::from(begin)) / f64::from(steps);
		let origin = self.origin.as_dvec3();
		let direction = self.direction.as_dvec3();
		let phase = light.sun_direction.try_normalize().map_or(0.0, |sun| {
			phase_henyey_greenstein(-self.direction.dot(sun), fog.phase_anisotropy)
		});
		let sun = bounded_radiance(light.sun_rgb) * phase;
		let broad = bounded_radiance(light.broad_rgb);
		let color = Vec3::from_array(fog.tint_linear) * fog.scattering_intensity;
		let mut radiance = Vec3::ZERO;
		let mut transmission = 1.0;
		for step in 0..steps {
			let distance = f64::from(begin) + f64::from(step) * width;
			let height = origin.y + direction.y * distance;
			let high = if direction.y >= 0.0 {
				height + direction.y * width
			} else {
				height
			};
			let low = if direction.y >= 0.0 {
				height
			} else {
				height + direction.y * width
			};
			let tau = optical_depth(fog, low, high, width);
			let opacity = -(-tau).exp_m1() as f32;
			if opacity > 0.0 && transmission > 1e-7 {
				let sample = (origin + direction * (distance + 0.5 * width)).as_vec3();
				let shadow = if phase > 0.0 && sample.is_finite() {
					finite_nonnegative(visibility(sample)).min(1.0)
				} else {
					0.0
				};
				radiance += color * (broad + sun * shadow) * (transmission * opacity);
			}
			transmission *= (-tau).exp() as f32;
		}
		FogResult {
			radiance: bounded_radiance(radiance),
			transmission,
		}
	}
}

/// Integrate extinction over one straight segment. Density is constant below
/// the base height, then falls exponentially above it.
#[cfg(test)]
fn optical_depth(fog: VolumetricFog, low: f64, high: f64, length: f64) -> f64 {
	if length <= 0.0 || fog.density <= 0.0 {
		return 0.0;
	}
	let altitude = low - f64::from(fog.base_height);
	let rise = high - low;
	let k = f64::from(fog.height_falloff);
	let density = f64::from(fog.density);
	if rise <= 0.0 {
		return (density * length * (-altitude.max(0.0) * k).exp()).min(TAU_OPAQUE);
	}
	let above_length_fraction = (1.0 + altitude.min(0.0) / rise).clamp(0.0, 1.0);
	let span = rise * above_length_fraction * k;
	let integral = if span <= 1e-6 {
		1.0 - 0.5 * span
	} else {
		-(-span).exp_m1() / span
	};
	let below = 1.0 - above_length_fraction;
	let above = above_length_fraction * (-altitude.max(0.0) * k).exp() * integral;
	(density * length * (below + above)).min(TAU_OPAQUE)
}

/// The normalized phase function in inverse steradians, g=0 giving 1/(4π).
#[cfg(test)]
fn phase_henyey_greenstein(cosine: f32, g: f32) -> f32 {
	let cosine = cosine.clamp(-1.0, 1.0);
	let base = 1.0 + g * g - 2.0 * g * cosine;
	(1.0 - g * g) / (4.0 * std::f32::consts::PI * base * base.sqrt())
}

#[cfg(test)]
fn bounded_radiance(value: Vec3) -> Vec3 {
	Vec3::from_array(
		value
			.to_array()
			.map(|channel| finite_nonnegative(channel).min(HDR_LIMIT)),
	)
}

#[cfg(test)]
fn finite_nonnegative(value: f32) -> f32 {
	if value.is_nan() { 0.0 } else { value.max(0.0) }
}

#[cfg(test)]
#[path = "atmosphere_reference/tests.rs"]
mod tests;
