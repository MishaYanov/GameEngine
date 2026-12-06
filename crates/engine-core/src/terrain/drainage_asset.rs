//! Versioned metadata and storage for a derived watershed flow field.

use std::collections::HashSet;

use super::{
	ASSET_ID_BYTES, DrainageDirection, DrainageField, MAX_DRAINAGE_OUTLETS, MAX_WATERSHED_SAMPLES,
	MAX_WATERSHED_TILES, ThermalErosionSettings,
	watershed::{normalized_moisture, validate_thermal_settings},
	watershed_tiles::watershed_dimensions,
};
use crate::asset_catalog::AssetId;

pub const DRAINAGE_ASSET_SUFFIX: &str = ".terrain-drainage";
pub const MAX_DRAINAGE_ASSET_BYTES: usize = HEADER_BYTES
	+ MAX_WATERSHED_TILES * SOURCE_BYTES
	+ MAX_DRAINAGE_OUTLETS * OUTLET_BYTES
	+ MAX_WATERSHED_SAMPLES * SAMPLE_BYTES;

const MAGIC: &[u8; 4] = b"GEWD";
const VERSION: u16 = 1;
const FINGERPRINT_BYTES: usize = 32;
const SOURCE_BYTES: usize = ASSET_ID_BYTES + FINGERPRINT_BYTES;
const OUTLET_BYTES: usize = 8;
const SAMPLE_BYTES: usize = 5;
const SETTINGS_BYTES: usize = 11;
const HEADER_BYTES: usize = MAGIC.len() + 2 + ASSET_ID_BYTES + 8 * 4 + SETTINGS_BYTES + 4;

/// Shape and placement on the terrain's local sample lattice.
#[derive(Debug, Clone, PartialEq)]
pub struct DrainageLayout {
	pub terrain_id: AssetId,
	pub minimum_tile_grid: [i32; 2],
	pub tile_samples: [u32; 2],
	pub tile_counts: [u32; 2],
	pub cell_size: [f32; 2],
}

impl DrainageLayout {
	fn dimensions(&self) -> Result<DrainageDimensions, String> {
		let [width, depth] = self.tile_counts.map(i64::from);
		let source_count = width
			.checked_mul(depth)
			.and_then(|count| usize::try_from(count).ok())
			.filter(|count| (1..=MAX_WATERSHED_TILES).contains(count))
			.ok_or("Derived drainage exceeds its terrain tile count limit")?;
		for (&start, &count) in self.minimum_tile_grid.iter().zip(&self.tile_counts) {
			if i32::try_from(i64::from(start) + i64::from(count) - 1).is_err() {
				return Err("Derived drainage exceeds the terrain grid coordinate range".into());
			}
		}
		let (columns, rows, samples) = watershed_dimensions([width, depth], self.tile_samples)?;
		for (size, samples) in self.cell_size.into_iter().zip(self.tile_samples) {
			if !size.is_finite() || size <= 0.0 || !(size * (samples - 1) as f32).is_finite() {
				return Err(
					"Derived drainage requires finite tile spans and positive spacing".into(),
				);
			}
		}
		Ok(DrainageDimensions {
			columns,
			rows,
			samples,
			source_count,
		})
	}
}

/// Exact catalog fingerprint for one immutable source tile revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrainageSource {
	pub asset_id: AssetId,
	pub fingerprint: [u8; FINGERPRINT_BYTES],
}

impl DrainageSource {
	pub fn new(asset_id: AssetId, fingerprint: &str) -> Result<Self, String> {
		let hex = fingerprint.as_bytes();
		let invalid = || "Derived drainage needs a hexadecimal SHA-256 fingerprint".to_owned();
		if hex.len() != FINGERPRINT_BYTES * 2 {
			return Err(invalid());
		}
		let mut digest = [0; FINGERPRINT_BYTES];
		for (byte, pair) in digest.iter_mut().zip(hex.as_chunks::<2>().0) {
			let high = hex_digit(pair[0]).ok_or_else(invalid)?;
			let low = hex_digit(pair[1]).ok_or_else(invalid)?;
			*byte = (high << 4) | low;
		}
		Ok(Self {
			asset_id,
			fingerprint: digest,
		})
	}
}

