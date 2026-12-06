use std::{collections::HashSet, sync::Arc};

use renderer::vulkan::EditorPickGeometry;

use super::*;

#[derive(Debug, Clone, Copy)]
pub struct Ray {
	pub origin: Vec3,
	pub direction: Vec3,
	pub max_distance: f32,
}
impl Ray {
	pub fn plane(self, origin: Vec3, normal: Vec3) -> Option<Vec3> {
		if !self.origin.is_finite()
			|| !self.direction.is_finite()
			|| !self.max_distance.is_finite()
			|| self.max_distance < 0.0
			|| !origin.is_finite()
			|| !normal.is_finite()
		{
			return None;
		}
		let denominator = self.direction.dot(normal);
		if !denominator.is_finite() || denominator.abs() < EPSILON {
			return None;
		}
		let distance = (origin - self.origin).dot(normal) / denominator;
		if !distance.is_finite() || distance < 0.0 || distance > self.max_distance {
			return None;
		}
		Some(self.origin + self.direction * distance)
	}
}

#[derive(Clone)]
pub struct PickTarget {
	pub key: String,
	pub bounds: Bounds3,
	/// Locked meshes remain available to surface snapping and placement.
	pub pickable: bool,
	surface: Option<PickSurface>,
}

#[derive(Clone)]
struct PickSurface {
	world_from_local: Mat4,
	local_from_world: Mat4,
	parts: Arc<[Arc<EditorPickGeometry>]>,
}

impl PickTarget {
	pub fn new(key: String, bounds: Bounds3) -> Self {
		Self {
			key,
			bounds,
			pickable: true,
			surface: None,
		}
	}

	pub fn with_surface(
		mut self,
		world_from_local: Mat4,
		local_from_world: Mat4,
		parts: Arc<[Arc<EditorPickGeometry>]>,
	) -> Self {
		self.surface = Some(PickSurface {
			world_from_local,
			local_from_world,
			parts,
		});
		self
	}

	pub(crate) fn projected_triangles(&self) -> Option<impl Iterator<Item = [Vec3; 3]> + '_> {
		let surface = self.surface.as_ref()?;
		Some(surface.parts.iter().flat_map(|part| part.editor_triangles()).map(|face| {
			face.map(|point| surface.world_from_local.transform_point3(point))
		}))
	}

	pub(crate) fn minimum_support(&self, origin: Vec3, normal: Vec3) -> f64 {
		let normal = normal.as_dvec3();
		let origin = origin.as_dvec3();
		if let Some(surface) = &self.surface {
			let world = surface.world_from_local.as_dmat4();
			let direction = (world.transpose() * normal.extend(0.0)).truncate();
			if let Some(projection) = surface
				.parts
				.iter()
				.filter_map(|part| part.minimum_projection(direction))
				.reduce(f64::min)
			{
				return projection + (world.w_axis.truncate() - origin).dot(normal);
			}
		}
		// Animated meshes and meshes outside the CPU picking budget still have bounds.
		let corner = glam::DVec3::select(
			normal.cmpge(glam::DVec3::ZERO),
			Vec3::from_array(self.bounds.min()).as_dvec3(),
			Vec3::from_array(self.bounds.max()).as_dvec3(),
		);
		(corner - origin).dot(normal)
	}

	fn bounds_distance(&self, ray: Ray) -> Option<f32> {
		self.bounds
			.ray_distance(ray.origin, ray.direction, ray.max_distance)
	}

	pub(crate) fn surface_distance(&self, ray: Ray) -> Option<f32> {
		let entry = self.bounds_distance(ray)?;
		let Some(surface) = &self.surface else {
			return Some(entry);
		};
		let origin = surface.local_from_world.transform_point3(ray.origin);
		let direction = surface.local_from_world.transform_vector3(ray.direction);
		let mut closest = None;
		let mut limit = ray.max_distance;
		for part in surface.parts.iter() {
			if let Some(distance) = part.ray_distance(origin, direction, limit) {
				closest = Some(distance);
				limit = distance;
			}
		}
		closest
	}
}

/// Hit the nearest real triangle, facing its geometric normal toward the ray origin.
pub fn pick_contact(
	ray: Ray,
	targets: &[PickTarget],
	excluded: &HashSet<String>,
) -> Option<(Vec3, Vec3)> {
	pick_named_contact(ray, targets, |target| !excluded.contains(&target.key))
		.map(|(_, position, normal)| (position, normal))
}

