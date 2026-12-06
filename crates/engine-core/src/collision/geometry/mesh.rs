//! Prepared shared convex hulls and static triangle meshes for narrow-phase queries.

use crate::{
	Bounds3,
	collider::{ConvexHullData, StaticTriMeshData, nondegenerate_triangle},
};
use glam::{DVec3, Mat3, Mat4, Quat, Vec3};
use rapier3d::parry::{
	bounding_volume::Aabb,
	math::{Pose, Rotation, Vector},
	query::{self, Ray, ShapeCastOptions},
	shape::{Ball, Cuboid, Shape as QueryShape, SharedShape, TriMeshFlags},
};
use std::{collections::HashSet, sync::Arc};

use super::{OrientedBox, Shape, WorldCollider};

const MAX_DEBUG_EDGES: usize = 768;
const MAX_WORLD_COORDINATE: f64 = 1.0e6;
const MIN_CONTACT_ANGLE: f32 = 1.0e-5;
pub(in crate::collision) const MAX_WALKABLE_MESH_SLOPE_DEGREES: f32 = 45.0;

/// Own the offset shape once and keep translation separate when sweeping a hull.
#[derive(Clone)]
pub(in crate::collision) struct MeshGeometry {
	center: DVec3,
	geometry: Arc<Geometry>,
}

struct Geometry {
	shape: SharedShape,
	local_bounds: Aabb,
	work: usize,
}

enum Primitive<'a> {
	Box(Cuboid),
	Ball(Ball),
	Mesh(&'a SharedShape),
}

impl MeshGeometry {
	pub(super) fn hull(data: &ConvexHullData, matrix: Mat4) -> Result<Self, String> {
		let (center, points) = prepare_points(&data.vertices, data.offset, matrix)?;
		let shape = SharedShape::convex_hull(&points)
			.ok_or("Convex hull world transform collapses its volume")?;
		Ok(Self::new(shape, center, 1 + points.len().div_ceil(16)))
	}

	pub(super) fn static_mesh(data: &StaticTriMeshData, matrix: Mat4) -> Result<Self, String> {
		let (center, points) = prepare_points(&data.vertices, data.offset, matrix)?;
		let mut triangles = Vec::with_capacity(data.indices.len() / 3);
		for (index, face) in data.indices.chunks_exact(3).enumerate() {
			let [a, b, c] = [face[0], face[1], face[2]];
			if !nondegenerate_triangle(
				vector(points[a as usize]),
				vector(points[b as usize]),
				vector(points[c as usize]),
			) {
				return Err(format!(
					"Static collision triangle {} collapses after its world transform",
					index + 1
				));
			}
			triangles.push([a, b, c]);
		}
		// The BVH prunes local queries. Charge input packs to account for the
		// maximum traversal size even when exactly which nodes are visited varies.
		let work = 1 + triangles.len().div_ceil(32);
		let shape = SharedShape::trimesh_with_flags(
			points,
			triangles,
			TriMeshFlags::FIX_INTERNAL_EDGES_TWO_SIDED,
		)
		.map_err(|error| format!("Invalid static collision mesh: {error}"))?;
		Ok(Self::new(shape, center, work))
	}

	fn new(shape: SharedShape, center: DVec3, work: usize) -> Self {
		let local_bounds = shape.compute_local_aabb();
		Self {
			center,
			geometry: Arc::new(Geometry {
				shape,
				local_bounds,
				work,
			}),
		}
	}

	pub(in crate::collision) fn work(&self) -> usize {
		self.geometry.work
	}

	pub(super) fn bounds(&self) -> Result<Bounds3, String> {
		let bounds = self.geometry.local_bounds;
		let min = self.center + vector(bounds.mins);
		let max = self.center + vector(bounds.maxs);
		let min = min.to_array().map(|value| {
			let rounded = value as f32;
			if f64::from(rounded) > value {
				rounded.next_down()
			} else {
				rounded
			}
		});
		let max = max.to_array().map(|value| {
			let rounded = value as f32;
			if f64::from(rounded) < value {
				rounded.next_up()
			} else {
				rounded
			}
		});
		Bounds3::new(min, max)
	}

	pub(super) fn translated(&self, delta: Vec3) -> Result<Self, String> {
		let center = self.center + delta.as_dvec3();
		if center.abs().max_element() > MAX_WORLD_COORDINATE || !center.is_finite() {
			return Err(
				"Move a convex collider within one million scene units of the origin".into(),
			);
		}
		Ok(Self {
			center,
			..self.clone()
		})
	}

	pub(in crate::collision) fn debug_edges(&self) -> Vec<[[f32; 3]; 2]> {
		let world = |point| (self.center + vector(point)).as_vec3().to_array();
		if let Some(hull) = self.geometry.shape.as_convex_polyhedron() {
			let mut seen = HashSet::new();
			return hull
				.edges_adj_to_face()
				.iter()
				.copied()
				.filter(|&edge| seen.insert(edge))
				.take(MAX_DEBUG_EDGES)
				.map(|edge| {
					hull.edges()[edge as usize]
						.vertices
						.map(|index| world(hull.points()[index as usize]))
				})
				.collect();
		}
		let Some(mesh) = self.geometry.shape.as_trimesh() else {
			return Vec::new();
		};
		let mut seen = HashSet::new();
		mesh.indices()
			.iter()
			.flat_map(|&[a, b, c]| [[a, b], [b, c], [c, a]])
			.filter(|&[a, b]| seen.insert([a.min(b), a.max(b)]))
			.take(MAX_DEBUG_EDGES)
			.map(|edge| edge.map(|index| world(mesh.vertices()[index as usize])))
			.collect()
	}

