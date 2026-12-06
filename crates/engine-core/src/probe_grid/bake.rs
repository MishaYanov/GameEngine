//! Bounded CPU bake of isotropic diffuse light from a prepared static scene.

mod geometry;

use glam::DVec3;

use self::geometry::{BakeGeometry, BakeRay, Hit, RayBudget};
use super::{PROBE_BAKE_DIRECTIONS, ProbeBakeHasher, ProbeGrid, ProbeGridLayout};

pub const MAX_PROBE_BAKE_TRIANGLES: usize = 131_072;
pub const MAX_PROBE_BAKE_LIGHTS: usize = 16;
const MAX_LIGHT_INTENSITY: f32 = 1_000_000.0;
const GOLDEN_ANGLE: f64 = 2.399_963_229_728_653;

/// World-space triangle of a static opaque surface, with linear diffuse albedo.
#[derive(Debug, Clone, Copy)]
pub struct ProbeBakeTriangle {
	pub vertices: [[f32; 3]; 3],
	pub albedo: [f32; 3],
}

#[derive(Debug, Clone, Copy)]
pub enum ProbeBakeLightKind {
	Directional {
		direction: [f32; 3],
	},
	Point {
		position: [f32; 3],
		range: f32,
	},
	Spot {
		position: [f32; 3],
		direction: [f32; 3],
		range: f32,
		inner_angle_degrees: f32,
		outer_angle_degrees: f32,
	},
}

#[derive(Debug, Clone, Copy)]
pub struct ProbeBakeLight {
	pub kind: ProbeBakeLightKind,
	pub color: [f32; 3],
	pub intensity: f32,
}

/// Geometry and lights in canonical order chosen by the scene adapter.
///
/// Dynamic, transparent and masked geometry belongs outside this prepared input.
/// The same preparation policy must be used on bake and when checking freshness.
pub struct ProbeBakeScene<'a> {
	pub triangles: &'a [ProbeBakeTriangle],
	pub lights: &'a [ProbeBakeLight],
	pub escape_irradiance: [f32; 3],
}

/// Fingerprint the exact prepared inputs without building a tree or tracing rays.
pub fn probe_bake_fingerprint(
	layout: ProbeGridLayout,
	scene: &ProbeBakeScene<'_>,
	mut cancelled: impl FnMut() -> bool,
) -> Result<[u8; 32], String> {
	check_cancelled(&mut cancelled)?;
	if scene.triangles.len() > MAX_PROBE_BAKE_TRIANGLES {
		return Err(format!(
			"Probe bake supports at most {MAX_PROBE_BAKE_TRIANGLES} triangles"
		));
	}
	if scene.lights.len() > MAX_PROBE_BAKE_LIGHTS {
		return Err(format!(
			"Probe bake supports at most {MAX_PROBE_BAKE_LIGHTS} lights"
		));
	}
	if !scene
		.escape_irradiance
		.iter()
		.all(|&value| (0.0..=MAX_LIGHT_INTENSITY).contains(&value))
	{
		return Err("Probe bake escape irradiance must be finite and nonnegative".into());
	}

	let mut hasher = ProbeBakeHasher::new(layout);
	hasher.append("algorithm", b"fibonacci-sphere-single-diffuse-bounce-v1");
	hasher.append(
		"escape-irradiance",
		float_bytes(scene.escape_irradiance).as_flattened(),
	);
	for (index, face) in scene.triangles.iter().enumerate() {
		if index % 256 == 0 {
			check_cancelled(&mut cancelled)?;
		}
		if !face
			.vertices
			.iter()
			.flatten()
			.all(|value| value.is_finite())
			|| !linear_color(face.albedo)
		{
			return Err(
				"Probe bake requires finite triangle positions and linear diffuse albedo".into(),
			);
		}
		let [a, b, c] = face.vertices;
		let [r, g, b_channel] = face.albedo;
		hasher.append(
			"triangle",
			float_bytes([
				a[0], a[1], a[2], b[0], b[1], b[2], c[0], c[1], c[2], r, g, b_channel,
			])
			.as_flattened(),
		);
	}
	for light in scene.lights {
		light.hash_validated(&mut hasher)?;
	}
	check_cancelled(&mut cancelled)?;
	Ok(hasher.finish())
}

