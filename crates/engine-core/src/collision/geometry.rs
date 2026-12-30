use crate::{
	Bounds3, EntityKey,
	collider::{ColliderInteraction, ColliderPart, CompoundData},
	scene_data::{ColliderData, SceneData, TransformData},
	world::PreparedTerrainColliders,
};
use glam::{DVec3, Mat4, Vec3};

use super::{TerrainSurface, consume_candidates};
use std::sync::Arc;

mod oriented;
pub use oriented::OrientedBoxSurface;
pub(super) use oriented::OrientedBox;
mod mesh;
pub(super) use mesh::slope as mesh_slope;
use mesh::MeshGeometry;

#[derive(Clone)]
pub(super) enum Shape {
	ParticleSurface(Arc<super::particle_surface::ParticleTriangleSurface>),
	ConvexHull(MeshGeometry),
	StaticTriMesh(MeshGeometry),
	Heightfield(Arc<TerrainSurface>),
	Box,
	Compound(Arc<[(Bounds3, Shape)]>),
	OrientedBox(CachedOrientedBox),
	Sphere { center: Vec3, radius: f32 },
}

impl Shape {
	pub(super) fn mesh_query_work(&self) -> usize {
		match self {
			Self::ConvexHull(mesh) | Self::StaticTriMesh(mesh) => mesh.work(),
			_ => 0,
		}
	}

	pub(super) fn part_segment(&self, from: DVec3, delta: DVec3, closed: bool) -> Option<(f64, Vec3)> {
		match self {
			Self::ConvexHull(mesh) | Self::StaticTriMesh(mesh) => mesh.segment(from, delta, closed),
			Self::OrientedBox(shape) => shape.geometry().segment(from, delta, closed),
			Self::Sphere { center, radius } => segment_sphere(center.as_dvec3(), f64::from(*radius), from, delta, closed),
			_ => None,
		}
	}

	pub(super) fn part_sphere_cast(&self, from: DVec3, delta: DVec3, radius: f64) -> Option<f64> {
		match self {
			Self::ConvexHull(mesh) | Self::StaticTriMesh(mesh) => mesh.sphere_cast(from, delta, radius),
			Self::OrientedBox(shape) => shape.geometry().sweep_sphere(from, radius, delta).map(|(time, _)| time),
			Self::Sphere { center, radius: part_radius } => {
				let center = center.as_dvec3();
				if (from - center).dot(delta) >= 0.0 {
					return None;
				}
				segment_sphere(center, f64::from(*part_radius) + radius, from, delta, false).map(|(time, _)| time)
			}
			_ => None,
		}
	}

	pub(super) fn part_penetrates_sphere(&self, from: DVec3, radius: f64) -> bool {
		match self {
			Self::ConvexHull(mesh) | Self::StaticTriMesh(mesh) => mesh.penetrates_sphere(from, radius),
			Self::OrientedBox(shape) => shape.geometry().penetrates_sphere(from, radius),
			Self::Sphere { center, radius: part_radius } => {
				(from - center.as_dvec3()).length_squared() < (f64::from(*part_radius) + radius).powi(2)
			}
			_ => false,
		}
	}

	pub(super) fn part_top_height(&self, bounds: Bounds3, x: f32, z: f32) -> Option<f32> {
		match self {
			Self::OrientedBox(shape) => shape.geometry().top_surface(bounds, x, z).map(|(height, _)| height),
			Self::Sphere { center, radius } => {
				let dx = f64::from(x) - f64::from(center.x);
				let dz = f64::from(z) - f64::from(center.z);
				let discriminant = f64::from(*radius).powi(2) - dx * dx - dz * dz;
				(discriminant >= 0.0).then(|| (f64::from(center.y) + discriminant.sqrt()) as f32)
			}
			_ => None,
		}
	}
}

fn segment_sphere(center: DVec3, radius: f64, from: DVec3, delta: DVec3, closed: bool) -> Option<(f64, Vec3)> {
	let relative = from - center;
	let c = relative.length_squared() - radius * radius;
	let b = relative.dot(delta);
	let fraction = if c <= 0.0 {
		if !closed && c == 0.0 && b > 0.0 {
			return None;
		}
		0.0
	} else {
		let discriminant = b * b - delta.length_squared() * c;
		if b >= 0.0 || discriminant < 0.0 {
			return None;
		}
		c / (-b + discriminant.sqrt())
	};
	(0.0..=1.0).contains(&fraction).then(|| {
		let normal = (relative + delta * fraction).try_normalize()
			.or_else(|| (-delta).try_normalize())
			.unwrap_or(DVec3::Y);
		(fraction, normal.as_vec3())
	})
}