#[derive(Debug, Clone, PartialEq)]
pub struct DrainageAsset {
	pub layout: DrainageLayout,
	/// Tile revisions in row-major order starting at minimum_tile_grid.
	pub sources: Vec<DrainageSource>,
	pub erosion: Option<ThermalErosionSettings>,
	/// Explicit outlet samples in row-major order in the joined lattice.
	pub outlets: Vec<[u32; 2]>,
	pub field: DrainageField,
}

impl DrainageAsset {
	pub fn new(
		layout: DrainageLayout,
		sources: Vec<DrainageSource>,
		erosion: Option<ThermalErosionSettings>,
		mut outlets: Vec<[u32; 2]>,
		field: DrainageField,
	) -> Result<Self, String> {
		if outlets.len() > MAX_DRAINAGE_OUTLETS {
			return Err("Derived drainage exceeds its outlet limit".into());
		}
		outlets.sort_unstable_by_key(|&[x, z]| [z, x]);
		let asset = Self {
			layout,
			sources,
			erosion,
			outlets,
			field,
		};
		asset.validate()?;
		Ok(asset)
	}

	/// Match the current terrain and exact fingerprints before using moisture.
	pub fn matches_source(&self, layout: &DrainageLayout, sources: &[DrainageSource]) -> bool {
		self.layout == *layout && self.sources.as_slice() == sources
	}

	pub fn to_bytes(&self) -> Result<Vec<u8>, String> {
		let dimensions = self.validate()?;
		let mut bytes = Vec::with_capacity(dimensions.encoded_size(self.outlets.len())?);
		bytes.extend_from_slice(MAGIC);
		bytes.extend_from_slice(&VERSION.to_le_bytes());
		bytes.extend_from_slice(self.layout.terrain_id.as_str().as_bytes());
		for value in self.layout.minimum_tile_grid {
			bytes.extend_from_slice(&value.to_le_bytes());
		}
		for value in self
			.layout
			.tile_samples
			.into_iter()
			.chain(self.layout.tile_counts)
		{
			bytes.extend_from_slice(&value.to_le_bytes());
		}
		for value in self.layout.cell_size {
			bytes.extend_from_slice(&value.to_le_bytes());
		}
		if let Some(erosion) = self.erosion {
			bytes.push(1);
			bytes.extend_from_slice(&erosion.talus_degrees.to_le_bytes());
			bytes.extend_from_slice(&erosion.strength.to_le_bytes());
			bytes.extend_from_slice(&erosion.iterations.to_le_bytes());
		} else {
			bytes.extend_from_slice(&[0; SETTINGS_BYTES]);
		}
		bytes.extend_from_slice(&(self.outlets.len() as u32).to_le_bytes());
		for source in &self.sources {
			bytes.extend_from_slice(source.asset_id.as_str().as_bytes());
			bytes.extend_from_slice(&source.fingerprint);
		}
		for outlet in &self.outlets {
			for value in outlet {
				bytes.extend_from_slice(&value.to_le_bytes());
			}
		}
		bytes.extend(
			self.field
				.directions
				.iter()
				.map(|&direction| direction as u8),
		);
		for &value in &self.field.accumulation {
			bytes.extend_from_slice(&value.to_le_bytes());
		}
		Ok(bytes)
	}

	pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
		if !(HEADER_BYTES..=MAX_DRAINAGE_ASSET_BYTES).contains(&bytes.len()) {
			return Err("Derived drainage file size is outside its byte limit".into());
		}
		let mut data = bytes;
		if &read::<4>(&mut data)? != MAGIC || u16::from_le_bytes(read(&mut data)?) != VERSION {
			return Err("Unsupported derived drainage asset format".into());
		}
		let layout = DrainageLayout {
			terrain_id: read_id(&mut data)?,
			minimum_tile_grid: [
				i32::from_le_bytes(read(&mut data)?),
				i32::from_le_bytes(read(&mut data)?),
			],
			tile_samples: [
				u32::from_le_bytes(read(&mut data)?),
				u32::from_le_bytes(read(&mut data)?),
			],
			tile_counts: [
				u32::from_le_bytes(read(&mut data)?),
				u32::from_le_bytes(read(&mut data)?),
			],
			cell_size: [
				f32::from_le_bytes(read(&mut data)?),
				f32::from_le_bytes(read(&mut data)?),
			],
		};
		let [has_erosion] = read::<1>(&mut data)?;
		let settings = read::<{ SETTINGS_BYTES - 1 }>(&mut data)?;
		let erosion = match has_erosion {
			0 if settings == [0; SETTINGS_BYTES - 1] => None,
			1 => {
				let mut settings = settings.as_slice();
				Some(ThermalErosionSettings {
					talus_degrees: f32::from_le_bytes(read(&mut settings)?),
					strength: f32::from_le_bytes(read(&mut settings)?),
					iterations: u16::from_le_bytes(read(&mut settings)?),
				})
			}
			_ => return Err("Derived drainage has invalid operation settings".into()),
		};
		let outlet_count = u32::from_le_bytes(read(&mut data)?) as usize;
		let dimensions = layout.dimensions()?;
		if bytes.len() != dimensions.encoded_size(outlet_count)? {
			return Err("Derived drainage payload length does not match its header".into());
		}
		let mut sources = Vec::with_capacity(dimensions.source_count);
		for _ in 0..dimensions.source_count {
			sources.push(DrainageSource {
				asset_id: read_id(&mut data)?,
				fingerprint: read(&mut data)?,
			});
		}
		let mut outlets = Vec::with_capacity(outlet_count);
		for _ in 0..outlet_count {
			outlets.push([
				u32::from_le_bytes(read(&mut data)?),
				u32::from_le_bytes(read(&mut data)?),
			]);
		}
		let (encoded_directions, counts) = data.split_at(dimensions.samples);
		let directions = encoded_directions
			.iter()
			.map(|&code| {
				DrainageDirection::from_code(code).ok_or("Invalid derived drainage direction")
			})
			.collect::<Result<Vec<_>, _>>()?;
		let accumulation: Vec<_> = counts
			.as_chunks::<4>()
			.0
			.iter()
			.map(|&bytes| u32::from_le_bytes(bytes))
			.collect();
		let maximum = validate_accumulation(&accumulation, dimensions.samples)?;
		let moisture = accumulation
			.iter()
			.map(|&value| normalized_moisture(value, maximum))
			.collect();
		let asset = Self {
			layout,
			sources,
			erosion,
			outlets,
			field: DrainageField {
				columns: dimensions.columns,
				rows: dimensions.rows,
				directions,
				accumulation,
				moisture,
			},
		};
		asset.validate()?;
		Ok(asset)
	}

	fn validate(&self) -> Result<DrainageDimensions, String> {
		let dimensions = self.layout.dimensions()?;
		if self.sources.len() != dimensions.source_count
			|| self
				.sources
				.iter()
				.map(|source| &source.asset_id)
				.collect::<HashSet<_>>()
				.len() != self.sources.len()
		{
			return Err(
				"Derived drainage requires distinct source revisions for every tile".into(),
			);
		}
		if let Some(erosion) = self.erosion {
			validate_thermal_settings(dimensions.samples, erosion)?;
		}
		dimensions.encoded_size(self.outlets.len())?;
		validate_outlets(&self.outlets, dimensions)?;
		validate_flow(&self.field, &self.outlets, dimensions)?;
		Ok(dimensions)
	}
}

#[derive(Clone, Copy)]
struct DrainageDimensions {
	columns: u32,
	rows: u32,
	samples: usize,
	source_count: usize,
}

impl DrainageDimensions {
	fn encoded_size(self, outlets: usize) -> Result<usize, String> {
		if outlets > MAX_DRAINAGE_OUTLETS.min(2 * (self.columns as usize + self.rows as usize) - 4)
		{
			return Err("Derived drainage exceeds its outlet limit".into());
		}
		Ok(HEADER_BYTES
			+ self.source_count * SOURCE_BYTES
			+ outlets * OUTLET_BYTES
			+ self.samples * SAMPLE_BYTES)
	}
}

fn validate_outlets(outlets: &[[u32; 2]], dimensions: DrainageDimensions) -> Result<(), String> {
	let DrainageDimensions { columns, rows, .. } = dimensions;
	let mut previous = None;
	for &[x, z] in outlets {
		if x >= columns
			|| z >= rows
			|| (x != 0 && x != columns - 1 && z != 0 && z != rows - 1)
			|| previous.is_some_and(|coordinate| coordinate >= [z, x])
		{
			return Err("Derived drainage needs distinct outer outlets in row-major order".into());
		}
		previous = Some([z, x]);
	}
	Ok(())
}

