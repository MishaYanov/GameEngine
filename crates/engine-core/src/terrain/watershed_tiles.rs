//! A complete rectangular selection of immutable terrain tile revisions.

use std::{collections::HashSet, sync::Arc};

use super::{
	DrainageLayout, MAX_GRID_SAMPLES_PER_AXIS, MAX_WATERSHED_SAMPLES, TerrainTile, WatershedGrid,
	validate_terrain_tiles,
};
use crate::asset_catalog::AssetId;

pub const MAX_WATERSHED_TILES: usize = 4096;

pub struct WatershedTiles {
	tiles: Vec<(AssetId, Arc<TerrainTile>)>,
	minimum_grid: [i32; 2],
	columns: u32,
	rows: u32,
	heights: Vec<f32>,
}

impl WatershedTiles {
	/// Join neighboring complete tiles from one terrain in stable row-major order.
	/// The host resolves and validates authored world placements before assembly.
	pub fn new(mut tiles: Vec<(AssetId, Arc<TerrainTile>)>) -> Result<Self, String> {
		if !(1..=MAX_WATERSHED_TILES).contains(&tiles.len()) {
			return Err(format!(
				"Watershed requires 1–{MAX_WATERSHED_TILES} complete terrain tiles"
			));
		}
		let reference = tiles[0].1.as_ref();
		let mut ids = HashSet::with_capacity(tiles.len());
		let mut minimum_grid = reference.grid;
		let mut maximum_grid = reference.grid;
		for (asset_id, tile) in &tiles {
			if tile.terrain_id != reference.terrain_id
				|| tile.columns != reference.columns
				|| tile.rows != reference.rows
				|| !ids.insert(asset_id)
			{
				return Err(
					"Watershed requires distinct revisions on one compatible terrain".into(),
				);
			}
			for axis in 0..2 {
				minimum_grid[axis] = minimum_grid[axis].min(tile.grid[axis]);
				maximum_grid[axis] = maximum_grid[axis].max(tile.grid[axis]);
			}
		}
		let [width, depth] =
			[0, 1].map(|axis| i64::from(maximum_grid[axis]) - i64::from(minimum_grid[axis]) + 1);
		if width.checked_mul(depth) != Some(tiles.len() as i64) {
			return Err("Watershed tiles must completely fill a rectangle with no gaps".into());
		}
		let (columns, rows, samples) =
			watershed_dimensions([width, depth], [reference.columns, reference.rows])?;
		validate_terrain_tiles(tiles.iter().map(|(_, tile)| tile.as_ref()))?;
		tiles.sort_unstable_by_key(|(_, tile)| [tile.grid[1], tile.grid[0]]);

		let mut mosaic = Self {
			tiles,
			minimum_grid,
			columns,
			rows,
			heights: vec![0.0; samples],
		};
		for (_, tile) in &mosaic.tiles {
			let [x, z] = mosaic.sample_origin(tile);
			let tile_columns = tile.columns as usize;
			let begin_x = usize::from(x != 0);
			let begin_z = usize::from(z != 0);
			for local_z in begin_z..tile.rows as usize {
				let output_start = (z + local_z) * columns as usize + x;
				let input_start = local_z * tile_columns;
				mosaic.heights[output_start + begin_x..output_start + tile_columns]
					.copy_from_slice(
						&tile.heights[input_start + begin_x..input_start + tile_columns],
					);
			}
		}
		Ok(mosaic)
	}

	pub fn terrain_id(&self) -> &AssetId {
		&self.tiles[0].1.terrain_id
	}

	pub fn minimum_tile_grid(&self) -> [i32; 2] {
		self.minimum_grid
	}

	pub fn tiles(&self) -> &[(AssetId, Arc<TerrainTile>)] {
		&self.tiles
	}

