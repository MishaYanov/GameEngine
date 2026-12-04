//! Preserve the source triangles of a regular mesh-local XZ terrain, including
//! diagonals and vertices duplicated across material or UV seams.
use std::path::Path;

use engine_core::{
	asset_registry::AssetRef,
	collider::{ColliderData, HeightfieldData},
};

use super::{gltf_loader, project_assets};

struct Axis {
	origin: f32,
	step: f32,
	count: usize,
}

impl Axis {
	fn measured(mut points: Vec<f32>) -> Result<Self, String> {
		points.sort_unstable_by(f32::total_cmp);
		points.dedup_by(|a, b| *a == *b);
		if !(2..=1025).contains(&points.len()) {
			return Err("Terrain needs 2 to 1025 distinct sample positions on each XZ axis".into());
		}
		let first = points[0];
		let last = points[points.len() - 1];
		let step = ((f64::from(last) - f64::from(first)) / (points.len() - 1) as f64) as f32;
		let axis = Self {
			origin: first,
			step,
			count: points.len(),
		};
		for (expected, point) in points.into_iter().enumerate() {
			let fraction = axis.fraction(point);
			if !fraction.is_finite() || (fraction - expected as f64).abs() > 0.0001 {
				return Err(
					"Terrain vertices must form evenly spaced rows and columns in local XZ".into(),
				);
			}
		}
		Ok(axis)
	}

	fn fraction(&self, p: f32) -> f64 {
		(f64::from(p) - f64::from(self.origin)) / f64::from(self.step)
	}
}

/// Read the entity's resolved mesh exclusively inside the project's asset root.
/// Selection of a submesh by its stable catalog ID survives source reordering.
pub fn bake_terrain_collider(
	asset_root: &Path,
	reference: &AssetRef,
) -> Result<ColliderData, String> {
	let reference = project_assets::resolve_asset(asset_root, reference)?;
	let path = project_assets::asset_path(asset_root, &reference.path, true)?;
	let resources =
		gltf_loader::load_resources_in_root(&path, asset_root).map_err(|e| e.to_string())?;
	let (document, buffers) = resources.geometry();
	let index = reference.mesh_index.unwrap_or(0);
	gltf_loader::preflight_meshes(document, [index]).map_err(|e| e.to_string())?;
	let mesh = document
		.meshes()
		.nth(index)
		.ok_or("Terrain mesh no longer exists")?;
	let mut triangles = Vec::new();
	for primitive in mesh.primitives() {
		if primitive.mode() != gltf::mesh::Mode::Triangles || primitive.morph_targets().len() != 0 {
			return Err("Terrain baking needs a static triangle mesh".into());
		}
		let reader =
			primitive.reader(|buffer| buffers.get(buffer.index()).map(|data| data.0.as_slice()));
		let positions: Vec<_> = reader
			.read_positions()
			.ok_or("Terrain mesh has unreadable positions")?
			.collect();
		let indices: Vec<_> = match reader.read_indices() {
			Some(indices) => indices.into_u32().collect(),
			None if primitive.indices().is_none() => (0..positions.len() as u32).collect(),
			None => return Err("Terrain mesh has unreadable indices".into()),
		};
		if indices.len() % 3 != 0 || triangles.len() + indices.len() / 3 > 2 * 1024 * 1024 {
			return Err(
				"Terrain triangles exceed the supported grid or have incomplete indices".into(),
			);
		}
		for group in indices.chunks_exact(3) {
			let vertex = |i: u32| {
				positions
					.get(i as usize)
					.copied()
					.ok_or("Terrain index is outside its mesh")
			};
			triangles.push([vertex(group[0])?, vertex(group[1])?, vertex(group[2])?]);
		}
	}
	let grid = measure(&triangles)?;
	Ok(ColliderData::Heightfield(Box::new(grid)))
}

fn measure(triangles: &[[[f32; 3]; 3]]) -> Result<HeightfieldData, String> {
	if triangles.iter().flatten().flatten().any(|n| !n.is_finite()) {
		return Err("Terrain mesh contains a non-finite coordinate".into());
	}
	let axis = |coordinate: usize| {
		Axis::measured(triangles.iter().flatten().map(|v| v[coordinate]).collect())
	};
	let x = axis(0)?;
	let z = axis(2)?;
	let cells = (x.count - 1) * (z.count - 1);
	if triangles.len() != 2 * cells {
		return Err("Terrain needs exactly two complementary triangles in every grid cell".into());
	}
	let mut heights = vec![f32::NAN; x.count * z.count];
	let mut missing_corners = vec![0_u8; cells];
	for triangle in triangles {
		let corners = triangle.map(|[px, py, pz]| {
			(
				x.fraction(px).round() as usize,
				z.fraction(pz).round() as usize,
				py,
			)
		});
		let [(xa, za, _), (xb, zb, _), (xc, zc, _)] = corners;
		let (left, near) = (xa.min(xb).min(xc), za.min(zb).min(zc));
		if xa.max(xb).max(xc) != left + 1 || za.max(zb).max(zc) != near + 1 {
			return Err("Each terrain triangle must belong to a single XZ grid cell".into());
		}
		let mut present = 0_u8;
		for (ix, iz, y) in corners {
			let sample = &mut heights[iz * x.count + ix];
			if sample.is_finite() && *sample != y {
				return Err("A terrain grid point has multiple elevations; split bridges and overhangs into separate meshes".into());
			}
			*sample = y;
			present |= 1 << (ix - left + 2 * (iz - near));
		}
		let missing = 15 ^ present;
		let cell = &mut missing_corners[near * (x.count - 1) + left];
		if !missing.is_power_of_two() || *cell & missing != 0 {
			return Err("Terrain contains a degenerate or duplicate triangle".into());
		}
		*cell |= missing;
	}
	for cell in &mut missing_corners {
		*cell = match *cell {
			0b0110 => 0,
			0b1001 => 1,
			_ => return Err("Terrain triangles overlap or leave a gap inside a grid cell".into()),
		};
	}
	let grid = HeightfieldData {
		columns: x.count as u32,
		rows: z.count as u32,
		cell_size: [x.step, z.step],
		offset: [x.origin, 0., z.origin],
		heights: heights.into(),
		diagonals: missing_corners.into(),
		max_walkable_slope_degrees: 45.,
		interaction: Default::default(),
	};
	grid.validate()?;
	Ok(grid)
}

#[cfg(test)]
#[path = "../../tests/unit/assets/terrain_bake.rs"]
mod tests;