	pub(in crate::collision) fn segment(
		&self,
		from: DVec3,
		delta: DVec3,
		closed: bool,
	) -> Option<(f64, Vec3)> {
		let local = parry(from - self.center);
		let delta = parry(delta);
		if !local.is_finite() || !delta.is_finite() {
			return None;
		}
		if delta == Vector::ZERO {
			return (closed
				&& self.geometry.shape.as_convex_polyhedron().is_some()
				&& self.geometry.shape.contains_local_point(local))
			.then_some((0.0, Vec3::Y));
		}
		let hit = self.geometry.shape.cast_local_ray_and_get_normal(
			&Ray::new(local, delta),
			1.0,
			closed,
		)?;
		let normal = Vec3::from_array(hit.normal.to_array())
			.try_normalize()
			.or_else(|| {
				(closed && hit.time_of_impact == 0.0)
					.then(|| (-Vec3::from_array(delta.to_array())).normalize_or_zero())
			})?;
		if hit.time_of_impact == 0.0
			&& !closed
			&& f64::from(normal.dot(Vec3::from_array(delta.to_array()))) >= 0.0
		{
			return None;
		}
		(0.0..=1.0)
			.contains(&hit.time_of_impact)
			.then_some((f64::from(hit.time_of_impact), normal))
	}

	pub(super) fn penetrates_sphere(&self, from: DVec3, radius: f64) -> bool {
		let from = parry(from - self.center);
		if !from.is_finite() {
			return false;
		}
		if self.geometry.shape.as_convex_polyhedron().is_some()
			&& self.geometry.shape.contains_local_point(from)
		{
			return true;
		}
		query::contact(
			&Pose::from_translation(from),
			&Ball::new(radius as f32),
			&Pose::IDENTITY,
			self.geometry.shape.as_ref(),
			0.0,
		)
		.ok()
		.flatten()
		.is_some_and(|hit| hit.dist < 0.0)
	}

	pub(super) fn sphere_cast(&self, from: DVec3, delta: DVec3, radius: f64) -> Option<f64> {
		if radius == 0.0 {
			return self
				.segment(from, delta, true)
				.map(|(fraction, _)| fraction);
		}
		cast(
			&Pose::from_translation(parry(from - self.center)),
			&Ball::new(radius as f32),
			&Pose::IDENTITY,
			self.geometry.shape.as_ref(),
			parry(delta),
		)
		.ok()
		.flatten()
		.map(|(fraction, _)| fraction)
	}

	pub(in crate::collision) fn height_between(
		&self,
		x: f32,
		z: f32,
		upper: f32,
		lower: f32,
	) -> Option<f32> {
		let from = DVec3::new(f64::from(x), f64::from(upper), f64::from(z));
		let delta = DVec3::Y * (f64::from(lower) - f64::from(upper));
		let (fraction, _) = self.segment(from, delta, false)?;
		Some((from.y + fraction * delta.y) as f32)
	}
}

pub(super) fn contact(
	a: &WorldCollider<'_>,
	b: &WorldCollider<'_>,
) -> Result<Option<(Vec3, f32)>, String> {
	let origin = origin(a.bounds);
	let Some((a_pose, a_shape)) = primitive(a, origin) else {
		return Ok(None);
	};
	let Some((b_pose, b_shape)) = primitive(b, origin) else {
		return Ok(None);
	};
	let hit = query::contact(
		&a_pose,
		a_shape.as_shape(),
		&b_pose,
		b_shape.as_shape(),
		0.0,
	)
	.map_err(|_| "Unsupported collision mesh contact pair")?;
	Ok(hit.and_then(|hit| {
		let normal = Vec3::from_array(hit.normal1.to_array()).try_normalize()?;
		(hit.dist.is_finite() && hit.dist <= 0.0).then_some((normal, -hit.dist))
	}))
}

pub(super) fn sweep(
	a: &WorldCollider<'_>,
	b: &WorldCollider<'_>,
	delta: Vec3,
) -> Result<Option<(f64, Vec3)>, String> {
	let origin = origin(a.bounds);
	let Some((a_pose, a_shape)) = primitive(a, origin) else {
		return Ok(None);
	};
	let Some((b_pose, b_shape)) = primitive(b, origin) else {
		return Ok(None);
	};
	cast(
		&a_pose,
		a_shape.as_shape(),
		&b_pose,
		b_shape.as_shape(),
		Vector::from_array(delta.to_array()),
	)
}

pub(in crate::collision) fn slope(normal: Vec3) -> (bool, f32) {
	let angle = MAX_WALKABLE_MESH_SLOPE_DEGREES.to_radians();
	(normal.y <= -angle.cos(), angle.tan())
}