	pub fn grid(&self) -> WatershedGrid<'_> {
		WatershedGrid {
			columns: self.columns,
			rows: self.rows,
			cell_size: self.tiles[0].1.cell_size,
			heights: &self.heights,
		}
	}

	/// Describe how a derived field is bound to this ordered tile rectangle.
	pub fn drainage_layout(&self) -> DrainageLayout {
		let source = &self.tiles[0].1;
		DrainageLayout {
			terrain_id: source.terrain_id.clone(),
			minimum_tile_grid: self.minimum_grid,
			tile_samples: [source.columns, source.rows],
			tile_counts: [
				(self.columns - 1) / (source.columns - 1),
				(self.rows - 1) / (source.rows - 1),
			],
			cell_size: source.cell_size,
		}
	}

	/// Scatter an edited lattice into new tile payloads. Changed samples on a
	/// shared seam are written into each neighboring tile that owns that sample.
	/// Material weights and diagonals share their immutable source allocations.
	pub fn changed_tiles(&self, heights: &[f32]) -> Result<Vec<WatershedTileChange>, String> {
		if heights.len() != self.heights.len() || heights.iter().any(|height| !height.is_finite()) {
			return Err("Watershed output requires a matching finite sample lattice".into());
		}
		let width = self.columns as usize;
		let lower_edge = self.heights.len() - width;
		if self.heights[..width] != heights[..width]
			|| self.heights[lower_edge..] != heights[lower_edge..]
			|| self
				.heights
				.chunks_exact(width)
				.zip(heights.chunks_exact(width))
				.any(|(prior, next)| prior[0] != next[0] || prior[width - 1] != next[width - 1])
		{
			return Err("Watershed output must preserve the selected grid's outer heights".into());
		}
		let mut changes = Vec::new();
		for (id, prior) in &self.tiles {
			let [x, z] = self.sample_origin(prior);
			let columns = prior.columns as usize;
			let output_rows = || {
				(z..z + prior.rows as usize).map(|row| {
					let index = row * width + x;
					&heights[index..index + columns]
				})
			};
			if prior.heights.chunks_exact(columns).eq(output_rows()) {
				continue;
			}
			let mut tile_heights = Vec::with_capacity(prior.heights.len());
			for (before, after) in prior.heights.chunks_exact(columns).zip(output_rows()) {
				tile_heights.extend(before.iter().zip(after).map(|(&before, &after)| {
					if before == after { before } else { after }
				}));
			}
			let mut tile = prior.as_ref().clone();
			tile.heights = tile_heights.into();
			changes.push(WatershedTileChange {
				previous_asset_id: id.clone(),
				tile,
			});
		}
		Ok(changes)
	}

	fn sample_origin(&self, tile: &TerrainTile) -> [usize; 2] {
		let cell_count = [tile.columns - 1, tile.rows - 1];
		[0, 1].map(|axis| {
			let offset = i64::from(tile.grid[axis]) - i64::from(self.minimum_grid[axis]);
			(offset * i64::from(cell_count[axis])) as usize
		})
	}
}

#[derive(Debug, Clone, PartialEq)]
pub struct WatershedTileChange {
	pub previous_asset_id: AssetId,
	pub tile: TerrainTile,
}

