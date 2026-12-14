//! Exact rectangular support for the existing flat-cell navigation format.

use crate::{Bounds3, collider::StaticTriMeshData};
use glam::{Mat4, Vec3};
use std::collections::BTreeMap;

pub(super) fn mesh_rectangles(
	mesh: &StaticTriMeshData,
	matrix: Mat4,
) -> Result<Vec<Bounds3>, String> {
	let vertices: Vec<_> = mesh
		.vertices
		.iter()
		.map(|&vertex| {
			matrix.transform_point3(Vec3::from_array(vertex) + Vec3::from_array(mesh.offset))
		})
		.collect();
	let mut halves = BTreeMap::new();
	for triangle in mesh.indices.chunks_exact(3) {
		let points = [
			vertices[triangle[0] as usize],
			vertices[triangle[1] as usize],
			vertices[triangle[2] as usize],
		];
		let low = points[0].min(points[1]).min(points[2]);
		let high = points[0].max(points[1]).max(points[2]);
		if points.iter().any(|point| !point.is_finite())
			|| low.y != high.y
			|| low.x == high.x
			|| low.z == high.z
		{
			return Err("Static triangle mesh floors require horizontal rectangular faces".into());
		}
		let mut corners = 0_u8;
		for point in points {
			if (point.x != low.x && point.x != high.x) || (point.z != low.z && point.z != high.z) {
				return Err(
					"Static triangle mesh floor vertices must lie at rectangle corners".into(),
				);
			}
			let corner = usize::from(point.x == high.x) + 2 * usize::from(point.z == high.z);
			corners |= 1 << corner;
		}
		if corners.count_ones() != 3 {
			return Err(
				"Static triangle mesh floor triangle has collapsed world-space corners".into(),
			);
		}
		let key = [low.x, low.z, high.x, high.z, low.y].map(coordinate_bits);
		let missing = (!corners & 0b1111).trailing_zeros();
		*halves.entry(key).or_insert(0_u8) |= 1 << missing;
	}
	let mut rectangles = Vec::with_capacity(halves.len());
	for (key, corners) in halves {
		if corners & 0b1001 != 0b1001 && corners & 0b0110 != 0b0110 {
			return Err("Static triangle mesh floor contains an incomplete rectangle".into());
		}
		let [min_x, min_z, max_x, max_z, y] = key.map(f32::from_bits);
		rectangles.push(Bounds3::new([min_x, y, min_z], [max_x, y, max_z])?);
	}
	Ok(merge_rectangles(rectangles))
}

fn coordinate_bits(value: f32) -> u32 {
	if value == 0.0 { 0 } else { value.to_bits() }
}

pub(super) fn consume_work(work: &mut usize, count: usize) -> Result<(), String> {
	*work = work
		.checked_sub(count)
		.ok_or("The navigation geometry is too complex. Select fewer mesh or terrain floors.")?;
	Ok(())
}

fn merge_rectangles(mut rectangles: Vec<Bounds3>) -> Vec<Bounds3> {
	for (axis, other) in [(0, 2), (2, 0)] {
		let order = |bounds: &Bounds3| {
			[
				bounds.min()[1],
				bounds.min()[other],
				bounds.max()[other],
				bounds.min()[axis],
			]
		};
		rectangles.sort_by(|a, b| {
			order(a)
				.into_iter()
				.zip(order(b))
				.map(|(left, right)| left.total_cmp(&right))
				.find(|order| !order.is_eq())
				.unwrap_or(std::cmp::Ordering::Equal)
		});
		let mut merged: Vec<Bounds3> = Vec::with_capacity(rectangles.len());
		for bounds in rectangles {
			if let Some(previous) = merged.last_mut().filter(|previous| {
				previous.min()[1] == bounds.min()[1]
					&& previous.min()[other] == bounds.min()[other]
					&& previous.max()[other] == bounds.max()[other]
					&& previous.max()[axis] == bounds.min()[axis]
			}) {
				*previous = previous.union(bounds);
			} else {
				merged.push(bounds);
			}
		}
		rectangles = merged;
	}
	rectangles
}
