//! Authored terrain tile data shared by mesh, collision, and packaging adapters.
use std::{collections::BTreeMap, sync::Arc};

use crate::{
	asset_catalog::AssetId,
	collider::{ColliderInteraction, HeightfieldData},
};

mod brush;
pub use brush::{TerrainBrush, TerrainBrushOperation, TerrainStamp, stamp};
mod picking;
pub use picking::TerrainPickSurface;
mod drainage_asset;
pub use drainage_asset::{
	DRAINAGE_ASSET_SUFFIX, DrainageAsset, DrainageLayout, DrainageSource, MAX_DRAINAGE_ASSET_BYTES,
};
mod watershed;
pub use watershed::{
	DrainageDirection, DrainageField, MAX_DRAINAGE_OUTLETS, MAX_THERMAL_ITERATIONS,
	MAX_WATERSHED_SAMPLES, ThermalErosionSettings, WatershedGrid, compute_drainage, thermal_erode,
	validate_thermal_work,
};
mod watershed_tiles;
pub use watershed_tiles::{MAX_WATERSHED_TILES, WatershedTileChange, WatershedTiles};

pub const TERRAIN_TILE_SUFFIX: &str = ".terrain-tile";
pub const MAX_TERRAIN_TILE_BYTES: usize = 10 * 1024 * 1024;
pub const MAX_TERRAIN_TILE_LAYERS: usize = 4;

const MAGIC: &[u8; 4] = b"GETT";
const VERSION: u16 = 1;
const ASSET_ID_BYTES: usize = 36;
const HEADER_BYTES: usize = MAGIC.len() + 2 + ASSET_ID_BYTES + 8 + 8 + 8 + 1;
const BYTES_PER_SAMPLE: usize = 4 + MAX_TERRAIN_TILE_LAYERS;
const MAX_GRID_SAMPLES_PER_AXIS: u32 = 1025;
pub(crate) const MIN_TERRAIN_TILE_BYTES: usize = HEADER_BYTES + 4 * BYTES_PER_SAMPLE + 1;

/// A regular local XZ grid. The terrain identity and grid coordinate identify
/// the editable tile across catalog revisions. An authored placement owns its
/// world transform.
#[derive(Debug, Clone, PartialEq)]
pub struct TerrainTile {
	pub terrain_id: AssetId,
	pub grid: [i32; 2],
	pub columns: u32,
	pub rows: u32,
	pub cell_size: [f32; 2],
	/// Ordered paint layers. An empty list selects the implicit neutral layer.
	pub layers: Vec<AssetId>,
	/// Row-major +X then +Z, in local height units.
	pub heights: Arc<[f32]>,
	/// One byte per cell in row-major order, using the heightfield convention.
	pub diagonals: Arc<[u8]>,
	/// Four bytes per sample totaling 255, with zeros in unused channels.
	pub weights: Arc<[[u8; MAX_TERRAIN_TILE_LAYERS]]>,
}