fn validate_flow(
	field: &DrainageField,
	outlets: &[[u32; 2]],
	dimensions: DrainageDimensions,
) -> Result<(), String> {
	let DrainageDimensions {
		columns,
		rows,
		samples,
		..
	} = dimensions;
	if field.columns != columns
		|| field.rows != rows
		|| field.directions.len() != samples
		|| field.moisture.len() != samples
	{
		return Err("Derived drainage data does not match the declared lattice".into());
	}
	let maximum = validate_accumulation(&field.accumulation, samples)?;
	let stride = columns as usize;
	let mut expected = vec![1u32; samples];
	let mut outlets = outlets.iter().peekable();
	for (index, &direction) in field.directions.iter().enumerate() {
		let [x, z] = [index % stride, index / stride];
		let listed_outlet = outlets
			.peek()
			.is_some_and(|&&[ox, oz]| [ox, oz] == [x as u32, z as u32]);
		if listed_outlet != (direction == DrainageDirection::Outlet) {
			return Err("Derived drainage direction disagrees with a marked outlet".into());
		}
		if listed_outlet {
			outlets.next();
		}
		if let Some([dx, dz]) = direction.downstream_offset() {
			let x = x.checked_add_signed(dx as isize).filter(|&x| x < stride);
			let z = z
				.checked_add_signed(dz as isize)
				.filter(|&z| z < rows as usize);
			let target = x
				.zip(z)
				.map(|(x, z)| z * stride + x)
				.ok_or("Derived drainage direction leaves the declared lattice")?;
			expected[target] = expected[target]
				.checked_add(field.accumulation[index])
				.ok_or("Derived drainage accumulation overflows")?;
		}
	}
	// Each directed cycle would add a positive count to itself. Applying this
	// equality to every sample verifies both flow conservation and acyclicity.
	if expected != field.accumulation {
		return Err(
			"Derived drainage accumulation does not conserve upstream contributions".into(),
		);
	}
	if field
		.moisture
		.iter()
		.zip(&field.accumulation)
		.any(|(&moisture, &value)| moisture != normalized_moisture(value, maximum))
	{
		return Err("Derived drainage moisture does not match accumulation".into());
	}
	Ok(())
}

fn validate_accumulation(accumulation: &[u32], samples: usize) -> Result<u32, String> {
	if accumulation.len() != samples || accumulation.contains(&0) {
		return Err("Derived drainage needs a positive accumulation per sample".into());
	}
	let maximum = accumulation.iter().copied().max().unwrap_or(0);
	if maximum as usize > samples {
		return Err("Derived drainage accumulation exceeds the sample count".into());
	}
	Ok(maximum)
}

fn hex_digit(byte: u8) -> Option<u8> {
	match byte {
		b'0'..=b'9' => Some(byte - b'0'),
		b'a'..=b'f' => Some(byte - b'a' + 10),
		b'A'..=b'F' => Some(byte - b'A' + 10),
		_ => None,
	}
}

fn read<const N: usize>(input: &mut &[u8]) -> Result<[u8; N], String> {
	let (bytes, rest) = input
		.split_first_chunk::<N>()
		.ok_or("Derived drainage asset is truncated")?;
	*input = rest;
	Ok(*bytes)
}