/// Bake a fixed sequence of 64 rays per probe and at most one diffuse bounce.
pub fn bake_probe_grid(
	layout: ProbeGridLayout,
	scene: &ProbeBakeScene<'_>,
	mut cancelled: impl FnMut() -> bool,
) -> Result<ProbeGrid, String> {
	let fingerprint = probe_bake_fingerprint(layout, scene, &mut cancelled)?;
	let geometry = BakeGeometry::new(scene.triangles, &mut cancelled)?;
	let lights: Vec<_> = scene.lights.iter().map(PreparedLight::new).collect();
	let escape = vector(scene.escape_irradiance);
	let directions = bake_directions();
	let mut irradiance = Vec::with_capacity(layout.sample_count());
	let mut budget = RayBudget::new(&mut cancelled);
	let [nx, ny, nz] = layout.dimensions();
	for z in 0..nz {
		for y in 0..ny {
			for x in 0..nx {
				budget.check_cancelled()?;
				let origin = vector(
					layout
						.position([x, y, z])
						.ok_or("Invalid probe sample position")?,
				);
				let mut sum = DVec3::ZERO;
				for direction in directions {
					let ray = BakeRay::new(origin, direction, f64::INFINITY);
					sum += match geometry.trace(ray, None, &mut budget)? {
						Some(hit) => diffuse_bounce(&geometry, ray, hit, &lights, &mut budget)?,
						None => escape,
					};
				}
				let sample = (sum / PROBE_BAKE_DIRECTIONS as f64).as_vec3()
					.min(glam::Vec3::splat(super::MAX_PROBE_IRRADIANCE));
				irradiance.push(sample.to_array());
			}
		}
	}
	budget.check_cancelled()?;
	ProbeGrid::new(layout, fingerprint, irradiance)
}

impl ProbeBakeLight {
	fn hash_validated(&self, hash: &mut ProbeBakeHasher) -> Result<(), String> {
		if !linear_color(self.color) || !(0.0..=MAX_LIGHT_INTENSITY).contains(&self.intensity) {
			return Err("Probe bake needs finite linear light color and bounded intensity".into());
		}
		match self.kind {
			ProbeBakeLightKind::Directional { direction } => {
				validate_direction(direction)?;
				hash.append("directional", float_bytes(direction).as_flattened());
			}
			ProbeBakeLightKind::Point { position, range } => {
				validate_local_light(position, range)?;
				hash.append(
					"point",
					float_bytes([position[0], position[1], position[2], range]).as_flattened(),
				);
			}
			ProbeBakeLightKind::Spot {
				position,
				direction,
				range,
				inner_angle_degrees,
				outer_angle_degrees,
			} => {
				validate_local_light(position, range)?;
				validate_direction(direction)?;
				if !((0.0..90.0).contains(&outer_angle_degrees)
					&& outer_angle_degrees > 0.0
					&& (0.0..=outer_angle_degrees).contains(&inner_angle_degrees))
				{
					return Err("Probe bake needs a valid Spot light cone".into());
				}
				hash.append(
					"spot",
					float_bytes([
						position[0],
						position[1],
						position[2],
						direction[0],
						direction[1],
						direction[2],
						range,
						inner_angle_degrees,
						outer_angle_degrees,
					])
					.as_flattened(),
				);
			}
		}
		let [r, g, b] = self.color;
		hash.append(
			"color-intensity",
			float_bytes([r, g, b, self.intensity]).as_flattened(),
		);
		Ok(())
	}
}

struct PreparedLight {
	kind: PreparedLightKind,
	color_intensity: DVec3,
}