pub(crate) fn pick_named_contact(
	mut ray: Ray,
	targets: &[PickTarget],
	include: impl Fn(&PickTarget) -> bool,
) -> Option<(&str, Vec3, Vec3)> {
	let mut closest = None;
	for target in targets {
		let Some(surface) = &target.surface else {
			continue;
		};
		if !include(target) || target.bounds_distance(ray).is_none() {
			continue;
		}
		let origin = surface.local_from_world.transform_point3(ray.origin);
		let direction = surface.local_from_world.transform_vector3(ray.direction);
		for part in surface.parts.iter() {
			let Some((distance, local_normal)) =
				part.ray_surface(origin, direction, ray.max_distance)
			else {
				continue;
			};
			if closest.is_some() && distance >= ray.max_distance {
				continue;
			}
			let Some(normal) = surface
				.local_from_world
				.transpose()
				.transform_vector3(local_normal)
				.try_normalize()
			else {
				continue;
			};
			let normal = if normal.dot(ray.direction) > 0.0 {
				-normal
			} else {
				normal
			};
			ray.max_distance = distance;
			closest = Some((target.key.as_str(), ray.origin + ray.direction * distance, normal));
		}
	}
	closest
}

pub fn pick_nearest(ray: Ray, targets: &[PickTarget]) -> Option<&str> {
	closest_target(ray, targets, |target, ray| {
		if target.pickable {
			target.surface_distance(ray)
		} else {
			None
		}
	})
		.map(|(target, _)| target.key.as_str())
}

fn closest_target(
	mut ray: Ray,
	targets: &[PickTarget],
	distance_to: impl Fn(&PickTarget, Ray) -> Option<f32>,
) -> Option<(&PickTarget, f32)> {
	let mut nearest = None;
	for target in targets {
		if let Some(distance) = distance_to(target, ray) {
			if nearest.is_some() && distance >= ray.max_distance {
				continue;
			}
			nearest = Some((target, distance));
			ray.max_distance = distance;
		}
	}
	nearest
}

pub fn plane_basis(plane: ViewportPlane) -> (Vec3, Vec3, Vec3) {
	match plane {
		ViewportPlane::Xz => (Vec3::Y, Vec3::X, -Vec3::Z),
		ViewportPlane::Xy => (Vec3::Z, Vec3::X, Vec3::Y),
		ViewportPlane::Yz => (Vec3::X, Vec3::Y, Vec3::Z),
	}
}

/// Place on the nearest rendered triangle, or on the construction plane.
pub fn placement_point(
	ray: Ray,
	targets: &[PickTarget],
	plane: ViewportPlane,
	snap: Option<f32>,
) -> Option<Vec3> {
	let (position, normal) = match pick_contact(ray, targets, &HashSet::new()) {
		Some(contact) => contact,
		None => {
			let normal = plane_basis(plane).0;
			(ray.plane(Vec3::ZERO, normal)?, normal)
		}
	};
	snap_in_plane(position, normal, snap)
}

pub(crate) fn snap_in_plane(mut point: Vec3, normal: Vec3, snap: Option<f32>) -> Option<Vec3> {
	if let Some(spacing) = snap.filter(|value| value.is_finite() && *value > 0.0) {
		let original = point;
		let normal_axis = normal.abs().max_position();
		for axis in (0..3).filter(|&axis| axis != normal_axis) {
			point[axis] = (point[axis] / spacing).round() * spacing;
		}
		// Preserve the two grid coordinates and solve the remaining coordinate on the hit plane.
		point[normal_axis] -= normal.dot(point - original) / normal[normal_axis];
	}
	point.is_finite().then_some(point)
}

/// Visual LOD is separate from tool snapping and never changes the settings DTO.
pub fn adaptive_grid_spacing(base: f32, units_per_pixel: f32) -> f32 {
	if !base.is_finite() || base <= 0.0 || !units_per_pixel.is_finite() || units_per_pixel <= 0.0 {
		return 1.0;
	}
	let desired = units_per_pixel * 32.0;
	let exponent = ((desired / base).log10().floor()).clamp(-6.0, 6.0);
	let decade = base * 10.0_f32.powf(exponent);
	let multiplier = [1.0, 2.0, 5.0, 10.0]
		.into_iter()
		.find(|factor| decade * *factor >= desired)
		.unwrap_or(10.0);
	(decade * multiplier).clamp(1.0e-6, MAX_DISTANCE)
}
