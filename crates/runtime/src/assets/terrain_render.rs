//! Derive a render mesh and blended base color from validated terrain samples.

use engine_core::{Bounds3, terrain::TerrainTile};
use glam::DVec3;
use renderer::vulkan::Vertex;

use super::{ImageAsset, MaterialData, MeshData};

const MAX_ALBEDO_SIDE: u32 = 1024;

pub struct TerrainRenderData {
	pub mesh: MeshData,
	pub material: MaterialData,
	pub bounds: Bounds3,
}

impl TerrainRenderData {
	pub(crate) fn baked_pixel_count(tile: &TerrainTile, layers: &[ImageAsset]) -> usize {
		if layers.is_empty() {
			return 0;
		}
		let [width, height] = baked_extent(tile, layers);
		(width * height) as usize
	}

	/// Neighbors share the same tile layout. Supply them west, east, north, south.
	/// Layer images correspond to the tile's catalog order and carry sRGB color.
	pub fn build(
		tile: &TerrainTile,
		neighbors: [Option<&TerrainTile>; 4],
		layers: &[ImageAsset],
	) -> Result<Self, String> {
		let tiles = std::iter::once(tile).chain(neighbors.into_iter().flatten());
		engine_core::terrain::validate_terrain_tiles(tiles)?;
		for (neighbor, offset) in neighbors
			.into_iter()
			.zip([[-1, 0], [1, 0], [0, -1], [0, 1]])
		{
			if let Some(neighbor) = neighbor {
				let [x, z] = tile.grid;
				if neighbor.terrain_id != tile.terrain_id
					|| x.checked_add(offset[0]) != Some(neighbor.grid[0])
					|| z.checked_add(offset[1]) != Some(neighbor.grid[1])
				{
					return Err(
						"Terrain rendering neighbors must occupy their adjacent tiles".into(),
					);
				}
			}
		}
		if layers.len() != tile.layers.len()
			|| layers
				.iter()
				.any(|image| image.width().max(image.height()) > MAX_ALBEDO_SIDE)
		{
			return Err(
				"Terrain render layers must match the tile and its image size limit".into(),
			);
		}

		let mut vertices = Vec::new();
		vertices
			.try_reserve_exact(tile.heights.len())
			.map_err(|error| error.to_string())?;
		for z in 0..tile.rows {
			for x in 0..tile.columns {
				let position = tile
					.sample_position(x, z)
					.ok_or("Invalid terrain render sample")?;
				let uv = [
					x as f32 / (tile.columns - 1) as f32,
					z as f32 / (tile.rows - 1) as f32,
				];
				vertices
					.push(Vertex::new(position, uv).with_normal(normal(tile, neighbors, x, z)?));
			}
		}
		let mut indices = Vec::new();
		indices
			.try_reserve_exact(tile.diagonals.len() * 6)
			.map_err(|error| error.to_string())?;
		for z in 0..tile.rows - 1 {
			for x in 0..tile.columns - 1 {
				let triangles = tile
					.cell_triangles(x, z)
					.ok_or("Invalid terrain render cell")?;
				indices.extend(triangles.into_iter().flatten());
			}
		}
		let bounds = tile.heightfield(45.0, Default::default())?.local_bounds()?;
		let base_color_image = (!layers.is_empty())
			.then(|| blend_layers(tile, layers))
			.transpose()?;
		Ok(Self {
			mesh: MeshData::new(vertices, indices),
			material: MaterialData {
				base_color_image,
				base_color_factor: [1.0; 4],
				double_sided: false,
			},
			bounds,
		})
	}
}

fn height(tile: &TerrainTile, x: u32, z: u32) -> f64 {
	f64::from(tile.heights[(z * tile.columns + x) as usize])
}