pub(super) fn watershed_dimensions(
	[width, depth]: [i64; 2],
	[tile_columns, tile_rows]: [u32; 2],
) -> Result<(u32, u32, usize), String> {
	let over_limit = || "Watershed tiles exceed the sample lattice limit".to_owned();
	let dimension = |tiles: i64, samples: u32| {
		if tiles < 1 || !(2..=MAX_GRID_SAMPLES_PER_AXIS).contains(&samples) {
			return None;
		}
		tiles
			.checked_mul(i64::from(samples.checked_sub(1)?))?
			.checked_add(1)
			.and_then(|total| u32::try_from(total).ok())
			.filter(|&total| total >= 2)
	};
	let columns = dimension(width, tile_columns).ok_or_else(over_limit)?;
	let rows = dimension(depth, tile_rows).ok_or_else(over_limit)?;
	let samples = (columns as usize)
		.checked_mul(rows as usize)
		.filter(|&samples| samples <= MAX_WATERSHED_SAMPLES)
		.ok_or_else(over_limit)?;
	Ok((columns, rows, samples))
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::terrain::{ThermalErosionSettings, thermal_erode};

	fn id(number: usize) -> AssetId {
		AssetId::new(format!("b18a5457-dcfe-4088-a766-{number:012x}")).unwrap()
	}

	fn tile(grid: [i32; 2], number: usize) -> (AssetId, Arc<TerrainTile>) {
		(
			id(number),
			Arc::new(TerrainTile {
				terrain_id: id(100),
				grid,
				columns: 3,
				rows: 3,
				cell_size: [2.0, 1.0],
				layers: vec![id(101)],
				heights: [0.0; 9].into(),
				diagonals: [(number % 2) as u8; 4].into(),
				weights: [[255, 0, 0, 0]; 9].into(),
			}),
		)
	}

	#[test]
	fn row_major_mosaic_scatter_preserves_shared_corner_and_source_buffers() {
		let source = [
			tile([-2, 7], 1),
			tile([-1, 7], 2),
			tile([-2, 8], 3),
			tile([-1, 8], 4),
		];
		let selected = vec![
			source[3].clone(),
			source[1].clone(),
			source[0].clone(),
			source[2].clone(),
		];
		let mosaic = WatershedTiles::new(selected).unwrap();
		assert_eq!(mosaic.minimum_tile_grid(), [-2, 7]);
		assert_eq!(mosaic.terrain_id(), &id(100));
		assert_eq!((mosaic.grid().columns, mosaic.grid().rows), (5, 5));
		assert_eq!(mosaic.grid().cell_size, [2.0, 1.0]);
		assert!(
			mosaic
				.changed_tiles(mosaic.grid().heights)
				.unwrap()
				.is_empty()
		);
		for ((id, tile), (source_id, source_tile)) in mosaic.tiles().iter().zip(&source) {
			assert_eq!(id, source_id);
			assert!(Arc::ptr_eq(tile, source_tile));
		}

		let mut output = mosaic.grid().heights.to_vec();
		output[12] = 4.0;
		let changes = mosaic.changed_tiles(&output).unwrap();
		let mut next = Vec::new();
		for (index, (change, (source_id, source_tile))) in changes.iter().zip(&source).enumerate() {
			assert_eq!(&change.previous_asset_id, source_id);
			assert_eq!(change.tile.grid, source_tile.grid);
			assert_eq!(change.tile.heights[[8, 6, 2, 0][index]], 4.0);
			assert!(Arc::ptr_eq(&change.tile.weights, &source_tile.weights));
			assert!(Arc::ptr_eq(&change.tile.diagonals, &source_tile.diagonals));
			assert!(source_tile.heights.iter().all(|&height| height == 0.0));
			next.push((id(index + 20), Arc::new(change.tile.clone())));
		}
		assert_eq!(next.len(), 4);
		assert_eq!(WatershedTiles::new(next).unwrap().grid().heights, output);
	}

	#[test]
	fn erosion_updates_both_sides_of_an_internal_edge_and_freezes_outer_samples() {
		let (left_id, mut left) = tile([0, 0], 1);
		let (right_id, mut right) = tile([1, 0], 2);
		Arc::make_mut(&mut Arc::make_mut(&mut left).heights)[5] = 8.0;
		Arc::make_mut(&mut Arc::make_mut(&mut right).heights)[3] = 8.0;
		let mosaic = WatershedTiles::new(vec![(left_id, left), (right_id, right)]).unwrap();
		let mut output = thermal_erode(
			mosaic.grid(),
			ThermalErosionSettings {
				talus_degrees: 0.0,
				strength: 1.0,
				iterations: 1,
			},
			|| false,
		)
		.unwrap();
		let changes = mosaic.changed_tiles(&output).unwrap();
		assert_eq!(changes.len(), 2);
		assert_eq!(changes[0].tile.heights[5], 6.0);
		assert_eq!(changes[1].tile.heights[3], 6.0);
		assert_eq!(changes[0].tile.heights[4], 1.0);
		assert_eq!(changes[1].tile.heights[4], 1.0);
		output[0] = 1.0;
		assert!(mosaic.changed_tiles(&output).is_err());
		output[0] = 0.0;
		output[7] = f32::NAN;
		assert!(mosaic.changed_tiles(&output).is_err());
	}

	#[test]
	fn incomplete_mixed_and_inconsistent_tile_inputs_are_rejected() {
		let left = tile([0, 0], 1);
		assert!(WatershedTiles::new(vec![]).is_err());
		assert!(WatershedTiles::new(vec![left.clone(), tile([2, 0], 2)]).is_err());
		assert!(WatershedTiles::new(vec![left.clone(), tile([1, 0], 1)]).is_err());
		assert!(WatershedTiles::new(vec![left.clone(), tile([i32::MAX, i32::MAX], 2)]).is_err());
		let (other_id, mut other) = tile([1, 0], 2);
		Arc::make_mut(&mut other).terrain_id = id(102);
		assert!(WatershedTiles::new(vec![left.clone(), (other_id, other)]).is_err());
		let (other_id, mut other) = tile([1, 0], 2);
		Arc::make_mut(&mut Arc::make_mut(&mut other).heights)[3] = 1.0;
		assert!(WatershedTiles::new(vec![left, (other_id, other)]).is_err());
	}
}