/// Keep the basis out of legacy collider records and share it during speculative movement.
#[derive(Clone)]
pub(super) struct CachedOrientedBox {
	shape: Arc<OrientedBox>,
	translation: DVec3,
}

impl CachedOrientedBox {
	pub(super) fn geometry(&self) -> OrientedBox {
		self.shape.translated(self.translation)
	}

	fn translated(&self, delta: Vec3) -> Self {
		Self {
			shape: Arc::clone(&self.shape),
			translation: self.translation + delta.as_dvec3(),
		}
	}
}

pub(super) struct WorldCollider<'a> {
	pub(super) entity: &'a EntityKey,
	pub(super) entity_index: usize,
	pub(super) bounds: Bounds3,
	pub(super) shape: Shape,
	pub(super) interaction: ColliderInteraction,
}

pub(super) struct SweepHit {
	pub(super) fraction: f64,
	pub(super) normal: Vec3,
	pub(super) obstacle_bounds: Bounds3,
	pub(super) flat_oriented_support: bool,
}

impl<'a> WorldCollider<'a> {
	fn leaves(&self) -> impl Iterator<Item = Self> + '_ {
		let (single, parts) = match &self.shape {
			Shape::Compound(parts) => (None, parts.as_ref()),
			shape => (Some((self.bounds, shape)), &[][..]),
		};
		single.into_iter().chain(parts.iter().map(|(bounds, shape)| (*bounds, shape))).map(|(bounds, shape)| Self {
			entity: self.entity,
			entity_index: self.entity_index,
			bounds,
			shape: shape.clone(),
			interaction: self.interaction,
		})
	}
}

pub(super) fn world_colliders<'a>(
	data: &'a SceneData,
	matrices: &[Mat4],
	terrain: &PreparedTerrainColliders,
) -> Result<Vec<WorldCollider<'a>>, String> {
	let mut colliders = Vec::new();
	for (index, (entity, matrix)) in data.entities.iter().zip(matrices).enumerate() {
		if !entity.collision_enabled {
			continue;
		}
		let Some((collider, prepared_bounds)) = terrain.collider_and_bounds(entity) else {
			continue;
		};
		let (bounds, shape) = effective_collider_geometry(collider, prepared_bounds, *matrix)?;
		colliders.push(WorldCollider {
			entity: &entity.key,
			entity_index: index,
			bounds,
			shape,
			interaction: collider.interaction(),
		});
	}
	Ok(colliders)
}

pub(super) fn effective_collider_geometry(
	collider: &ColliderData,
	prepared_bounds: Option<Bounds3>,
	matrix: Mat4,
) -> Result<(Bounds3, Shape), String> {
	if let (ColliderData::Heightfield(field), Some(bounds)) = (collider, prepared_bounds) {
		return Ok((
			bounds.transformed(matrix)?,
			Shape::Heightfield(Arc::new(TerrainSurface::new(field, matrix)?)),
		));
	}
	collider_geometry(collider, matrix)
}

pub(super) fn collider_geometry(
	collider: &ColliderData,
	matrix: Mat4,
) -> Result<(Bounds3, Shape), String> {
	collider.validate()?;
	let geometry = match collider {
		ColliderData::ConvexHull(data) => {
			let shape = MeshGeometry::hull(data, matrix)?;
			(shape.bounds()?, Shape::ConvexHull(shape))
		}
		ColliderData::StaticTriMesh(data) => {
			let shape = MeshGeometry::static_mesh(data, matrix)?;
			(shape.bounds()?, Shape::StaticTriMesh(shape))
		}
		ColliderData::Compound(compound) => compound_geometry(compound, matrix)?,
		ColliderData::ParticleSurface(data) => (
			data.local_bounds()?.transformed(matrix)?,
			Shape::ParticleSurface(Arc::new(super::particle_surface::ParticleTriangleSurface::new(data, matrix)?)),
		),
		ColliderData::Heightfield(field) => {
			let surface=TerrainSurface::new(field,matrix)?;
			(field.local_bounds()?.transformed(matrix)?,Shape::Heightfield(Arc::new(surface)))
		}
		ColliderData::Box {
			half_extents,
			offset,
			..
		} => {
			let offset = Vec3::from_array(*offset);
			let half = Vec3::from_array(*half_extents);
			let bounds = Bounds3::new((offset - half).to_array(), (offset + half).to_array())?
				.transformed(matrix)?;
			(bounds, Shape::Box)
		}
		ColliderData::OrientedBox { half_extents, offset, .. } => {
			let shape = OrientedBox::new(matrix, *offset, *half_extents)?;
			(shape.bounds()?, Shape::OrientedBox(CachedOrientedBox { shape: Arc::new(shape), translation: DVec3::ZERO }))
		}
		ColliderData::Sphere { radius, offset, .. } => {
			let center = matrix.transform_point3(Vec3::from_array(*offset));
			let radius = (*radius as f64 * conservative_scale(matrix)) as f32;
			if !radius.is_finite() || !center.is_finite() {
				return Err("Sphere collider produces nonfinite world geometry".into());
			}
			let half = Vec3::splat(radius);
			(
				Bounds3::new((center - half).to_array(), (center + half).to_array())?,
				Shape::Sphere { center, radius },
			)
		}
	};
	Ok(geometry)
}