fn normal(
	tile: &TerrainTile,
	[west, east, north, south]: [Option<&TerrainTile>; 4],
	x: u32,
	z: u32,
) -> Result<[f32; 3], String> {
	let max_x = tile.columns - 1;
	let max_z = tile.rows - 1;
	let left = if x == 0 {
		west.map(|neighbor| height(neighbor, max_x - 1, z))
	} else {
		Some(height(tile, x - 1, z))
	};
	let right = if x == max_x {
		east.map(|neighbor| height(neighbor, 1, z))
	} else {
		Some(height(tile, x + 1, z))
	};
	let top = if z == 0 {
		north.map(|neighbor| height(neighbor, x, max_z - 1))
	} else {
		Some(height(tile, x, z - 1))
	};
	let bottom = if z == max_z {
		south.map(|neighbor| height(neighbor, x, 1))
	} else {
		Some(height(tile, x, z + 1))
	};
	let center = height(tile, x, z);
	let gradient = |before: Option<f64>, after: Option<f64>, spacing: f32| {
		let steps = u32::from(before.is_some()) + u32::from(after.is_some());
		(after.unwrap_or(center) - before.unwrap_or(center))
			/ (f64::from(spacing) * f64::from(steps))
	};
	DVec3::new(
		-gradient(left, right, tile.cell_size[0]),
		1.0,
		-gradient(top, bottom, tile.cell_size[1]),
	)
	.try_normalize()
	.map(|normal| normal.as_vec3().to_array())
	.ok_or_else(|| "Terrain normal cannot be represented".into())
}

fn baked_extent(tile: &TerrainTile, layers: &[ImageAsset]) -> [u32; 2] {
	let width = layers
		.iter()
		.map(ImageAsset::width)
		.max()
		.unwrap_or(1)
		.max(tile.columns)
		.min(MAX_ALBEDO_SIDE);
	let height = layers
		.iter()
		.map(ImageAsset::height)
		.max()
		.unwrap_or(1)
		.max(tile.rows)
		.min(MAX_ALBEDO_SIDE);
	[width, height]
}

fn blend_layers(tile: &TerrainTile, layers: &[ImageAsset]) -> Result<ImageAsset, String> {
	let [width, height] = baked_extent(tile, layers);
	let srgb: [f32; 256] = std::array::from_fn(|index| {
		let value = index as f32 / 255.0;
		if value <= 0.04045 {
			value / 12.92
		} else {
			((value + 0.055) / 1.055).powf(2.4)
		}
	});
	let mut pixels = Vec::new();
	pixels
		.try_reserve_exact(width as usize * height as usize * 4)
		.map_err(|error| error.to_string())?;
	for z in 0..height {
		for x in 0..width {
			let u = x as f32 / (width - 1) as f32;
			let v = z as f32 / (height - 1) as f32;
			let weights = weights_at(tile, u, v);
			let mut color = [0.0; 3];
			for (layer, weight) in layers.iter().zip(weights) {
				let sample = sample_albedo(layer, u, v, &srgb);
				for (channel, value) in color.iter_mut().zip(sample) {
					*channel += value * weight;
				}
			}
			pixels.extend(color.map(linear_to_srgb));
			pixels.push(255);
		}
	}
	ImageAsset::from_rgba8(width, height, pixels).map_err(|error| error.to_string())
}

fn weights_at(tile: &TerrainTile, u: f32, v: f32) -> [f32; 4] {
	let x = u * (tile.columns - 1) as f32;
	let z = v * (tile.rows - 1) as f32;
	let col = x.floor() as u32;
	let row = z.floor() as u32;
	let at = |x, z| tile.weights[(z * tile.columns + x) as usize];
	let next_col = (col + 1).min(tile.columns - 1);
	let next_row = (row + 1).min(tile.rows - 1);
	let corners = [
		at(col, row),
		at(next_col, row),
		at(col, next_row),
		at(next_col, next_row),
	];
	std::array::from_fn(|index| {
		let [a, b, c, d] = corners.map(|weights| f32::from(weights[index]));
		bilinear(a, b, c, d, x.fract(), z.fract()) / 255.0
	})
}

