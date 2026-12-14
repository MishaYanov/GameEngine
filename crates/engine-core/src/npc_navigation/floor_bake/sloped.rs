//! Extract walkable planes from the exact triangles used by collision.

use super::{FloorSupport, MAX_NAVIGATION_CELLS, planar::consume_work, surface};
use crate::{
	Bounds3,
	collider::{HeightfieldData, StaticTriMeshData},
};
use glam::{Mat4, Vec3};
use std::collections::BTreeMap;

type Run = (usize, usize, [u64; 3]);

pub(super) fn mesh_triangles(
	mesh: &StaticTriMeshData,
	matrix: Mat4,
) -> Result<Vec<FloorSupport>, String> {
	let vertices: Vec<_> = mesh
		.vertices
		.iter()
		.map(|&point| {
			matrix
				.transform_point3(Vec3::from_array(point) + Vec3::from_array(mesh.offset))
				.to_array()
		})
		.collect();
	let result: Vec<_> = mesh
		.indices
		.chunks_exact(3)
		.filter_map(|face| {
			let points = [
				vertices[face[0] as usize],
				vertices[face[1] as usize],
				vertices[face[2] as usize],
			];
			walkable_triangle(points, StaticTriMeshData::MAX_WALKABLE_SLOPE_DEGREES)
		})
		.collect();
	if result.is_empty() {
		return Err("Static Triangle Mesh has no floor faces within its walkable slope".into());
	}
	Ok(result)
}

pub(super) fn terrain_surfaces(
	field: &HeightfieldData,
	matrix: Mat4,
	work: &mut usize,
) -> Result<Vec<FloorSupport>, String> {
	let width = field.columns as usize;
	let depth = field.rows as usize;
	consume_work(work, (width - 1) * (depth - 1))?;
	let scale = HeightfieldData::world_scale(matrix)?;
	let origin = matrix.transform_point3(Vec3::from_array(field.offset));
	let stride = [
		f64::from(field.cell_size[0]) * f64::from(scale.x),
		f64::from(field.cell_size[1]) * f64::from(scale.z),
	];
	let height = |x, z| f64::from(field.heights[z * width + x]);
	let point = |x, z| {
		[
			(f64::from(origin.x) + stride[0] * x as f64) as f32,
			(f64::from(origin.y) + height(x, z) * f64::from(scale.y)) as f32,
			(f64::from(origin.z) + stride[1] * z as f64) as f32,
		]
	};
	let key = |x: usize, z: usize| {
		let origin = height(x, z);
		let dx = height(x + 1, z) - origin;
		let dz = height(x, z + 1) - origin;
		if origin + dx + dz != height(x + 1, z + 1) {
			return None;
		}
		Some(
			[dx, dz, origin - dx * x as f64 - dz * z as f64]
				.map(|value| if value == 0.0 { 0 } else { value.to_bits() }),
		)
	};
	let mut supports = Vec::new();
	let mut open: BTreeMap<Run, usize> = BTreeMap::new();
	for z in 0..depth {
		let mut next = BTreeMap::new();
		if z < depth - 1 {
			let mut x = 0;
			while x < width - 1 {
				if let Some(plane) = key(x, z) {
					let start = x;
					x += 1;
					while x < width - 1 && key(x, z) == Some(plane) {
						x += 1;
					}
					let run = (start, x, plane);
					next.insert(run, open.remove(&run).unwrap_or(z));
				} else {
					let triangles = field
						.cell_triangles(x as u32, z as u32)
						.ok_or("Terrain grid cell is missing its collision triangles")?;
					for triangle in triangles {
						let points = triangle
							.map(|index| point(index as usize % width, index as usize / width));
						if let Some(support) =
							walkable_triangle(points, field.max_walkable_slope_degrees)
						{
							push_support(&mut supports, support)?;
						}
					}
					x += 1;
				}
			}
		}
		for ((min_x, max_x, _), min_z) in open {
			let rectangle = [
				point(min_x, min_z),
				point(max_x, min_z),
				point(max_x, z),
				point(min_x, z),
			];
			if !surface::walkable(&rectangle, field.max_walkable_slope_degrees) {
				continue;
			}
			let support = if rectangle.iter().all(|point| point[1] == rectangle[0][1]) {
				FloorSupport::Flat(Bounds3::new(rectangle[0], rectangle[2])?)
			} else {
				FloorSupport::Surface(rectangle.to_vec())
			};
			push_support(&mut supports, support)?;
		}
		open = next;
	}
	if supports.is_empty() {
		return Err("Terrain has no floor faces within its walkable slope".into());
	}
	Ok(supports)
}

fn walkable_triangle(mut points: [[f32; 3]; 3], max_slope: f32) -> Option<FloorSupport> {
	if !surface::walkable(&points, max_slope) {
		return None;
	}
	surface::orient(&mut points);
	Some(FloorSupport::Surface(points.to_vec()))
}

fn push_support(supports: &mut Vec<FloorSupport>, support: FloorSupport) -> Result<(), String> {
	if supports.len() == MAX_NAVIGATION_CELLS {
		return Err(format!(
			"Terrain floor exceeds {MAX_NAVIGATION_CELLS} navigation cells"
		));
	}
	supports.push(support);
	Ok(())
}