fn compound_geometry(data: &CompoundData, matrix: Mat4) -> Result<(Bounds3, Shape), String> {
	let origin = matrix * Mat4::from_translation(Vec3::from_array(data.offset));
	let parts = data.parts.iter().enumerate().map(|(index, part)| {
		let (collider, part_matrix) = match *part {
			ColliderPart::OrientedBox { half_extents, offset, rotation } => (
				ColliderData::OrientedBox { half_extents, offset: [0.0; 3], interaction: data.interaction },
				origin * TransformData { position: offset, rotation, ..TransformData::default() }.matrix(),
			),
			ColliderPart::Sphere { radius, offset } => (
				ColliderData::Sphere { radius, offset, interaction: data.interaction },
				origin,
			),
		};
		collider_geometry(&collider, part_matrix).map_err(|error| format!("Compound part {}: {error}", index + 1))
	}).collect::<Result<Vec<_>, _>>()?;
	let bounds = compound_bounds(&parts)?;
	Ok((bounds, Shape::Compound(parts.into())))
}

pub(crate) fn compound_local_bounds(data: &CompoundData) -> Result<Bounds3, String> {
	compound_geometry(data, Mat4::IDENTITY).map(|(bounds, _)| bounds)
}

fn compound_bounds(parts: &[(Bounds3, Shape)]) -> Result<Bounds3, String> {
	parts.iter().map(|(bounds, _)| *bounds).reduce(Bounds3::union)
		.ok_or_else(|| "Compound collider has no parts".to_owned())
}

pub(super) fn conservative_scale(matrix: Mat4) -> f64 {
	let axes = [
		matrix.x_axis.truncate(),
		matrix.y_axis.truncate(),
		matrix.z_axis.truncate(),
	];
	// The largest absolute row sum of A^T A bounds its largest eigenvalue.
	// Orthogonal TRS columns reduce to the exact maximum axis scale; hierarchy
	// shear remains safely enclosed instead of underestimating the sphere.
	(0..3)
		.map(|row| {
			(0..3)
				.map(|column| {
					(0..3)
						.map(|axis| axes[row][axis] as f64 * axes[column][axis] as f64)
						.sum::<f64>()
						.abs()
				})
				.sum::<f64>()
		})
		.fold(0.0, f64::max)
		.sqrt()
}

pub(super) fn bounds_overlap(a: Bounds3, b: Bounds3) -> bool {
	(0..3).all(|axis| a.min()[axis] <= b.max()[axis] && a.max()[axis] >= b.min()[axis])
}

pub(super) fn contact_geometry(
	a: &WorldCollider<'_>,
	b: &WorldCollider<'_>,
	remaining: &mut usize,
) -> Result<Option<(Vec3, f32)>, String> {
	if !matches!(a.shape, Shape::Compound(_)) && !matches!(b.shape, Shape::Compound(_)) {
		return charged_contact(a, b, remaining);
	}
	if !bounds_overlap(a.bounds, b.bounds) {
		return Ok(None);
	}
	let mut deepest = None;
	for a in a.leaves() {
		for b in b.leaves() {
			consume_candidates(remaining, 1)?;
			if bounds_overlap(a.bounds, b.bounds)
				&& let Some(contact) = charged_contact(&a, &b, remaining)?
				&& deepest.is_none_or(|(_, depth)| contact.1 > depth)
			{
				deepest = Some(contact);
			}
		}
	}
	Ok(deepest)
}

