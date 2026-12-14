//! Authored convex point clouds and static indexed triangle shells.

use super::ColliderInteraction;
use crate::Bounds3;
use glam::{DVec3, Vec3};
use rapier3d::parry::{math::Vector, transformation::try_convex_hull};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

const MAX_COORDINATE: f32 = 1.0e6;
const MIN_RELATIVE_THICKNESS: f64 = 1.0e-5;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConvexHullData {
	pub vertices: Arc<[[f32; 3]]>,
	#[serde(default)]
	pub offset: [f32; 3],
	#[serde(default, skip_serializing_if = "ColliderInteraction::is_default")]
	pub interaction: ColliderInteraction,
}

impl ConvexHullData {
	pub const MAX_BAKE_VERTICES: usize = 4096;
	pub const MAX_VERTICES: usize = 128;

	/// Bake the boundary vertices of a nondegenerate mesh point cloud.
	pub fn new(vertices: Vec<[f32; 3]>) -> Result<Self, String> {
		validate_vertices(
			&vertices,
			4,
			Self::MAX_BAKE_VERTICES,
			"Convex collider source",
		)?;
		validate_volume(&vertices)?;
		let points: Vec<_> = vertices.into_iter().map(Vector::from_array).collect();
		let (points, _) = try_convex_hull(&points)
			.map_err(|error| format!("Cannot bake convex collider: {error}"))?;
		let value = Self {
			vertices: points.into_iter().map(|point| point.to_array()).collect(),
			offset: [0.0; 3],
			interaction: Default::default(),
		};
		value.validate()?;
		Ok(value)
	}

	pub fn validate(&self) -> Result<(), String> {
		validate_vertices(&self.vertices, 4, Self::MAX_VERTICES, "Convex collider")?;
		validate_offset(self.offset)?;
		validate_volume(&self.vertices)
	}

	pub fn local_bounds(&self) -> Result<Bounds3, String> {
		local_bounds(&self.vertices, self.offset)
	}

	/// Conservative allowance for the pretty-serialized point array.
	pub fn authored_bytes(&self) -> usize {
		self.vertices.len().saturating_mul(144)
	}
}

/// A two-sided triangle surface for static scenery. Geometry remains open
/// wherever the triangle list has a gap, including interior doorways.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StaticTriMeshData {
	pub vertices: Arc<[[f32; 3]]>,
	pub indices: Arc<[u32]>,
	#[serde(default)]
	pub offset: [f32; 3],
	#[serde(default, skip_serializing_if = "ColliderInteraction::is_default")]
	pub interaction: ColliderInteraction,
}

impl StaticTriMeshData {
	pub const MAX_VERTICES: usize = 4096;
	pub const MAX_TRIANGLES: usize = 4096;
	pub(crate) const MAX_WALKABLE_SLOPE_DEGREES: f32 = 45.0;

	pub fn new(vertices: Vec<[f32; 3]>, indices: Vec<u32>) -> Result<Self, String> {
		let value = Self {
			vertices: vertices.into(),
			indices: indices.into(),
			offset: [0.0; 3],
			interaction: Default::default(),
		};
		value.validate()?;
		Ok(value)
	}

	pub fn validate(&self) -> Result<(), String> {
		validate_vertices(
			&self.vertices,
			3,
			Self::MAX_VERTICES,
			"Static collision mesh",
		)?;
		validate_offset(self.offset)?;
		if self.interaction.sensor {
			return Err("A static collision mesh must block movement. Use a convex hull or a compound for a sensor".into());
		}
		if !(3..=3 * Self::MAX_TRIANGLES).contains(&self.indices.len())
			|| !self.indices.len().is_multiple_of(3)
		{
			return Err(format!(
				"A static collision mesh requires 1 to {} indexed triangles",
				Self::MAX_TRIANGLES
			));
		}
		for (index, triangle) in self.indices.chunks_exact(3).enumerate() {
			let vertex = |index| {
				self.vertices
					.get(index as usize)
					.copied()
					.map(Vec3::from_array)
			};
			let a = vertex(triangle[0]);
			let b = vertex(triangle[1]);
			let c = vertex(triangle[2]);
			let (Some(a), Some(b), Some(c)) = (a, b, c) else {
				return Err(format!(
					"Static collision triangle {} refers to a missing vertex",
					index + 1
				));
			};
			if !nondegenerate_triangle(a.as_dvec3(), b.as_dvec3(), c.as_dvec3()) {
				return Err(format!(
					"Static collision triangle {} is degenerate",
					index + 1
				));
			}
		}
		Ok(())
	}

	pub fn local_bounds(&self) -> Result<Bounds3, String> {
		local_bounds(&self.vertices, self.offset)
	}

	pub fn authored_bytes(&self) -> usize {
		self.vertices
			.len()
			.saturating_mul(144)
			.saturating_add(self.indices.len().saturating_mul(32))
	}
}

pub(crate) fn nondegenerate_triangle(a: DVec3, b: DVec3, c: DVec3) -> bool {
	let ab = b - a;
	let ac = c - a;
	let extent = ab
		.length_squared()
		.max(ac.length_squared())
		.max((c - b).length_squared());
	extent > 0.0 && ab.cross(ac).length_squared() > (extent * MIN_RELATIVE_THICKNESS).powi(2)
}

fn validate_vertices(
	vertices: &[[f32; 3]],
	min: usize,
	max: usize,
	label: &str,
) -> Result<(), String> {
	if !(min..=max).contains(&vertices.len()) {
		return Err(format!("{label} requires {min} to {max} vertices"));
	}
	if vertices
		.iter()
		.flatten()
		.any(|value| !(-MAX_COORDINATE..=MAX_COORDINATE).contains(value))
	{
		return Err(format!(
			"{label} vertices must stay within one million scene units of the origin"
		));
	}
	Ok(())
}

fn validate_offset(offset: [f32; 3]) -> Result<(), String> {
	if offset
		.iter()
		.any(|value| !(-MAX_COORDINATE..=MAX_COORDINATE).contains(value))
	{
		return Err(
			"Collision mesh offset must stay within one million scene units of the origin".into(),
		);
	}
	Ok(())
}

fn validate_volume(vertices: &[[f32; 3]]) -> Result<(), String> {
	let points = || {
		vertices
			.iter()
			.map(|point| DVec3::from_array(point.map(f64::from)))
	};
	let origin = points().next().ok_or("Convex collider needs vertices")?;
	let baseline = points()
		.map(|point| point - origin)
		.max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
		.and_then(DVec3::try_normalize)
		.ok_or("Convex collider needs distinct 3D points")?;
	let cross = points()
		.map(|point| baseline.cross(point - origin))
		.max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()));
	let normal = cross
		.and_then(DVec3::try_normalize)
		.ok_or("Convex collider needs noncollinear 3D points")?;
	let extent = points()
		.map(|point| (point - origin).length())
		.fold(0.0, f64::max);
	if !points().any(|point| normal.dot(point - origin).abs() > extent * MIN_RELATIVE_THICKNESS) {
		return Err("Convex collider needs a nondegenerate volume. Use Static Triangle Mesh for a flat surface".into());
	}
	Ok(())
}

fn local_bounds(vertices: &[[f32; 3]], offset: [f32; 3]) -> Result<Bounds3, String> {
	let offset = Vec3::from_array(offset);
	Bounds3::from_points(
		vertices
			.iter()
			.map(|&point| (Vec3::from_array(point) + offset).to_array()),
	)?
	.ok_or_else(|| "Collision mesh needs vertices".into())
}