impl TerrainTile {
	/// Decode the versioned little-endian record after checking the declared
	/// shape and exact payload size. IDs use their canonical UUID text.
	pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
		if !(MIN_TERRAIN_TILE_BYTES..=MAX_TERRAIN_TILE_BYTES).contains(&bytes.len()) {
			return Err("Terrain tile file size is outside its byte limits".into());
		}
		let mut input = bytes;
		if &read_array::<4>(&mut input)? != MAGIC {
			return Err("Invalid terrain tile magic".into());
		}
		if u16::from_le_bytes(read_array(&mut input)?) != VERSION {
			return Err("Unsupported terrain tile version".into());
		}
		let terrain_id = read_asset_id(&mut input)?;
		let grid = [
			i32::from_le_bytes(read_array(&mut input)?),
			i32::from_le_bytes(read_array(&mut input)?),
		];
		let columns = u32::from_le_bytes(read_array(&mut input)?);
		let rows = u32::from_le_bytes(read_array(&mut input)?);
		let cell_size = [
			f32::from_le_bytes(read_array(&mut input)?),
			f32::from_le_bytes(read_array(&mut input)?),
		];
		let [layer_count] = read_array(&mut input)?;
		let layer_count = usize::from(layer_count);
		let shape = TileShape::new(columns, rows)?;
		if bytes.len() != shape.encoded_size(layer_count)? {
			return Err("Terrain tile payload size does not match its header".into());
		}
		let mut layers = Vec::with_capacity(layer_count);
		for _ in 0..layer_count {
			layers.push(read_asset_id(&mut input)?);
		}
		let mut heights = Vec::with_capacity(shape.samples);
		for _ in 0..shape.samples {
			heights.push(f32::from_le_bytes(read_array(&mut input)?));
		}
		let (diagonals, weight_bytes) = input
			.split_at_checked(shape.cells)
			.ok_or("Terrain tile diagonals are truncated")?;
		let weights = weight_bytes.as_chunks::<MAX_TERRAIN_TILE_LAYERS>().0;
		let tile = Self {
			terrain_id,
			grid,
			columns,
			rows,
			cell_size,
			layers,
			heights: heights.into(),
			diagonals: diagonals.into(),
			weights: weights.into(),
		};
		tile.validate()?;
		Ok(tile)
	}

	/// Encode the validated record without filesystem or catalog side effects.
	pub fn to_bytes(&self) -> Result<Vec<u8>, String> {
		self.validate()?;
		let shape = TileShape::new(self.columns, self.rows)?;
		let mut bytes = Vec::with_capacity(shape.encoded_size(self.layers.len())?);
		bytes.extend_from_slice(MAGIC);
		bytes.extend_from_slice(&VERSION.to_le_bytes());
		bytes.extend_from_slice(self.terrain_id.as_str().as_bytes());
		for coordinate in self.grid {
			bytes.extend_from_slice(&coordinate.to_le_bytes());
		}
		bytes.extend_from_slice(&self.columns.to_le_bytes());
		bytes.extend_from_slice(&self.rows.to_le_bytes());
		for spacing in self.cell_size {
			bytes.extend_from_slice(&spacing.to_le_bytes());
		}
		bytes.push(self.layers.len() as u8);
		for layer in &self.layers {
			bytes.extend_from_slice(layer.as_str().as_bytes());
		}
		for height in self.heights.iter() {
			bytes.extend_from_slice(&height.to_le_bytes());
		}
		bytes.extend_from_slice(&self.diagonals);
		bytes.extend_from_slice(self.weights.as_flattened());
		Ok(bytes)
	}

	pub fn validate(&self) -> Result<(), String> {
		self.heightfield(45.0, ColliderInteraction::default())?;
		if self.layers.len() > MAX_TERRAIN_TILE_LAYERS
			|| self
				.layers
				.iter()
				.enumerate()
				.any(|(index, layer)| self.layers[..index].contains(layer))
		{
			return Err("Terrain tile needs at most four distinct texture layers".into());
		}
		let used = self.layers.len().max(1);
		if self.weights.len() != self.heights.len()
			|| self.weights.iter().any(|weight| {
				weight.iter().copied().map(u16::from).sum::<u16>() != 255
					|| weight[used..].iter().any(|&value| value != 0)
			}) {
			return Err(
				"Terrain tile requires normalized weights with unused layers set to zero".into(),
			);
		}
		Ok(())
	}

	/// Use the tile's own sample and diagonal buffers as local collision geometry.
	pub fn heightfield(
		&self,
		max_walkable_slope_degrees: f32,
		interaction: ColliderInteraction,
	) -> Result<HeightfieldData, String> {
		let shape = TileShape::new(self.columns, self.rows)?;
		if self.diagonals.len() != shape.cells {
			return Err("Terrain tile requires an explicit diagonal for each cell".into());
		}
		let field = HeightfieldData {
			columns: self.columns,
			rows: self.rows,
			cell_size: self.cell_size,
			offset: [0.0; 3],
			heights: Arc::clone(&self.heights),
			diagonals: Arc::clone(&self.diagonals),
			max_walkable_slope_degrees,
			interaction,
		};
		field.validate()?;
		if !(self.cell_size[0] * (self.columns - 1) as f32).is_finite()
			|| !(self.cell_size[1] * (self.rows - 1) as f32).is_finite()
		{
			return Err("Terrain tile extents must be finite".into());
		}
		Ok(field)
	}

	/// Position of a sample in tile-local coordinates.
	pub fn sample_position(&self, x: u32, z: u32) -> Option<[f32; 3]> {
		if x >= self.columns || z >= self.rows {
			return None;
		}
		let index = z.checked_mul(self.columns)?.checked_add(x)? as usize;
		let position = [
			x as f32 * self.cell_size[0],
			*self.heights.get(index)?,
			z as f32 * self.cell_size[1],
		];
		position
			.iter()
			.all(|component| component.is_finite())
			.then_some(position)
	}

	/// Upward-facing triangles, indexed into the row-major sample buffer.
	pub fn cell_triangles(&self, x: u32, z: u32) -> Option<[[u32; 3]; 2]> {
		if self.diagonals.is_empty() {
			return None;
		}
		crate::collider::grid_cell_triangles(
			self.columns,
			self.rows,
			&self.heights,
			&self.diagonals,
			x,
			z,
		)
	}

	fn matches_sample(
		&self,
		coordinate: [u32; 2],
		other: &Self,
		other_coordinate: [u32; 2],
	) -> bool {
		let [x, z] = coordinate;
		let [other_x, other_z] = other_coordinate;
		let sample = (z * self.columns + x) as usize;
		let other_sample = (other_z * other.columns + other_x) as usize;
		self.heights[sample] == other.heights[other_sample]
			&& self.weights[sample] == other.weights[other_sample]
	}
}