fn charged_contact(a: &WorldCollider<'_>, b: &WorldCollider<'_>, remaining: &mut usize) -> Result<Option<(Vec3, f32)>, String> {
	let mesh_work = a.shape.mesh_query_work() + b.shape.mesh_query_work();
	if mesh_work > 0 {
		if !bounds_overlap(a.bounds, b.bounds) || matches!((&a.shape, &b.shape), (Shape::StaticTriMesh(_), Shape::StaticTriMesh(_))) {
			return Ok(None);
		}
		consume_candidates(remaining, mesh_work)?;
		return mesh::contact(a, b);
	}
	Ok(primitive_contact(a, b))
}

fn primitive_contact(
	a: &WorldCollider<'_>,
	b: &WorldCollider<'_>,
) -> Option<(Vec3, f32)> {
	match (&a.shape, &b.shape) {
		(Shape::ConvexHull(_) | Shape::StaticTriMesh(_), _) | (_, Shape::ConvexHull(_) | Shape::StaticTriMesh(_)) => None,
		(Shape::Compound(_), _) | (_, Shape::Compound(_)) => None,
		(Shape::ParticleSurface(_), _) | (_, Shape::ParticleSurface(_)) => None,
		(Shape::Heightfield(_),Shape::Heightfield(_))=>None,
		(_,Shape::Heightfield(field))=>field.overlap(a.bounds),
		(Shape::Heightfield(field),_)=>field.overlap(b.bounds).map(|(n,d)|(-n,d)),
		(Shape::Box, Shape::Box) => box_box(a.bounds, b.bounds),
		(Shape::OrientedBox(a), Shape::OrientedBox(b)) => a.geometry().box_contact(b.geometry()),
		(Shape::Box, Shape::OrientedBox(b)) => OrientedBox::from_bounds(a.bounds).box_contact(b.geometry()),
		(Shape::OrientedBox(a), Shape::Box) => a.geometry().box_contact(OrientedBox::from_bounds(b.bounds)),
		(
			Shape::Sphere {
				center: a,
				radius: ar,
			},
			Shape::Sphere {
				center: b,
				radius: br,
			},
		) => {
			let (normal, distance) = direction_and_distance(*a, *b);
			let penetration = f64::from(*ar) + f64::from(*br) - distance;
			(penetration >= 0.0).then_some((normal, penetration as f32))
		}
		(Shape::Sphere { center, radius }, Shape::Box) => sphere_box(*center, *radius, b.bounds),
		(Shape::Box, Shape::Sphere { center, radius }) => {
			sphere_box(*center, *radius, a.bounds).map(|(normal, penetration)| (-normal, penetration))
		}
		(Shape::OrientedBox(a), Shape::Sphere { center, radius }) => a.geometry().sphere_contact(*center, *radius),
		(Shape::Sphere { center, radius }, Shape::OrientedBox(b)) => b
			.geometry()
			.sphere_contact(*center, *radius)
			.map(|(normal, depth)| (-normal, depth)),
	}
}

fn box_box(a: Bounds3, b: Bounds3) -> Option<(Vec3, f32)> {
	if !bounds_overlap(a, b) {
		return None;
	}
	let mut penetration = f32::INFINITY;
	let mut normal = Vec3::X;
	for axis in 0..3 {
		let negative = a.max()[axis] - b.min()[axis];
		let positive = b.max()[axis] - a.min()[axis];
		let depth = negative.min(positive);
		if depth < penetration {
			penetration = depth;
			normal = Vec3::ZERO;
			normal[axis] = if negative <= positive { 1.0 } else { -1.0 };
		}
	}
	Some((normal, penetration))
}

fn sphere_box(center: Vec3, radius: f32, bounds: Bounds3) -> Option<(Vec3, f32)> {
	let closest = center.clamp(
		Vec3::from_array(bounds.min()),
		Vec3::from_array(bounds.max()),
	);
	let (normal, distance) = direction_and_distance(center, closest);
	if distance > 0.0 {
		let penetration = radius as f64 - distance;
		return (penetration >= 0.0).then_some((normal, penetration as f32));
	}
	// Containment needs distance to an escape face, not zero penetration.
	let mut depth = f32::INFINITY;
	let mut normal = Vec3::X;
	for axis in 0..3 {
		let negative = center[axis] - bounds.min()[axis];
		let positive = bounds.max()[axis] - center[axis];
		if negative.min(positive) < depth {
			depth = negative.min(positive);
			normal = Vec3::ZERO;
			normal[axis] = if negative <= positive { 1.0 } else { -1.0 };
		}
	}
	Some((normal, radius + depth))
}

