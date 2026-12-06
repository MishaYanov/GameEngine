//! Local edits on the shared sample lattice of a terrain.

use std::{collections::HashMap, sync::Arc};

use serde::{Deserialize, Serialize};

use super::{MAX_GRID_SAMPLES_PER_AXIS, MAX_TERRAIN_TILE_LAYERS, TerrainTile};
use crate::asset_catalog::AssetId;

const MAX_BRUSH_SAMPLES: usize = 65_536;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TerrainBrushOperation {
	Raise,
	Lower,
	Smooth,
	Flatten { height: f32 },
	Paint { asset_id: AssetId },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerrainBrush {
	pub radius: f32,
	pub strength: f32,
	pub operation: TerrainBrushOperation,
}

impl TerrainBrush {
	pub fn validate(&self) -> Result<(), String> {
		if !(0.125..=128.0).contains(&self.radius)
			|| !(0.01..=1.0).contains(&self.strength)
			|| matches!(self.operation, TerrainBrushOperation::Flatten { height }
				if !(-10_000.0..=10_000.0).contains(&height))
		{
			return Err("Terrain brush parameters are outside their supported range".into());
		}
		Ok(())
	}
}

pub struct TerrainStamp {
	/// Modified tiles in input order. The input index identifies the prior revision.
	pub tiles: Vec<(usize, TerrainTile)>,
	pub samples: usize,
}

/// Apply a stamp to compatible tiles in one prepared terrain. The position is
/// in auto-aligned sample coordinates of the first tile, and height is relative
/// to the terrain's base Y. Preview and commit can share the same result.
pub fn stamp(
	tiles: &[&TerrainTile],
	center: [f64; 2],
	base_height: f32,
	brush: &TerrainBrush,
) -> Result<TerrainStamp, String> {
	brush.validate()?;
	let reference = *tiles
		.first()
		.ok_or("Terrain brush requires at least one tile")?;
	if !(2..=MAX_GRID_SAMPLES_PER_AXIS).contains(&reference.columns)
		|| !(2..=MAX_GRID_SAMPLES_PER_AXIS).contains(&reference.rows)
		|| reference.layers.len() > MAX_TERRAIN_TILE_LAYERS
		|| !base_height.is_finite()
		|| center
			.iter()
			.any(|value| !value.is_finite() || value.abs() > (1_i64 << 43) as f64)
	{
		return Err("Terrain brush requires finite coordinates on a valid tile grid".into());
	}
	let tiles_by_grid: HashMap<_, _> = tiles
		.iter()
		.enumerate()
		.map(|(i, tile)| (tile.grid, i))
		.collect();
	let cells = [
		i64::from(reference.columns - 1),
		i64::from(reference.rows - 1),
	];
	let spacing = reference.cell_size.map(f64::from);
	if tiles_by_grid.len() != tiles.len()
		|| spacing.iter().any(|size| !size.is_finite() || *size <= 0.0)
		|| tiles.iter().any(|tile| {
			tile.terrain_id != reference.terrain_id
				|| tile.columns != reference.columns
				|| tile.rows != reference.rows
				|| tile.cell_size != reference.cell_size
				|| tile.layers != reference.layers
				|| tile.heights.len() != (reference.columns as usize) * (reference.rows as usize)
				|| tile.weights.len() != tile.heights.len()
		}) {
		return Err("Terrain brush requires a common sample lattice and paint layers".into());
	}
	let paint = match &brush.operation {
		TerrainBrushOperation::Paint { asset_id } => Some(
			reference
				.layers
				.iter()
				.position(|id| id == asset_id)
				.ok_or("Choose a layer assigned to this terrain")?,
		),
		_ => None,
	};
	let center = [
		center[0] + f64::from(reference.grid[0]) * cells[0] as f64,
		center[1] + f64::from(reference.grid[1]) * cells[1] as f64,
	];
	let radius = f64::from(brush.radius);
	let radii = spacing.map(|size| radius / size);
	let min = [0, 1].map(|axis| (center[axis] - radii[axis]).ceil() as i64);
	let max = [0, 1].map(|axis| (center[axis] + radii[axis]).floor() as i64);
	let work = [0, 1].into_iter().try_fold(1usize, |total, axis| {
		let length = max[axis].saturating_sub(min[axis]).saturating_add(1).max(0);
		total.checked_mul(usize::try_from(length).ok()?)
	});
	if work.is_none_or(|work| work > MAX_BRUSH_SAMPLES) {
		return Err("Terrain brush covers too many samples. Reduce the radius.".into());
	}
	let mut changed = HashMap::<usize, TerrainTile>::new();
	let mut samples = 0;
	for z in min[1]..=max[1] {
		for x in min[0]..=max[0] {
			let offset = [
				(x as f64 - center[0]) * spacing[0],
				(z as f64 - center[1]) * spacing[1],
			];
			let falloff = 1.0 - offset[0].hypot(offset[1]) / radius;
			if falloff <= 0.0 {
				continue;
			}
			let locations = sample_locations([x, z], cells, &tiles_by_grid);
			let Some((tile_index, sample_index)) = locations.iter().flatten().next().copied()
			else {
				continue;
			};
			let factor = falloff * f64::from(brush.strength);
			let tile = tiles[tile_index];
			let before = tile.heights[sample_index];
			let weights = tile.weights[sample_index];
			let (height, color) = if let Some(layer) = paint {
				if weights.iter().copied().map(u16::from).sum::<u16>() != 255 {
					return Err("Terrain paint requires normalized source weights".into());
				}
				(before, blend_layer(weights, layer, factor))
			} else {
				let target = match brush.operation {
					TerrainBrushOperation::Raise => f64::from(before) + 1.0,
					TerrainBrushOperation::Lower => f64::from(before) - 1.0,
					TerrainBrushOperation::Flatten { height } => {
						f64::from(height) - f64::from(base_height)
					}
					TerrainBrushOperation::Smooth => {
						let mut sum = f64::from(before);
						let mut count = 1.0;
						for adjacent in [[x - 1, z], [x + 1, z], [x, z - 1], [x, z + 1]] {
							if let Some((index, sample)) =
								sample_locations(adjacent, cells, &tiles_by_grid)
									.into_iter()
									.flatten()
									.next()
							{
								sum += f64::from(tiles[index].heights[sample]);
								count += 1.0;
							}
						}
						sum / count
					}
					TerrainBrushOperation::Paint { .. } => {
						unreachable!("paint layer is resolved above")
					}
				};
				let height = (f64::from(before) + (target - f64::from(before)) * factor) as f32;
				if !height.is_finite() || !(height + base_height).is_finite() {
					return Err("Terrain brush would produce a nonfinite height".into());
				}
				(height, weights)
			};
			if height == before && color == weights {
				continue;
			}
			samples += 1;
			for (index, sample) in locations.into_iter().flatten() {
				let tile = changed.entry(index).or_insert_with(|| tiles[index].clone());
				if paint.is_some() {
					Arc::make_mut(&mut tile.weights)[sample] = color;
				} else {
					Arc::make_mut(&mut tile.heights)[sample] = height;
				}
			}
		}
	}
	let mut tiles: Vec<_> = changed.into_iter().collect();
	tiles.sort_unstable_by_key(|(index, _)| *index);
	Ok(TerrainStamp { tiles, samples })
}

fn sample_locations(
	[x, z]: [i64; 2],
	[width, depth]: [i64; 2],
	tiles: &HashMap<[i32; 2], usize>,
) -> [Option<(usize, usize)>; 4] {
	let grid_x = x.div_euclid(width);
	let grid_z = z.div_euclid(depth);
	let local_x = x.rem_euclid(width);
	let local_z = z.rem_euclid(depth);
	[[0, 0], [1, 0], [0, 1], [1, 1]].map(|[dx, dz]| {
		if (dx != 0 && local_x != 0) || (dz != 0 && local_z != 0) {
			return None;
		}
		let grid = [
			i32::try_from(grid_x - dx).ok()?,
			i32::try_from(grid_z - dz).ok()?,
		];
		let index = (local_z + dz * depth) * (width + 1) + local_x + dx * width;
		Some((*tiles.get(&grid)?, index as usize))
	})
}

fn blend_layer(weights: [u8; 4], layer: usize, strength: f64) -> [u8; 4] {
	let available = u16::from(255 - weights[layer]);
	if available == 0 {
		return weights;
	}
	let transfer = (f64::from(available) * strength).round() as u16;
	let remaining = available - transfer;
	let mut source_total = 0u16;
	let mut result_total = 0u16;
	std::array::from_fn(|index| {
		if index == layer {
			return weights[layer] + transfer as u8;
		}
		source_total += u16::from(weights[index]);
		let next = source_total * remaining / available;
		let weight = next - result_total;
		result_total = next;
		weight as u8
	})
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::terrain::validate_terrain_tiles;

	fn tile(grid: [i32; 2]) -> TerrainTile {
		TerrainTile {
			terrain_id: AssetId::generate(),
			grid,
			columns: 3,
			rows: 3,
			cell_size: [1.0; 2],
			layers: vec![AssetId::generate(), AssetId::generate()],
			heights: Arc::from([0.0; 9]),
			diagonals: Arc::from([0; 4]),
			weights: Arc::from([[255, 0, 0, 0]; 9]),
		}
	}

	#[test]
	fn updates_shared_corner_once_and_copies_it_to_four_tiles() {
		let west = tile([-1, -1]);
		let mut originals = [[-1, -1], [0, -1], [-1, 0], [0, 0]].map(|grid| TerrainTile {
			grid,
			..west.clone()
		});
		let brush = TerrainBrush {
			radius: 0.25,
			strength: 0.5,
			operation: TerrainBrushOperation::Raise,
		};
		let stamp = stamp(&originals.each_ref(), [2.0, 2.0], 0.0, &brush).unwrap();
		assert_eq!(stamp.samples, 1);
		assert_eq!(stamp.tiles.len(), 4);
		for (i, tile) in stamp.tiles {
			assert_eq!(
				tile.heights.iter().filter(|&&height| height == 0.5).count(),
				1
			);
			originals[i] = tile;
		}
		validate_terrain_tiles(originals.iter()).unwrap();
	}

	#[test]
	fn paint_preserves_normalized_weights_and_untouched_height_buffer() {
		let tile = tile([0, 0]);
		let brush = TerrainBrush {
			radius: 0.5,
			strength: 0.25,
			operation: TerrainBrushOperation::Paint {
				asset_id: tile.layers[1].clone(),
			},
		};
		let stamp = stamp(&[&tile], [1.0, 1.0], 0.0, &brush).unwrap();
		let changed = &stamp.tiles[0].1;
		assert_eq!(changed.weights[4], [191, 64, 0, 0]);
		assert!(Arc::ptr_eq(&changed.heights, &tile.heights));
		changed.validate().unwrap();
	}
}