fn sample_albedo(image: &ImageAsset, u: f32, v: f32, srgb: &[f32; 256]) -> [f32; 3] {
	let x = u.fract() * image.width() as f32;
	let z = v.fract() * image.height() as f32;
	let col = x.floor() as u32;
	let row = z.floor() as u32;
	let at = |x, z, channel| {
		let index = ((z * image.width() + x) * 4) as usize + channel;
		srgb[image.pixels()[index] as usize]
	};
	let next_col = (col + 1) % image.width();
	let next_row = (row + 1) % image.height();
	std::array::from_fn(|channel| {
		bilinear(
			at(col, row, channel),
			at(next_col, row, channel),
			at(col, next_row, channel),
			at(next_col, next_row, channel),
			x.fract(),
			z.fract(),
		)
	})
}

fn bilinear(a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) -> f32 {
	let top = a + (b - a) * x;
	let bottom = c + (d - c) * x;
	top + (bottom - top) * y
}

fn linear_to_srgb(value: f32) -> u8 {
	let srgb = if value <= 0.0031308 {
		value * 12.92
	} else {
		1.055 * value.powf(1.0 / 2.4) - 0.055
	};
	(srgb.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
	use super::*;
	use engine_core::asset_catalog::AssetId;

	fn tile(terrain_id: AssetId, grid: [i32; 2], edge: [f32; 3]) -> TerrainTile {
		TerrainTile {
			terrain_id,
			grid,
			columns: 3,
			rows: 2,
			cell_size: [1.0; 2],
			layers: vec![],
			heights: [edge, edge].concat().into(),
			diagonals: [0, 1].into(),
			weights: [[255, 0, 0, 0]; 6].into(),
		}
	}

	#[test]
	fn adjacent_terrain_meshes_match_collision_samples_and_seam_normals() {
		let id = AssetId::generate();
		let west = tile(id.clone(), [0, 0], [0.0, 1.0, 2.0]);
		let east = tile(id, [1, 0], [2.0, 4.0, 7.0]);
		let a = TerrainRenderData::build(&west, [None, Some(&east), None, None], &[]).unwrap();
		let b = TerrainRenderData::build(&east, [Some(&west), None, None, None], &[]).unwrap();
		assert_eq!(
			a.mesh.indices(),
			west.cell_triangles(0, 0)
				.into_iter()
				.flatten()
				.chain(west.cell_triangles(1, 0).into_iter().flatten())
				.flatten()
				.collect::<Vec<_>>()
		);
		assert_eq!(a.mesh.vertices()[2].normal, b.mesh.vertices()[0].normal);
		assert_eq!(a.mesh.vertices()[5].normal, b.mesh.vertices()[3].normal);
		assert_eq!(
			a.mesh.vertices()[2].position[1],
			b.mesh.vertices()[0].position[1]
		);
		assert_eq!(b.bounds.max(), [2.0, 7.0, 1.0]);
		assert!(TerrainRenderData::build(&west, [Some(&east), None, None, None], &[]).is_err());
	}

	#[test]
	fn terrain_weights_blend_srgb_layers_in_linear_light() {
		let mut surface = tile(AssetId::generate(), [0, 0], [0.0; 3]);
		surface.layers = vec![AssetId::generate(), AssetId::generate()];
		surface.weights = [[255, 0, 0, 0], [128, 127, 0, 0], [0, 255, 0, 0]]
			.repeat(2)
			.into();
		let black = ImageAsset::from_rgba8(1, 1, vec![0, 0, 0, 255]).unwrap();
		let white = ImageAsset::from_rgba8(1, 1, vec![255; 4]).unwrap();
		let data = TerrainRenderData::build(&surface, [None; 4], &[black, white]).unwrap();
		let image = data.material.base_color_image.unwrap();
		assert_eq!((image.width(), image.height()), (3, 2));
		assert_eq!(
			&image.pixels()[..12],
			&[0, 0, 0, 255, 187, 187, 187, 255, 255, 255, 255, 255]
		);
	}
}
