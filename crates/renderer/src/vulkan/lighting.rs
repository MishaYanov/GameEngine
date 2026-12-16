use glam::{Mat4, Vec3};

use super::CameraUniform;
use super::atmosphere_reference::{AtmosphereSun, VolumetricFog};
use super::local_shadow_geometry::{LocalShadowViews, ShadowLight, SpotCone};
use super::reflection::{ReflectionProbe, ReflectionUniform};

mod material_effects;

/// A renderer light, independent of scene serialization or editor controls.
/// Directional directions point in the direction the light rays travel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Light {
	Directional {
		direction: [f32; 3],
		color: [f32; 3],
		intensity: f32,
	},
	Point {
		position: [f32; 3],
		color: [f32; 3],
		intensity: f32,
		range: f32,
	},
	/// A bounded cone directed away from the light position. Angles are half
	/// angles in radians. Equal inner and outer angles form a hard cut-off.
	Spot {
		position: [f32; 3],
		direction: [f32; 3],
		color: [f32; 3],
		intensity: f32,
		range: f32,
		inner_half_angle: f32,
		outer_half_angle: f32,
	},
}

/// Height and distance fog parameters in world units and linear RGB.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fog {
	pub color_linear: [f32; 3],
	pub density: f32,
	pub base_height: f32,
	pub height_falloff: f32,
	pub start_distance: f32,
}