struct TileShape {
	samples: usize,
	cells: usize,
}

impl TileShape {
	fn new(columns: u32, rows: u32) -> Result<Self, String> {
		if !(2..=MAX_GRID_SAMPLES_PER_AXIS).contains(&columns)
			|| !(2..=MAX_GRID_SAMPLES_PER_AXIS).contains(&rows)
		{
			return Err("Terrain tile needs 2 to 1025 samples on each axis".into());
		}
		// Bounds above keep these products below 2^21 on supported targets.
		Ok(Self {
			samples: (columns * rows) as usize,
			cells: ((columns - 1) * (rows - 1)) as usize,
		})
	}

	fn encoded_size(&self, layers: usize) -> Result<usize, String> {
		if layers > MAX_TERRAIN_TILE_LAYERS {
			return Err("Terrain tile layer count exceeds four".into());
		}
		let size =
			HEADER_BYTES + layers * ASSET_ID_BYTES + self.samples * BYTES_PER_SAMPLE + self.cells;
		if size > MAX_TERRAIN_TILE_BYTES {
			return Err("Terrain tile exceeds its byte budget".into());
		}
		Ok(size)
	}
}

/// Validate tile keys, layout, and shared samples within one authored scene.
/// Terrain identities partition independent grids.
pub fn validate_terrain_tiles<'a>(
	tiles: impl IntoIterator<Item = &'a TerrainTile>,
) -> Result<(), String> {
	let mut placed = BTreeMap::new();
	let mut layouts = BTreeMap::<&AssetId, &TerrainTile>::new();
	for tile in tiles {
		tile.validate()?;
		let layout = *layouts.entry(&tile.terrain_id).or_insert(tile);
		if tile.columns != layout.columns
			|| tile.rows != layout.rows
			|| tile.cell_size != layout.cell_size
			|| tile.layers != layout.layers
		{
			return Err(
				"Tiles in one terrain require matching grid dimensions, spacing, and layers".into(),
			);
		}
		if placed.insert((&tile.terrain_id, tile.grid), tile).is_some() {
			return Err("Terrain has more than one tile at a grid coordinate".into());
		}
	}
	for ((identity, [x, z]), tile) in &placed {
		let neighbor = |dx, dz| placed.get(&(*identity, [x.checked_add(dx)?, z.checked_add(dz)?]));
		let max_x = tile.columns - 1;
		let max_z = tile.rows - 1;
		let east_matches = neighbor(1, 0).is_none_or(|east| {
			(0..tile.rows)
				.all(|sample_z| tile.matches_sample([max_x, sample_z], east, [0, sample_z]))
		});
		let south_matches = neighbor(0, 1).is_none_or(|south| {
			(0..tile.columns)
				.all(|sample_x| tile.matches_sample([sample_x, max_z], south, [sample_x, 0]))
		});
		let corners_match = neighbor(1, 1)
			.is_none_or(|diagonal| tile.matches_sample([max_x, max_z], diagonal, [0, 0]))
			&& neighbor(-1, 1)
				.is_none_or(|diagonal| tile.matches_sample([0, max_z], diagonal, [max_x, 0]));
		if !(east_matches && south_matches && corners_match) {
			return Err(format!(
				"Terrain tile ({x}, {z}) has inconsistent shared heights or paint weights"
			));
		}
	}
	Ok(())
}