fn read_id(input: &mut &[u8]) -> Result<AssetId, String> {
	let raw = read::<ASSET_ID_BYTES>(input)?;
	let text = std::str::from_utf8(&raw).map_err(|_| "Derived drainage has an invalid asset ID")?;
	let id = AssetId::new(text)?;
	if id.as_str() != text {
		return Err("Derived drainage asset IDs must use canonical UUID text".into());
	}
	Ok(id)
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::terrain::{WatershedGrid, compute_drainage};

	fn fixture() -> DrainageAsset {
		let heights = [
			4.0, 6.0, 11.0, 6.0, 4.0, 0.0, 5.0, 10.0, 5.0, 0.0, 4.0, 6.0, 11.0, 6.0, 4.0,
		];
		let outlets = vec![[4, 1], [0, 1]];
		let layout = DrainageLayout {
			terrain_id: AssetId::generate(),
			minimum_tile_grid: [-1, 7],
			tile_samples: [3, 3],
			tile_counts: [2, 1],
			cell_size: [1.0, 1.0],
		};
		let field = compute_drainage(
			WatershedGrid {
				columns: 5,
				rows: 3,
				cell_size: layout.cell_size,
				heights: &heights,
			},
			&outlets,
			|| false,
		)
		.unwrap();
		DrainageAsset::new(
			layout,
			vec![
				DrainageSource::new(AssetId::generate(), &"0a".repeat(32)).unwrap(),
				DrainageSource::new(AssetId::generate(), &"B1".repeat(32)).unwrap(),
			],
			Some(ThermalErosionSettings {
				talus_degrees: 20.0,
				strength: 0.5,
				iterations: 3,
			}),
			outlets,
			field,
		)
		.unwrap()
	}

	#[test]
	fn drainage_asset_roundtrips_deterministically_and_invalidates_changed_sources() {
		let asset = fixture();
		let bytes = asset.to_bytes().unwrap();
		assert_eq!(&bytes[..6], b"GEWD\x01\x00");
		assert_eq!(asset.outlets, [[0, 1], [4, 1]]);
		assert_eq!(asset.sources[0].fingerprint, [0x0a; 32]);
		assert_eq!(asset.sources[1].fingerprint, [0xb1; 32]);
		let decoded = DrainageAsset::from_bytes(&bytes).unwrap();
		assert_eq!(decoded, asset);
		assert_eq!(decoded.to_bytes().unwrap(), bytes);
		assert_eq!(decoded.field.accumulation[9], 9);
		assert_eq!(decoded.field.moisture[9], 1.0);
		assert!(decoded.matches_source(&asset.layout, &asset.sources));
		let mut sources = asset.sources.clone();
		sources[1].fingerprint[0] ^= 1;
		assert!(!decoded.matches_source(&asset.layout, &sources));
		let mut sources = asset.sources.clone();
		sources[1].asset_id = AssetId::generate();
		assert!(!decoded.matches_source(&asset.layout, &sources));
		let mut layout = asset.layout.clone();
		layout.minimum_tile_grid[0] += 1;
		assert!(!decoded.matches_source(&layout, &asset.sources));
	}

	#[test]
	fn drainage_asset_rejects_malformed_dimensions_payloads_and_graphs() {
		let asset = fixture();
		let bytes = asset.to_bytes().unwrap();
		assert!(DrainageAsset::from_bytes(&bytes[..bytes.len() - 1]).is_err());
		let mut invalid = bytes.clone();
		invalid.push(0);
		assert!(DrainageAsset::from_bytes(&invalid).is_err());
		let mut invalid = bytes.clone();
		invalid[4] = 9;
		assert!(DrainageAsset::from_bytes(&invalid).is_err());
		let mut invalid = bytes.clone();
		invalid[HEADER_BYTES - 4..HEADER_BYTES].copy_from_slice(&u32::MAX.to_le_bytes());
		assert!(DrainageAsset::from_bytes(&invalid).is_err());
		let source_offset = HEADER_BYTES + SOURCE_BYTES * 2;
		let directions = source_offset + OUTLET_BYTES * asset.outlets.len();
		let mut invalid = bytes.clone();
		invalid[directions] = 200;
		assert!(DrainageAsset::from_bytes(&invalid).is_err());
		invalid[directions] = DrainageDirection::North as u8;
		assert!(DrainageAsset::from_bytes(&invalid).is_err());
		let mut invalid = bytes.clone();
		invalid[directions] = DrainageDirection::East as u8;
		invalid[directions + 1] = DrainageDirection::West as u8;
		assert!(DrainageAsset::from_bytes(&invalid).is_err());
		let mut invalid = bytes.clone();
		invalid[directions + 15..directions + 19].fill(0);
		assert!(DrainageAsset::from_bytes(&invalid).is_err());
		let mut invalid = bytes;
		invalid[source_offset] = 1;
		assert!(DrainageAsset::from_bytes(&invalid).is_err());

		let mut malformed = asset;
		malformed.layout.tile_samples[0] = u32::MAX;
		assert!(malformed.to_bytes().is_err());
		malformed.layout.tile_samples[0] = 3;
		malformed.layout.cell_size[0] = f32::MAX;
		assert!(malformed.to_bytes().is_err());
		assert!(DrainageSource::new(AssetId::generate(), &"é".repeat(32)).is_err());
	}
}