fn direction_and_distance(from: Vec3, to: Vec3) -> (Vec3, f64) {
	let delta = [
		to.x as f64 - from.x as f64,
		to.y as f64 - from.y as f64,
		to.z as f64 - from.z as f64,
	];
	let distance = delta
		.into_iter()
		.map(|value| value * value)
		.sum::<f64>()
		.sqrt();
	let normal = if distance > 0.0 {
		Vec3::from_array(delta.map(|value| (value / distance) as f32))
	} else {
		Vec3::X
	};
	(normal, distance)
}

pub(super) fn translated<'a>(
	collider: &WorldCollider<'a>,
	delta: Vec3,
) -> Result<WorldCollider<'a>, String> {
	let (bounds, shape) = translated_geometry(collider.bounds, &collider.shape, delta)?;
	Ok(WorldCollider {
		entity: collider.entity,
		entity_index: collider.entity_index,
		bounds,
		shape,
		interaction: collider.interaction,
	})
}

fn translated_geometry(bounds: Bounds3, shape: &Shape, delta: Vec3) -> Result<(Bounds3, Shape), String> {
	let shape = match shape {
		Shape::ConvexHull(mesh) => Shape::ConvexHull(mesh.translated(delta)?),
		Shape::StaticTriMesh(_) => return Err("A static triangle collision mesh cannot move during a translation cast".into()),
		Shape::ParticleSurface(_) => return Err("Move a particle surface through its authored transform".into()),
		Shape::Heightfield(_) => return Err("Baked terrain is static; change its authored transform to move it".into()),
		Shape::Box => Shape::Box,
		Shape::Compound(parts) => {
			if delta == Vec3::ZERO {
				return Ok((bounds, Shape::Compound(Arc::clone(parts))));
			}
			let parts = parts.iter().map(|(bounds, part)| translated_geometry(*bounds, part, delta))
				.collect::<Result<Vec<_>, _>>()?;
			return Ok((compound_bounds(&parts)?, Shape::Compound(parts.into())));
		}
		Shape::OrientedBox(shape) => Shape::OrientedBox(shape.translated(delta)),
		Shape::Sphere { center, radius } => Shape::Sphere {
			center: *center + delta,
			radius: *radius,
		},
	};
	let bounds = match &shape {
		Shape::OrientedBox(shape) => shape.geometry().bounds()?,
		Shape::ConvexHull(mesh) => mesh.bounds()?,
		_ => Bounds3::new(
			(Vec3::from_array(bounds.min()) + delta).to_array(),
			(Vec3::from_array(bounds.max()) + delta).to_array(),
		)?,
	};
	Ok((bounds, shape))
}

pub(super) fn sweep_hit(
	start: &WorldCollider<'_>,
	obstacle: &WorldCollider<'_>,
	delta: Vec3,
	remaining: &mut usize,
) -> Result<Option<SweepHit>, String> {
	if !matches!(start.shape, Shape::Compound(_)) && !matches!(obstacle.shape, Shape::Compound(_)) {
		return primitive_hit(start, obstacle, delta, remaining);
	}
	let mut earliest: Option<SweepHit> = None;
	for a in start.leaves() {
		let swept = a.bounds.union(translated(&a, delta)?.bounds);
		for b in obstacle.leaves() {
			consume_candidates(remaining, 1)?;
			if bounds_overlap(swept, b.bounds)
				&& let Some(hit) = primitive_hit(&a, &b, delta, remaining)?
				&& earliest.as_ref().is_none_or(|old| hit.fraction < old.fraction)
			{
				earliest = Some(hit);
			}
		}
	}
	Ok(earliest)
}

fn primitive_hit(start: &WorldCollider<'_>, obstacle: &WorldCollider<'_>, delta: Vec3, remaining: &mut usize) -> Result<Option<SweepHit>, String> {
	let mesh_work = start.shape.mesh_query_work() + obstacle.shape.mesh_query_work();
	let hit = if mesh_work > 0 && !matches!(obstacle.shape, Shape::Heightfield(_)) {
		consume_candidates(remaining, mesh_work)?;
		mesh::sweep(start, obstacle, delta)?
	} else {
		primitive_sweep(start, obstacle, delta)?
	};
	Ok(hit.map(|(fraction, normal)| SweepHit {
		fraction,
		normal,
		obstacle_bounds: obstacle.bounds,
		flat_oriented_support: normal.y < -0.999
			&& matches!(&obstacle.shape, Shape::OrientedBox(shape) if shape.geometry().has_horizontal_face())
			|| obstacle.shape.mesh_query_work() > 0 && mesh_slope(normal).0,
	}))
}