fn read_array<const N: usize>(input: &mut &[u8]) -> Result<[u8; N], String> {
	let (bytes, rest) = input
		.split_first_chunk::<N>()
		.ok_or("Terrain tile is truncated")?;
	*input = rest;
	Ok(*bytes)
}

fn read_asset_id(input: &mut &[u8]) -> Result<AssetId, String> {
	let bytes = read_array::<ASSET_ID_BYTES>(input)?;
	let id = std::str::from_utf8(&bytes).map_err(|_| "Terrain tile has an invalid asset ID")?;
	AssetId::new(id)
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::asset_catalog::{AssetCatalog, AssetKind, PersistentAsset};

	fn id(number: usize) -> AssetId {
		AssetId::new(format!("54bfcd7b-e9b7-430d-aee0-{number:012x}")).unwrap()
	}

	fn tile(grid: [i32; 2], heights: [f32; 4]) -> TerrainTile {
		TerrainTile {
			terrain_id: id(1),
			grid,
			columns: 2,
			rows: 2,
			cell_size: [2.0, 1.5],
			layers: Vec::new(),
			heights: heights.into(),
			diagonals: [0].into(),
			weights: [[255, 0, 0, 0]; 4].into(),
		}
	}

	#[test]
	fn tile_bytes_round_trip_and_collision_uses_the_render_samples() {
		let mut source = tile([-2, 7], [0.0, 0.0, 0.0, 1.0]);
		source.layers = vec![id(2), id(3)];
		source.weights = [[127, 128, 0, 0]; 4].into();
		let bytes = source.to_bytes().unwrap();
		assert_eq!(&bytes[..6], b"GETT\x01\x00");
		assert_eq!(bytes.len(), MIN_TERRAIN_TILE_BYTES + 2 * ASSET_ID_BYTES);
		let mut decoded = TerrainTile::from_bytes(&bytes).unwrap();
		assert_eq!(decoded, source);
		assert_eq!(decoded.to_bytes().unwrap(), bytes);
		assert_eq!(decoded.sample_position(1, 1), Some([2.0, 1.0, 1.5]));
		assert!(decoded.sample_position(2, 0).is_none());
		for (diagonal, indices) in [(0, [[0, 2, 3], [0, 3, 1]]), (1, [[0, 2, 1], [1, 2, 3]])] {
			decoded.diagonals = [diagonal].into();
			let field = decoded
				.heightfield(50.0, ColliderInteraction::default())
				.unwrap();
			assert!(Arc::ptr_eq(&decoded.heights, &field.heights));
			assert!(Arc::ptr_eq(&decoded.diagonals, &field.diagonals));
			assert_eq!(field.offset, [0.0; 3]);
			assert_eq!(decoded.cell_triangles(0, 0), Some(indices));
			assert_eq!(decoded.cell_triangles(1, 0), None);
			for triangle in indices {
				let [a, b, c] = triangle.map(|index| {
					glam::Vec3::from_array(decoded.sample_position(index % 2, index / 2).unwrap())
				});
				assert!((b - a).cross(c - a).y > 0.0);
			}
		}
	}

	#[test]
	fn malformed_tile_records_fail_before_they_can_be_used() {
		let valid = tile([0, 0], [0.0; 4]).to_bytes().unwrap();
		for offset in [0, 4, HEADER_BYTES - 1, HEADER_BYTES + 16] {
			let mut malformed = valid.clone();
			malformed[offset] = 255;
			assert!(TerrainTile::from_bytes(&malformed).is_err());
		}
		let mut oversized_grid = valid.clone();
		let columns_start = MAGIC.len() + 2 + ASSET_ID_BYTES + 8;
		oversized_grid[columns_start..columns_start + 4].copy_from_slice(&u32::MAX.to_le_bytes());
		assert!(TerrainTile::from_bytes(&oversized_grid).is_err());
		let mut nonfinite = valid.clone();
		nonfinite[HEADER_BYTES..HEADER_BYTES + 4].copy_from_slice(&f32::NAN.to_le_bytes());
		assert!(TerrainTile::from_bytes(&nonfinite).is_err());
		let mut trailing = valid.clone();
		trailing.push(0);
		assert!(TerrainTile::from_bytes(&trailing).is_err());
		assert!(TerrainTile::from_bytes(&valid[..valid.len() - 1]).is_err());
		let mut invalid_paint = valid;
		let last = invalid_paint.last_mut().unwrap();
		*last = 1;
		assert!(TerrainTile::from_bytes(&invalid_paint).is_err());
		let mut invalid_source = tile([0, 0], [0.0; 4]);
		invalid_source.weights = [[254, 1, 0, 0]; 4].into();
		assert!(invalid_source.to_bytes().is_err());
		invalid_source.layers = vec![id(2), id(2)];
		assert!(invalid_source.to_bytes().is_err());
	}

	#[test]
	fn terrain_checks_borders_and_corners_without_requiring_connected_tiles() {
		let mut west = tile([0, 0], [0.0, 1.0, 2.0, 3.0]);
		let mut east = tile([1, 0], [1.0, 4.0, 3.0, 5.0]);
		let south = tile([0, 1], [2.0, 3.0, 6.0, 7.0]);
		let mut southeast = tile([1, 1], [3.0, 5.0, 7.0, 8.0]);
		assert!(validate_terrain_tiles([&southeast, &east, &south, &west]).is_ok());
		assert!(validate_terrain_tiles([&west, &west]).is_err());
		southeast.heights = [0.0; 4].into();
		assert!(validate_terrain_tiles([&west, &southeast]).is_err());
		for tile in [&mut west, &mut east] {
			tile.layers = vec![id(2), id(3)];
		}
		Arc::make_mut(&mut east.weights)[2] = [254, 1, 0, 0];
		assert!(validate_terrain_tiles([&west, &east]).is_err());
		east.terrain_id = id(4);
		east.cell_size = [1.0; 2];
		assert!(validate_terrain_tiles([&west, &east]).is_ok());
	}

	#[test]
	fn terrain_catalog_revisions_remain_immutable_and_layers_are_textures() {
		let make_asset = |id, path: &str, kind| PersistentAsset {
			id,
			path: path.into(),
			kind,
			aliases: Vec::new(),
			revision: 1,
			fingerprint: "0".repeat(64),
			bytes: MIN_TERRAIN_TILE_BYTES as u64,
			source_path: None,
			meshes: Vec::new(),
			dependencies: Vec::new(),
		};
		let layer = make_asset(id(2), "textures/soil.png", AssetKind::Texture);
		let model = make_asset(id(3), "models/rock.glb", AssetKind::Model);
		let mut tile = make_asset(id(4), "terrain/tile.terrain-tile", AssetKind::TerrainTile);
		tile.dependencies.push(layer.id.clone());
		let mut catalog = AssetCatalog {
			assets: vec![layer, model],
			..AssetCatalog::default()
		};
		catalog.replace(tile.clone()).unwrap();
		assert_eq!(
			AssetCatalog::from_json(&catalog.to_json().unwrap()).unwrap(),
			catalog
		);
		let mut changed = tile.clone();
		changed.fingerprint = "1".repeat(64);
		assert!(catalog.replace(changed.clone()).is_err());
		assert_eq!(catalog.by_id(&tile.id), Some(&tile));
		changed.id = id(5);
		changed.path = "terrain/tile-2.terrain-tile".into();
		catalog.replace(changed.clone()).unwrap();
		changed.id = id(6);
		changed.path = "terrain/tile-3.terrain-tile".into();
		changed.dependencies = vec![id(3)];
		assert!(catalog.replace(changed).is_err());
	}
}