impl Primitive<'_> {
	fn as_shape(&self) -> &dyn QueryShape {
		match self {
			Self::Box(shape) => shape,
			Self::Ball(shape) => shape,
			Self::Mesh(shape) => shape.as_ref(),
		}
	}
}

fn primitive<'a>(collider: &'a WorldCollider<'_>, origin: DVec3) -> Option<(Pose, Primitive<'a>)> {
	match &collider.shape {
		Shape::ConvexHull(geometry) | Shape::StaticTriMesh(geometry) => Some((
			Pose::from_translation(parry(geometry.center - origin)),
			Primitive::Mesh(&geometry.geometry.shape),
		)),
		Shape::Box => Some(query_box(OrientedBox::from_bounds(collider.bounds), origin)),
		Shape::OrientedBox(boxed) => Some(query_box(boxed.geometry(), origin)),
		Shape::Sphere { center, radius } => Some((
			Pose::from_translation(parry(center.as_dvec3() - origin)),
			Primitive::Ball(Ball::new(*radius)),
		)),
		_ => None,
	}
}

fn query_box(boxed: OrientedBox, origin: DVec3) -> (Pose, Primitive<'static>) {
	let (center, [x, y, z], half) = boxed.query_parts();
	// An OBB may inherit a reflected basis. Flipping its third axis preserves the box.
	let handed_z = if x.cross(y).dot(z) < 0.0 { -z } else { z };
	let rotation = Quat::from_mat3(&Mat3::from_cols(
		x.as_vec3(),
		y.as_vec3(),
		handed_z.as_vec3(),
	))
	.normalize();
	let pose = Pose::from_parts(
		parry(center - origin),
		Rotation::from_array(rotation.to_array()),
	);
	(pose, Primitive::Box(Cuboid::new(parry(half))))
}

fn cast(
	a_pose: &Pose,
	a: &dyn QueryShape,
	b_pose: &Pose,
	b: &dyn QueryShape,
	delta: Vector,
) -> Result<Option<(f64, Vec3)>, String> {
	if !a_pose.translation.is_finite() || !b_pose.translation.is_finite() || !delta.is_finite() {
		return Err("Collision mesh cast exceeds finite geometry limits".into());
	}
	let options = ShapeCastOptions {
		max_time_of_impact: 1.0,
		target_distance: 0.0,
		stop_at_penetration: false,
		compute_impact_geometry_on_penetration: true,
	};
	let hit = query::cast_shapes(a_pose, delta, a, b_pose, Vector::ZERO, b, options)
		.map_err(|_| "Unsupported collision mesh cast pair")?;
	Ok(hit.and_then(|hit| {
		// The query returns this normal in the moving shape's local frame.
		let normal =
			Vec3::from_array((a_pose.rotation * hit.normal1).to_array()).try_normalize()?;
		let approach = Vector::from_array(normal.to_array()).dot(delta);
		((0.0..=1.0).contains(&hit.time_of_impact) && approach > delta.length() * MIN_CONTACT_ANGLE)
			.then_some((f64::from(hit.time_of_impact), normal))
	}))
}

fn prepare_points(
	points: &[[f32; 3]],
	offset: [f32; 3],
	matrix: Mat4,
) -> Result<(DVec3, Vec<Vector>), String> {
	if !matrix.is_finite()
		|| [
			matrix.x_axis.w,
			matrix.y_axis.w,
			matrix.z_axis.w,
			matrix.w_axis.w,
		] != [0.0, 0.0, 0.0, 1.0]
	{
		return Err("Collision meshes require a finite affine world transform".into());
	}
	let axes = [matrix.x_axis, matrix.y_axis, matrix.z_axis].map(|axis| axis.truncate().as_dvec3());
	let apply = |[x, y, z]: [f64; 3]| axes[0] * x + axes[1] * y + axes[2] * z;
	// Center on the input bounds so small shapes can be queried far from a model's origin.
	let bounds =
		Bounds3::from_points(points.iter().copied())?.ok_or("Collision mesh needs vertices")?;
	let middle = origin(bounds);
	let center = matrix.w_axis.truncate().as_dvec3()
		+ apply((middle + DVec3::from_array(offset.map(f64::from))).to_array());
	let vertices = points.iter().map(|point| {
		let local = apply((DVec3::from_array(point.map(f64::from)) - middle).to_array());
		let world = center + local;
		if !world.is_finite() || world.abs().max_element() > MAX_WORLD_COORDINATE {
			return Err("Collision mesh vertices must stay within one million world units of the origin".into());
		}
		Ok(parry(local))
	}).collect::<Result<Vec<_>, String>>()?;
	Ok((center, vertices))
}

fn origin(bounds: Bounds3) -> DVec3 {
	(DVec3::from_array(bounds.min().map(f64::from))
		+ DVec3::from_array(bounds.max().map(f64::from)))
		* 0.5
}

fn vector(value: Vector) -> DVec3 {
	DVec3::from_array(value.to_array().map(f64::from))
}

fn parry(value: DVec3) -> Vector {
	Vector::from_array(value.as_vec3().to_array())
}