fn primitive_sweep(
	start: &WorldCollider<'_>,
	obstacle: &WorldCollider<'_>,
	delta: Vec3,
) -> Result<Option<(f64, Vec3)>, String> {
	if matches!(start.shape, Shape::ParticleSurface(_)) || matches!(obstacle.shape, Shape::ParticleSurface(_)) {
		return Ok(None);
	}
	if let Shape::Heightfield(field)=&obstacle.shape {
		return Ok(field.sweep(TerrainSurface::foot(start.bounds).as_dvec3(),delta.as_dvec3(),0.));
	}
	match (&start.shape, &obstacle.shape) {
		(Shape::OrientedBox(a), Shape::OrientedBox(b)) => return Ok(a.geometry().sweep_box(b.geometry(), delta)),
		(Shape::Box, Shape::OrientedBox(b)) => {
			return Ok(OrientedBox::from_bounds(start.bounds).sweep_box(b.geometry(), delta));
		}
		(Shape::OrientedBox(a), Shape::Box) => {
			return Ok(a.geometry().sweep_box(OrientedBox::from_bounds(obstacle.bounds), delta));
		}
		(Shape::Sphere { center, radius }, Shape::OrientedBox(b)) => {
			return Ok(b.geometry().sweep_sphere(center.as_dvec3(), f64::from(*radius), delta.as_dvec3()).map(|(time, outward)| (time, -outward)));
		}
		(Shape::OrientedBox(a), Shape::Sphere { center, radius }) => {
			return Ok(a.geometry().sweep_sphere(center.as_dvec3(), f64::from(*radius), -delta.as_dvec3()));
		}
		_ => {}
	}
	if let Some((normal, penetration)) = primitive_contact(start, obstacle) {
		if !normal.is_finite() || !penetration.is_finite() {
			return Err("Collision contact exceeds finite limits".into());
		}
		return Ok((motion_dot(delta, normal) > 0.0).then_some((0.0, normal)));
	}
	if bounds_overlap(start.bounds, obstacle.bounds) {
		let normal = match (start.shape.clone(), obstacle.shape.clone()) {
			(Shape::Sphere { center: a, .. }, Shape::Sphere { center: b, .. }) => {
				direction_and_distance(a, b).0
			}
			(Shape::Sphere { center, .. }, Shape::Box) => {
				direction_and_distance(
					center,
					center.clamp(
						Vec3::from_array(obstacle.bounds.min()),
						Vec3::from_array(obstacle.bounds.max()),
					),
				)
				.0
			}
			(Shape::Box, Shape::Sphere { center, .. }) => {
				direction_and_distance(
					center.clamp(
						Vec3::from_array(start.bounds.min()),
						Vec3::from_array(start.bounds.max()),
					),
					center,
				)
				.0
			}
			_ => Vec3::ZERO,
		};
		return Ok((motion_dot(delta, normal) > 0.0).then_some((0.0, normal)));
	}
	// Sweep the enclosing world bounds. Curved contacts remain conservative.
	let min = Vec3::from_array(start.bounds.min()).as_dvec3();
	let max = Vec3::from_array(start.bounds.max()).as_dvec3();
	let center = (min + max) * 0.5;
	let half = (max - min) * 0.5;
	let low = Vec3::from_array(obstacle.bounds.min()).as_dvec3() - half;
	let high = Vec3::from_array(obstacle.bounds.max()).as_dvec3() + half;
	let mut entry = f64::NEG_INFINITY;
	let mut exit = 1.0_f64;
	let mut normal = Vec3::ZERO;
	for axis in 0..3 {
		let speed = f64::from(delta[axis]);
		if speed == 0.0 {
			if center[axis] < low[axis] || center[axis] > high[axis] {
				return Ok(None);
			}
			continue;
		}
		let first = (low[axis] - center[axis]) / speed;
		let second = (high[axis] - center[axis]) / speed;
		let near = first.min(second);
		if near > entry {
			entry = near;
			normal = Vec3::ZERO;
			normal[axis] = delta[axis].signum();
		}
		exit = exit.min(first.max(second));
		if entry > exit {
			return Ok(None);
		}
	}
	Ok((entry <= 1.0 && exit >= 0.0).then_some((entry.max(0.0), normal)))
}

fn motion_dot(delta: Vec3, direction: Vec3) -> f64 {
	(0..3)
		.map(|axis| delta[axis] as f64 * direction[axis] as f64)
		.sum()
}