/// World-space area that restores the global HDR grade's saturation toward one.
/// Feather is measured inward from the radius, in world units. Zero gives a hard edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RestorationSphere {
	pub center: [f32; 3],
	pub radius: f32,
	pub feather: f32,
	pub weight: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct GpuRestorationSphere {
	center_radius: [f32; 4],
	feather_weight: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct GpuFog {
	color_density: [f32; 4],
	settings: [f32; 4],
	camera_origin: [f32; 4],
	camera_forward: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct GpuLight {
	position_kind: [f32; 4],
	direction_range: [f32; 4],
	color_intensity: [f32; 4],
	cone_cosines: [f32; 4],
}

/// std140 layout shared with the fragment shader. Construction validates all
/// public input before any renderer state is changed.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct LightingUniform {
	ambient_count: [f32; 4],
	lights: [GpuLight; Self::MAX_LIGHTS],
	fog: GpuFog,
	/// Linear horizon RGB and simulation seconds, zenith RGB and rain intensity.
	wet_horizon_time: [f32; 4],
	wet_zenith_rain: [f32; 4],
	features: [u32; 4],
	volume_tint_density: [f32; 4],
	volume_falloff_base_start_end: [f32; 4],
	volume_broad_radiance: [f32; 4],
	restoration_spheres: [GpuRestorationSphere; Self::MAX_RESTORATION_SPHERES],
	pub(super) reflections: ReflectionUniform,
	material_effects: [[[u32; 4]; 17]; Self::MAX_MATERIAL_EFFECTS],
}

impl LightingUniform {
	pub const MAX_LIGHTS: usize = 16;
	pub const MAX_RESTORATION_SPHERES: usize = 8;
	pub const MAX_MATERIAL_EFFECTS: usize = 8;

	pub fn set_ambient(&mut self, ambient: [f32; 3]) -> Result<(), String> {
		if !ambient.iter().all(|value| (0.0..=1.0).contains(value)) {
			return Err("Ambient color requires finite linear RGB values from 0 to 1".into());
		}
		self.ambient_count[..3].copy_from_slice(&ambient);
		Ok(())
	}

	pub(crate) fn retain_environment(&mut self, existing: &Self) {
		self.fog = existing.fog;
		self.wet_horizon_time = existing.wet_horizon_time;
		self.wet_zenith_rain = existing.wet_zenith_rain;
		self.features[1] = existing.features[1];
		self.restoration_spheres = existing.restoration_spheres;
		self.features[3] = existing.features[3];
		self.material_effects = existing.material_effects;
	}

	pub(crate) fn set_restoration_spheres(
		&mut self,
		spheres: &[RestorationSphere],
	) -> Result<(), String> {
		if spheres.len() > Self::MAX_RESTORATION_SPHERES {
			return Err("At most 8 restoration spheres are supported".into());
		}
		if spheres.is_empty() && self.features[1] == 0 {
			return Ok(());
		}
		let mut packed = [GpuRestorationSphere::default(); Self::MAX_RESTORATION_SPHERES];
		for (index, sphere) in spheres.iter().enumerate() {
			if !sphere.center.into_iter().all(f32::is_finite)
				|| !sphere.radius.is_finite()
				|| sphere.radius <= 0.0
				|| !(0.0..=sphere.radius).contains(&sphere.feather)
				|| !(0.0..=1.0).contains(&sphere.weight)
			{
				return Err(format!("Invalid restoration sphere at index {index}"));
			}
			let [x, y, z] = sphere.center;
			packed[index] = GpuRestorationSphere {
				center_radius: [x, y, z, sphere.radius],
				feather_weight: [sphere.feather, sphere.weight, 0.0, 0.0],
			};
		}
		self.features[1] = spheres.len() as u32;
		self.restoration_spheres = packed;
		Ok(())
	}

	pub(crate) fn set_restoration_active(&mut self, active: bool) {
		self.features[2] = u32::from(active);
	}

	pub(crate) fn set_surface_sky(&mut self, sky: Option<super::SkyGradient>) {
		self.reflections.sky[0] = sky.map_or(0.0, |s| s.yaw_degrees / 360.0);
		self.reflections.sky[1] = sky.map_or(1.0, |s| s.exposure_ev.exp2());
		let fallback = self.ambient_count[..3]
			.try_into()
			.expect("three color components");
		let (horizon, zenith) = sky.map_or((fallback, fallback), |sky| {
			let energy = sky.exposure_ev.exp2();
			(
				sky.horizon.map(|v| v * energy),
				sky.zenith.map(|v| v * energy),
			)
		});
		self.wet_horizon_time[..3].copy_from_slice(&horizon);
		self.wet_zenith_rain[..3].copy_from_slice(&zenith);
	}

	pub(crate) fn set_reflections(
		&mut self,
		probe: Option<ReflectionProbe>,
		sky_image: bool,
		probe_image: bool,
		plane: Option<f32>,
		region: ash::vk::Rect2D,
	) {
		let [yaw, gain, _, _] = self.reflections.sky;
		let mut settings = ReflectionUniform {
			sky: [yaw, gain, u32::from(sky_image) as f32, u32::from(probe_image) as f32],
			..Default::default()
		};
		if let Some(probe) = probe {
			let [x, y, z] = probe.center;
			settings.probe_center = [x, y, z, probe.intensity];
			settings.probe_extents[..3].copy_from_slice(&probe.half_extents);
		}
		if let Some(height) = plane {
			let forward = self.fog.camera_forward[1];
			let above = if forward.abs() > 1e-6 {
				forward < 0.0
			} else {
				self.fog.camera_origin[1] >= height
			};
			settings.plane = [height, if above { 1.0 } else { -1.0 }, 1.0, 0.0];
			settings.viewport = [
				region.offset.x as f32,
				region.offset.y as f32,
				1.0 / region.extent.width.max(1) as f32,
				1.0 / region.extent.height.max(1) as f32,
			];
		}
		self.reflections = settings;
	}

	pub(crate) fn set_probe_grid_active(&mut self, active: bool) {
		self.features[0] = u32::from(active);
	}

	pub(crate) fn suppress_analytic_fog(&mut self) {
		self.fog.color_density[3] = 0.0;
	}

	pub(crate) fn set_forward_atmosphere(
		&mut self,
		profile: VolumetricFog,
		broad_radiance: [f32; 3],
	) {
		self.suppress_analytic_fog();
		let [r, g, b] = profile.tint_linear;
		self.volume_tint_density = [
			r * profile.scattering_intensity,
			g * profile.scattering_intensity,
			b * profile.scattering_intensity,
			profile.density,
		];
		self.volume_falloff_base_start_end = [
			profile.height_falloff,
			profile.base_height,
			profile.start_distance,
			profile.end_distance,
		];
		let [r, g, b] = broad_radiance;
		self.volume_broad_radiance = [r, g, b, 0.0];
	}

	pub(crate) fn atmosphere_broad_radiance(&self) -> [f32; 3] {
		std::array::from_fn(|axis| {
			0.5 * self.ambient_count[axis]
				+ 0.25 * self.wet_horizon_time[axis]
				+ 0.25 * self.wet_zenith_rain[axis]
		})
	}

	pub(crate) fn atmosphere_sun(&self, shadow_projection: Option<Mat4>) -> Option<AtmosphereSun> {
		let (index, direction) = self.shadow_light()?;
		let light = self.lights[index];
		Some(AtmosphereSun {
			radiance: std::array::from_fn(|axis| {
				light.color_intensity[axis] * light.color_intensity[3]
			}),
			direction: direction.to_array(),
			shadow_projection,
		})
	}

	/// Stable content terms used to wake a settled exposure view.
	pub(crate) fn same_meter_lighting(&self, other: &Self) -> bool {
		self.ambient_count == other.ambient_count
			&& self.lights == other.lights
			&& self.fog == other.fog
			&& self.wet_horizon_time[..3] == other.wet_horizon_time[..3]
			&& self.wet_zenith_rain == other.wet_zenith_rain
			&& self.reflections == other.reflections
			&& self.same_meter_effects(other)
	}
	pub(crate) fn set_surface_time_seconds(&mut self, seconds: f64) {
		if seconds.is_finite() {
			self.wet_horizon_time[3] = seconds.rem_euclid(4096.0) as f32;
		}
	}
	pub(crate) fn set_surface_rain_intensity(&mut self, intensity: f32) {
		if intensity.is_finite() {
			self.wet_zenith_rain[3] = intensity.clamp(0., 1.);
		}
	}

	pub fn set_fog(&mut self, fog: Option<Fog>) -> Result<(), String> {
		let Some(fog) = fog else {
			self.fog = GpuFog::default();
			return Ok(());
		};
		if !fog
			.color_linear
			.iter()
			.all(|value| (0.0..=1.0).contains(value))
			|| !(0.0..=1.0).contains(&fog.density)
			|| !(0.0..=1.0).contains(&fog.height_falloff)
			|| !fog.base_height.is_finite()
			|| !fog.start_distance.is_finite()
			|| fog.start_distance < 0.0
		{
			return Err("Invalid world-space fog parameters".into());
		}
		self.fog.color_density = [
			fog.color_linear[0],
			fog.color_linear[1],
			fog.color_linear[2],
			fog.density,
		];
		self.fog.settings = [fog.base_height, fog.height_falloff, fog.start_distance, 0.0];
		Ok(())
	}

	pub(crate) fn set_fog_camera(&mut self, camera: &CameraUniform) {
		let matrix = Mat4::from_cols_array(&camera.view_projection);
		if let Some((origin, forward)) = fog_camera(matrix) {
			self.fog.camera_origin = origin.extend(0.0).to_array();
			self.fog.camera_forward = forward.extend(0.0).to_array();
		} else {
			// A draw with a degenerate camera has no meaningful fog ray.
			self.fog.color_density[3] = 0.0;
		}
	}

	pub fn from_lights(lights: &[Light]) -> Result<Self, String> {
		if lights.len() > Self::MAX_LIGHTS {
			return Err(format!("at most {} lights are supported", Self::MAX_LIGHTS));
		}
		let mut uniform = Self {
			ambient_count: [0.25, 0.25, 0.25, lights.len() as f32],
			lights: [GpuLight::default(); Self::MAX_LIGHTS],
			fog: GpuFog::default(),
			wet_horizon_time: [0.25, 0.25, 0.25, 0.0],
			wet_zenith_rain: [0.25, 0.25, 0.25, 0.0],
			features: [0; 4],
			volume_tint_density: [0.0; 4],
			volume_falloff_base_start_end: [0.0; 4],
			volume_broad_radiance: [0.0; 4],
			restoration_spheres: [GpuRestorationSphere::default(); Self::MAX_RESTORATION_SPHERES],
			reflections: ReflectionUniform::default(),
			material_effects: [[[0; 4]; 17]; Self::MAX_MATERIAL_EFFECTS],
		};
		for (index, light) in lights.iter().enumerate() {
			let (color, intensity) = match *light {
				Light::Directional {
					color, intensity, ..
				}
				| Light::Point {
					color, intensity, ..
				}
				| Light::Spot {
					color, intensity, ..
				} => (color, intensity),
			};
			if color.iter().any(|v| !v.is_finite() || *v < 0.0)
				|| !intensity.is_finite()
				|| intensity < 0.0
				|| color.iter().any(|v| !(*v * intensity).is_finite())
			{
				return Err(format!(
					"light {index} requires finite nonnegative color and intensity"
				));
			}
			let gpu = match *light {
				Light::Directional { direction, .. } => {
					let direction = Vec3::from_array(direction);
					let Some(direction) = direction.try_normalize() else {
						return Err(format!("light {index} requires a finite nonzero direction"));
					};
					let direction = direction.to_array();
					GpuLight {
						position_kind: [0.0; 4],
						direction_range: [direction[0], direction[1], direction[2], 0.0],
						color_intensity: [color[0], color[1], color[2], intensity],
						cone_cosines: [0.0; 4],
					}
				}
				Light::Point {
					position, range, ..
				} => {
					if position.iter().any(|v| !v.is_finite()) || !range.is_finite() || range <= 0.0
					{
						return Err(format!(
							"light {index} requires a finite position and positive range"
						));
					}
					GpuLight {
						position_kind: [position[0], position[1], position[2], 1.0],
						direction_range: [0.0, 0.0, 0.0, range],
						color_intensity: [color[0], color[1], color[2], intensity],
						cone_cosines: [0.0; 4],
					}
				}
				Light::Spot {
					position,
					direction,
					range,
					inner_half_angle,
					outer_half_angle,
					..
				} => {
					if !position.iter().all(|value| value.is_finite())
						|| !range.is_finite()
						|| range <= 0.0
					{
						return Err(format!(
							"light {index} requires a finite position and positive range"
						));
					}
					let cone = SpotCone::new(direction, inner_half_angle, outer_half_angle)
						.map_err(|error| format!("light {index}: {error}"))?;
					let [x, y, z] = cone.direction().to_array();
					let [outer, inner] = cone.cosine_limits();
					GpuLight {
						position_kind: [position[0], position[1], position[2], 2.0],
						direction_range: [x, y, z, range],
						color_intensity: [color[0], color[1], color[2], intensity],
						cone_cosines: [outer, inner, 0.0, 0.0],
					}
				}
			};
			uniform.lights[index] = gpu;
		}
		Ok(uniform)
	}

	pub(crate) fn prepare_local_shadow(
		lights: &[Light],
		selected: Option<usize>,
	) -> Result<Option<LocalShadowViews>, String> {
		let Some(index) = selected else {
			return Ok(None);
		};
		let mut shadow_lights = [None; Self::MAX_LIGHTS];
		let entry = shadow_lights
			.get_mut(index)
			.ok_or("Local shadow selection exceeds renderer light limits")?;
		*entry = match *lights
			.get(index)
			.ok_or("Local shadow selection is outside the active lights")?
		{
			Light::Directional { .. } => None,
			Light::Point {
				position, range, ..
			} => Some(ShadowLight::Point { position, range }),
			Light::Spot {
				position,
				direction,
				range,
				inner_half_angle,
				outer_half_angle,
				..
			} => {
				let cone = SpotCone::new(direction, inner_half_angle, outer_half_angle)?;
				Some(ShadowLight::Spot {
					position,
					range,
					cone,
				})
			}
		};
		LocalShadowViews::selected(selected, &shadow_lights).map_err(str::to_owned)
	}

	pub(crate) fn shadow_light(&self) -> Option<(usize, Vec3)> {
		self.lights[..self.light_count()]
			.iter()
			.enumerate()
			.filter(|(_, light)| light.position_kind[3] == 0.0 && light.color_intensity[3] > 0.0)
			.filter_map(|(index, light)| {
				let strength = Vec3::from_slice(&light.color_intensity[..3]).max_element()
					* light.color_intensity[3];
				(strength > 0.0).then_some((index, light, strength))
			})
			.max_by(|(_, _, a), (_, _, b)| a.total_cmp(b))
			.map(|(index, light, _)| (index, Vec3::from_slice(&light.direction_range[..3])))
	}

	/// Approximate scene light entering a narrow aperture directed from eye toward target.
	pub(crate) fn aperture_light(&self, eye: [f32; 3], target: [f32; 3]) -> [f32; 3] {
		let eye = Vec3::from_array(eye);
		let Some(forward) = (Vec3::from_array(target) - eye).try_normalize() else {
			return [0.0; 3];
		};
		let ambient = Vec3::from_slice(&self.ambient_count[..3]);
		let mut incoming = ambient * 0.10;
		for light in &self.lights[..self.light_count()] {
			let (direction, falloff) = if light.position_kind[3] == 0.0 {
				// Keep the broad outdoor light near the scene's ambient level.
				// This estimate does not sample the directional shadow map.
				(
					-Vec3::from_slice(&light.direction_range[..3]),
					ambient.max_element() * 0.08,
				)
			} else {
				let offset = Vec3::from_slice(&light.position_kind[..3]) - eye;
				let distance = offset.length();
				let range = light.direction_range[3];
				let mut falloff = (1.0 - distance / range).max(0.0).powi(2);
				let direction = offset.try_normalize().unwrap_or(forward);
				if light.position_kind[3] > 1.5 {
					let alignment = Vec3::from_slice(&light.direction_range[..3]).dot(-direction);
					let [outer, inner, ..] = light.cone_cosines;
					falloff *= cone_falloff(alignment, outer, inner);
				}
				(direction, falloff)
			};
			// A source behind the aperture contributes much less than one in front.
			let aperture = 0.18 + 0.82 * forward.dot(direction).clamp(0.0, 1.0);
			let radiance = Vec3::from_slice(&light.color_intensity[..3]) * light.color_intensity[3];
			incoming += radiance * (falloff * aperture);
		}
		// Compress the sum of the incoming light into a bounded display gain.
		incoming
			.min(Vec3::splat(64.0))
			.map(|channel| channel / (0.9 + channel))
			.to_array()
	}

	pub fn light_count(&self) -> usize {
		self.ambient_count[3] as usize
	}
}

fn cone_falloff(alignment: f32, outer: f32, inner: f32) -> f32 {
	let span = inner - outer;
	if span <= 1e-7 {
		return if alignment >= outer { 1.0 } else { 0.0 };
	}
	let t = ((alignment - outer) / span).clamp(0.0, 1.0);
	t * t * (3.0 - 2.0 * t)
}

impl Default for LightingUniform {
	fn default() -> Self {
		Self::from_lights(&[Light::Directional {
			direction: [0.4, -0.8, -0.6],
			color: [1.0; 3],
			intensity: 0.75,
		}])
		.expect("constant default lighting is valid")
	}
}

fn fog_camera(matrix: Mat4) -> Option<(Vec3, Vec3)> {
	let determinant = matrix.determinant();
	if !determinant.is_finite() || determinant == 0.0 {
		return None;
	}
	let inverse = matrix.inverse();
	let perspective = matrix.transpose().w_axis.truncate().length_squared() > f32::EPSILON;
	if perspective {
		// Projecting the eye gives X=Y=W=0, with only clip Z remaining.
		let eye = inverse.z_axis;
		let origin = eye.truncate() / eye.w;
		return origin.is_finite().then_some((origin, Vec3::ZERO));
	}
	// Orthographic rays are parallel and start on the near plane.
	let center = inverse.w_axis;
	let origin = center.truncate() / center.w;
	let forward = inverse.z_axis.truncate().try_normalize()?;
	origin.is_finite().then_some((origin, forward))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn restoration_spheres_validate_atomically_and_survive_light_replacement() {
		let sphere = RestorationSphere {
			center: [0.0, 1.0, 2.0],
			radius: 3.0,
			feather: 0.5,
			weight: 0.75,
		};
		let mut lighting = LightingUniform::default();
		lighting.set_restoration_spheres(&[sphere; 8]).unwrap();
		let previous = lighting.restoration_spheres;
		assert_eq!(previous[7].center_radius, [0.0, 1.0, 2.0, 3.0]);
		assert_eq!(previous[7].feather_weight, [0.5, 0.75, 0.0, 0.0]);
		assert!(lighting.set_restoration_spheres(&[sphere; 9]).is_err());
		for invalid in [
			RestorationSphere { radius: 0.0, ..sphere },
			RestorationSphere { radius: f32::INFINITY, ..sphere },
			RestorationSphere { center: [f32::NAN; 3], ..sphere },
			RestorationSphere { feather: -0.1, ..sphere },
			RestorationSphere { feather: 3.1, ..sphere },
			RestorationSphere { weight: -0.1, ..sphere },
			RestorationSphere { weight: 1.1, ..sphere },
		] {
			assert!(lighting.set_restoration_spheres(&[sphere, invalid]).is_err());
		}
		let mut replacement = LightingUniform::default();
		replacement.retain_environment(&lighting);
		assert_eq!(replacement.features[1], 8);
		assert_eq!(replacement.restoration_spheres, previous);
		replacement.set_restoration_spheres(&[]).unwrap();
		assert_eq!(replacement.features[1], 0);
		assert_eq!(replacement.restoration_spheres, [GpuRestorationSphere::default(); 8]);
		assert!(replacement.same_meter_lighting(&lighting));
	}

	#[test]
	fn aperture_light_fades_with_distance_and_facing() {
		let mut scene = LightingUniform::from_lights(&[Light::Point {
			position: [0.0, 0.0, 0.0],
			color: [1.0, 0.65, 0.3],
			intensity: 3.0,
			range: 8.0,
		}])
		.unwrap();
		scene.set_ambient([0.0; 3]).unwrap();

		let near = scene.aperture_light([0.0, 0.0, 1.0], [0.0; 3]);
		let far = scene.aperture_light([0.0, 0.0, 6.0], [0.0; 3]);
		let back = scene.aperture_light([0.0, 0.0, 1.0], [0.0, 0.0, 2.0]);
		assert!(near[0] > 0.6 && near[0] > near[1] && near[1] > near[2]);
		assert!(near[0] > back[0] && back[0] > far[0]);
		assert_eq!(scene.aperture_light([0.0, 0.0, 9.0], [0.0; 3]), [0.0; 3]);
	}

	#[test]
	fn aperture_light_has_no_self_illumination() {
		let mut scene = LightingUniform::from_lights(&[]).unwrap();
		scene.set_ambient([0.0; 3]).unwrap();
		assert_eq!(scene.aperture_light([0.0; 3], [0.0, 0.0, -1.0]), [0.0; 3]);
		scene.set_ambient([0.3; 3]).unwrap();
		assert!(scene.aperture_light([0.0; 3], [0.0, 0.0, -1.0])[0] < 0.05);
	}

	#[test]
	fn wet_surface_clock_and_sky_survive_light_changes_and_pause() {
		let mut uniform = LightingUniform::from_lights(&[]).unwrap();
		assert_eq!(uniform.wet_horizon_time[3], 0.);
		assert_eq!(uniform.wet_zenith_rain[3], 0.);
		uniform.set_surface_time_seconds(2.75);
		uniform.set_surface_rain_intensity(0.8);
		uniform.set_surface_sky(Some(crate::vulkan::SkyGradient {
			horizon: [0.4, 0.3, 0.2],
			zenith: [0.2, 0.3, 0.5],
			yaw_degrees: 0.,
			exposure_ev: -1.,
		}));
		let mut replacement = LightingUniform::default();
		replacement.retain_environment(&uniform);
		assert_eq!(replacement.wet_horizon_time, [0.2, 0.15, 0.1, 2.75]);
		assert_eq!(replacement.wet_zenith_rain, [0.1, 0.15, 0.25, 0.8]);
		replacement.set_surface_time_seconds(f64::NAN);
		replacement.set_surface_rain_intensity(0.);
		assert_eq!(replacement.wet_horizon_time[3], 2.75);
		assert_eq!(replacement.wet_zenith_rain[3], 0.);
	}

	#[test]
	fn fog_camera_distinguishes_perspective_and_parallel_rays() {
		let eye = [42.0, 7.0, 35.0];
		let target = [40.0, 6.0, 12.0];
		let up = [0.0, 1.0, 0.0];
		let expected = Vec3::from_array(eye);
		let toward = (Vec3::from_array(target) - expected).normalize();
		let perspective = CameraUniform::perspective(eye, target, up, 1.0, 1.6, 0.1, 500.0);
		let (origin, forward) =
			fog_camera(Mat4::from_cols_array(&perspective.view_projection)).unwrap();
		assert!(origin.abs_diff_eq(expected, 0.001));
		assert_eq!(forward, Vec3::ZERO);
		let orthographic = CameraUniform::orthographic(eye, target, up, 10.0, 1.6, 0.1, 500.0);
		let (origin, forward) =
			fog_camera(Mat4::from_cols_array(&orthographic.view_projection)).unwrap();
		assert!(origin.abs_diff_eq(expected + toward * 0.1, 0.001));
		assert!(forward.abs_diff_eq(toward, 0.001));
	}
}