enum PreparedLightKind {
	Directional {
		to_light: DVec3,
	},
	Local {
		position: DVec3,
		range: f64,
		cone: Option<SpotCone>,
	},
}

struct SpotCone {
	direction: DVec3,
	inner_cosine: f64,
	outer_cosine: f64,
}

impl PreparedLight {
	fn new(light: &ProbeBakeLight) -> Self {
		let kind = match light.kind {
			ProbeBakeLightKind::Directional { direction } => PreparedLightKind::Directional {
				to_light: -vector(direction).normalize(),
			},
			ProbeBakeLightKind::Point { position, range } => PreparedLightKind::Local {
				position: vector(position),
				range: f64::from(range),
				cone: None,
			},
			ProbeBakeLightKind::Spot {
				position,
				direction,
				range,
				inner_angle_degrees,
				outer_angle_degrees,
			} => PreparedLightKind::Local {
				position: vector(position),
				range: f64::from(range),
				cone: Some(SpotCone {
					direction: vector(direction).normalize(),
					inner_cosine: f64::from(inner_angle_degrees).to_radians().cos(),
					outer_cosine: f64::from(outer_angle_degrees).to_radians().cos(),
				}),
			},
		};
		Self {
			kind,
			color_intensity: vector(light.color) * f64::from(light.intensity),
		}
	}

	fn sample(&self, point: DVec3) -> Option<(BakeRay, DVec3)> {
		match &self.kind {
			PreparedLightKind::Directional { to_light } => Some((
				BakeRay::new(point, *to_light, f64::INFINITY),
				self.color_intensity,
			)),
			PreparedLightKind::Local {
				position,
				range,
				cone,
			} => {
				let delta = *position - point;
				let distance = delta.length();
				if distance == 0.0 || distance >= *range {
					return None;
				}
				let to_light = delta / distance;
				let falloff = (1.0 - distance / range).powi(2);
				let angular = cone.as_ref().map_or(1.0, |cone| cone.weight(-to_light));
				(angular > 0.0).then(|| {
					(
						BakeRay::new(point, to_light, distance),
						self.color_intensity * falloff * angular,
					)
				})
			}
		}
	}
}

impl SpotCone {
	fn weight(&self, from_light: DVec3) -> f64 {
		let cosine = self.direction.dot(from_light);
		if cosine >= self.inner_cosine {
			1.0
		} else if cosine <= self.outer_cosine {
			0.0
		} else {
			let t = (cosine - self.outer_cosine) / (self.inner_cosine - self.outer_cosine);
			t * t * (3.0 - 2.0 * t)
		}
	}
}

fn diffuse_bounce(
	geometry: &BakeGeometry,
	ray: BakeRay,
	hit: Hit,
	lights: &[PreparedLight],
	budget: &mut RayBudget<'_>,
) -> Result<DVec3, String> {
	let point = ray.origin + hit.distance * ray.direction;
	let normal = if hit.normal.dot(ray.direction) > 0.0 {
		-hit.normal
	} else {
		hit.normal
	};
	let mut incoming = DVec3::ZERO;
	for light in lights {
		if light.color_intensity == DVec3::ZERO {
			continue;
		}
		let Some((shadow_ray, intensity)) = light.sample(point) else {
			continue;
		};
		let cosine = normal.dot(shadow_ray.direction).max(0.0);
		if cosine > 0.0 && !geometry.occluded(shadow_ray, hit.triangle, budget)? {
			incoming += intensity * cosine;
		}
	}
	Ok(incoming * hit.albedo / std::f64::consts::PI)
}

fn bake_directions() -> [DVec3; PROBE_BAKE_DIRECTIONS] {
	std::array::from_fn(|index| {
		let y = 1.0 - 2.0 * (index as f64 + 0.5) / PROBE_BAKE_DIRECTIONS as f64;
		let radius = (1.0 - y * y).sqrt();
		let (sin, cos) = (index as f64 * GOLDEN_ANGLE).sin_cos();
		DVec3::new(radius * cos, y, radius * sin)
	})
}

fn check_cancelled(cancelled: &mut impl FnMut() -> bool) -> Result<(), String> {
	if cancelled() {
		Err("Probe bake canceled".into())
	} else {
		Ok(())
	}
}

fn validate_direction(direction: [f32; 3]) -> Result<(), String> {
	let direction = vector(direction);
	if !direction.is_finite() || direction.length_squared() == 0.0 {
		return Err("Probe bake needs a finite nonzero light direction".into());
	}
	Ok(())
}

fn validate_local_light(position: [f32; 3], range: f32) -> Result<(), String> {
	if !position.iter().all(|value| value.is_finite()) || !range.is_finite() || range <= 0.0 {
		return Err("Probe bake needs finite local light positions and positive ranges".into());
	}
	Ok(())
}

fn linear_color(color: [f32; 3]) -> bool {
	color.iter().all(|value| (0.0..=1.0).contains(value))
}

fn vector(values: [f32; 3]) -> DVec3 {
	DVec3::from_array(values.map(f64::from))
}

fn float_bytes<const N: usize>(values: [f32; N]) -> [[u8; 4]; N] {
	values.map(|value| super::canonical_zero(value).to_le_bytes())
}

#[cfg(test)]
mod tests {
	use super::*;

	fn layout() -> ProbeGridLayout {
		ProbeGridLayout::new([0.0, 1.0, 0.0], [0.2, 2.0, 0.2], [2; 3]).unwrap()
	}

	fn plane(height: f32, albedo: [f32; 3]) -> [ProbeBakeTriangle; 2] {
		let [a, b, c, d] = [
			[-1000.0, height, -1000.0],
			[-1000.0, height, 1000.0],
			[1000.0, height, 1000.0],
			[1000.0, height, -1000.0],
		];
		[
			ProbeBakeTriangle {
				vertices: [a, b, c],
				albedo,
			},
			ProbeBakeTriangle {
				vertices: [a, c, d],
				albedo,
			},
		]
	}

	fn sun() -> [ProbeBakeLight; 1] {
		[ProbeBakeLight {
			kind: ProbeBakeLightKind::Directional {
				direction: [0.0, -1.0, 0.0],
			},
			color: [1.0; 3],
			intensity: std::f32::consts::PI,
		}]
	}

	#[test]
	fn empty_scene_contributes_only_escape_light() {
		let escape = [0.2, 0.3, 0.4];
		let scene = ProbeBakeScene {
			triangles: &[],
			lights: &sun(),
			escape_irradiance: escape,
		};
		let baked = bake_probe_grid(layout(), &scene, || false).unwrap();
		assert_eq!(baked.irradiance(), &[escape; 8]);
		assert_eq!(
			baked.source_fingerprint(),
			probe_bake_fingerprint(layout(), &scene, || false).unwrap()
		);
	}

	#[test]
	fn diffuse_bounce_tints_light_and_respects_opaque_blockers() {
		let floor = plane(0.0, [1.0, 0.25, 0.0]);
		let lights = sun();
		let scene = ProbeBakeScene {
			triangles: &floor,
			lights: &lights,
			escape_irradiance: [0.0; 3],
		};
		let lit = bake_probe_grid(layout(), &scene, || false).unwrap();
		for pixel in lit.irradiance() {
			assert!((pixel[0] - 0.5).abs() < 1.0e-6);
			assert!((pixel[1] - 0.125).abs() < 1.0e-6);
			assert_eq!(pixel[2], 0.0);
		}
		assert_eq!(bake_probe_grid(layout(), &scene, || false).unwrap(), lit);

		let closed = [floor, plane(4.0, [0.0; 3])].concat();
		let blocked_scene = ProbeBakeScene {
			triangles: &closed,
			..scene
		};
		let blocked = bake_probe_grid(layout(), &blocked_scene, || false).unwrap();
		assert_eq!(blocked.irradiance(), &[[0.0; 3]; 8]);
		assert_ne!(blocked.source_fingerprint(), lit.source_fingerprint());
	}

	#[test]
	fn point_and_spot_lights_respect_range_and_cone() {
		let point = ProbeBakeLight {
			kind: ProbeBakeLightKind::Point {
				position: [0.0, 2.0, 0.0],
				range: 4.0,
			},
			color: [1.0; 3],
			intensity: 1.0,
		};
		let prepared = PreparedLight::new(&point);
		assert_eq!(prepared.sample(DVec3::ZERO).unwrap().1, DVec3::splat(0.25));
		assert!(prepared.sample(DVec3::new(0.0, -2.0, 0.0)).is_none());

		let spot = ProbeBakeLight {
			kind: ProbeBakeLightKind::Spot {
				position: [0.0, 2.0, 0.0],
				direction: [0.0, -1.0, 0.0],
				range: 4.0,
				inner_angle_degrees: 15.0,
				outer_angle_degrees: 25.0,
			},
			..point
		};
		let prepared = PreparedLight::new(&spot);
		assert_eq!(prepared.sample(DVec3::ZERO).unwrap().1, DVec3::splat(0.25));
		assert!(prepared.sample(DVec3::new(2.0, 0.0, 0.0)).is_none());
		let between = DVec3::new(0.5, 0.628, 0.0);
		let spot_strength = prepared.sample(between).unwrap().1.x;
		let point_strength = PreparedLight::new(&point).sample(between).unwrap().1.x;
		assert!(spot_strength > 0.0 && spot_strength < point_strength);
	}

	#[test]
	fn rejects_invalid_inputs_and_can_cancel_after_validation() {
		let scene = ProbeBakeScene {
			triangles: &[],
			lights: &[],
			escape_irradiance: [0.0; 3],
		};
		let mut calls = 0;
		let cancel = bake_probe_grid(layout(), &scene, || {
			calls += 1;
			calls == 8
		});
		assert!(matches!(cancel, Err(error) if error.contains("canceled")));
		let invalid = ProbeBakeScene {
			escape_irradiance: [f32::INFINITY; 3],
			..scene
		};
		assert!(probe_bake_fingerprint(layout(), &invalid, || false).is_err());
		let excess = [sun()[0]; MAX_PROBE_BAKE_LIGHTS + 1];
		let invalid = ProbeBakeScene {
			lights: &excess,
			..scene
		};
		assert!(probe_bake_fingerprint(layout(), &invalid, || false).is_err());
		let invalid_geometry = plane(0.0, [1.001; 3]);
		let invalid = ProbeBakeScene {
			triangles: &invalid_geometry,
			..scene
		};
		assert!(probe_bake_fingerprint(layout(), &invalid, || false).is_err());
	}

	#[test]
	fn digest_changes_with_material_light_and_escape_inputs() {
		let floor = plane(0.0, [0.9; 3]);
		let sun = sun();
		let scene = ProbeBakeScene {
			triangles: &floor,
			lights: &sun,
			escape_irradiance: [0.1; 3],
		};
		let digest = |source: &ProbeBakeScene<'_>| {
			probe_bake_fingerprint(layout(), source, || false).unwrap()
		};
		let baseline = digest(&scene);

		let recolored_floor = plane(0.0, [0.91; 3]);
		assert_ne!(
			digest(&ProbeBakeScene {
				triangles: &recolored_floor,
				..scene
			}),
			baseline
		);
		let stronger_sun = [ProbeBakeLight {
			intensity: 4.0,
			..sun[0]
		}];
		assert_ne!(
			digest(&ProbeBakeScene {
				lights: &stronger_sun,
				..scene
			}),
			baseline
		);
		assert_ne!(
			digest(&ProbeBakeScene {
				escape_irradiance: [0.11; 3],
				..scene
			}),
			baseline
		);
	}
}
