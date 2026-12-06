//! Versioned diffuse irradiance grids shared by bake, validation, and presentation.

use crate::Bounds3;
use sha2::{Digest, Sha256};

pub mod bake;

pub const PROBE_GRID_SUFFIX: &str = ".probe-grid";
pub const PROBE_BAKE_DIRECTIONS: usize = 64;
pub const MAX_PROBE_GRID_BYTES: usize = HEADER_BYTES + MAX_SAMPLES * RGB_BYTES;
pub const MAX_PROBE_IRRADIANCE: f32 = 64.0;

const MAGIC: &[u8; 4] = b"GEPR";
const VERSION: u16 = 1;
const FINGERPRINT_BYTES: usize = 32;
const RGB_BYTES: usize = 3 * std::mem::size_of::<f32>();
const HEADER_BYTES: usize = MAGIC.len() + 2 + 3 + 2 * RGB_BYTES + FINGERPRINT_BYTES;
const MIN_AXIS_SAMPLES: u8 = 2;
const MAX_AXIS_SAMPLES: u8 = 16;
const MAX_SAMPLES: usize = 4096;

/// A world-space lattice with strictly ordered, distinct sample positions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProbeGridLayout {
	bounds: Bounds3,
	dimensions: [u8; 3],
}

impl ProbeGridLayout {
	pub fn new(min: [f32; 3], max: [f32; 3], dimensions: [u8; 3]) -> Result<Self, String> {
		let bounds = Bounds3::new(min.map(canonical_zero), max.map(canonical_zero))?;
		if dimensions
			.iter()
			.any(|count| !(MIN_AXIS_SAMPLES..=MAX_AXIS_SAMPLES).contains(count))
			|| dimensions.into_iter().map(usize::from).product::<usize>() > MAX_SAMPLES
		{
			return Err("Probe grids need 2–16 samples per axis and at most 4,096 samples".into());
		}
		let layout = Self { bounds, dimensions };
		for (axis, spacing) in layout.spacing().into_iter().enumerate() {
			if !spacing.is_normal() || !spacing.recip().is_normal() || spacing <= 0.0 {
				return Err(
					"Probe grid bounds need positive finite sample spacing on each axis".into(),
				);
			}
			let position = |index: u8| spacing.mul_add(f32::from(index), min[axis]);
			if (1..dimensions[axis]).any(|index| !position(index).is_finite() || position(index - 1) >= position(index)) {
				return Err("Probe grid bounds have indistinguishable sample positions".into());
			}
		}
		Ok(layout)
	}

	pub fn bounds(&self) -> Bounds3 {
		self.bounds
	}

	pub fn dimensions(&self) -> [u8; 3] {
		self.dimensions
	}

	pub fn spacing(&self) -> [f32; 3] {
		let min = self.bounds.min();
		let max = self.bounds.max();
		std::array::from_fn(|axis| (max[axis] - min[axis]) / f32::from(self.dimensions[axis] - 1))
	}

	pub fn sample_count(&self) -> usize {
		self.dimensions.into_iter().map(usize::from).product()
	}

	pub fn position(&self, coordinate: [u8; 3]) -> Option<[f32; 3]> {
		(0..3)
			.all(|axis| coordinate[axis] < self.dimensions[axis])
			.then(|| std::array::from_fn(|axis| self.axis_position(axis, coordinate[axis])))
	}

	fn axis_position(&self, axis: usize, coordinate: u8) -> f32 {
		let min = f64::from(self.bounds.min()[axis]);
		let max = f64::from(self.bounds.max()[axis]);
		let t = f64::from(coordinate) / f64::from(self.dimensions[axis] - 1);
		(min * (1.0 - t) + max * t) as f32
	}
}

/// A tightly packed RGB irradiance grid in linear light. Samples run X, then Y, then Z.
#[derive(Debug, Clone, PartialEq)]
pub struct ProbeGrid {
	layout: ProbeGridLayout,
	source_fingerprint: [u8; FINGERPRINT_BYTES],
	irradiance: Vec<[f32; 3]>,
}

/// An in-bounds interpolated sample and the share used when blending with scene ambient.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProbeGridSample {
	pub irradiance: [f32; 3],
	pub weight: f32,
}

impl ProbeGrid {
	pub fn new(
		layout: ProbeGridLayout,
		source_fingerprint: [u8; FINGERPRINT_BYTES],
		irradiance: Vec<[f32; 3]>,
	) -> Result<Self, String> {
		if irradiance.len() != layout.sample_count() {
			return Err("Probe grid sample count does not match its dimensions".into());
		}
		if irradiance
			.iter()
			.flatten()
			.any(|channel| !(0.0..=MAX_PROBE_IRRADIANCE).contains(channel))
		{
			return Err("Probe irradiance requires finite linear RGB from zero to 64".into());
		}
		Ok(Self {
			layout,
			source_fingerprint,
			irradiance,
		})
	}

	pub fn from_bytes(mut bytes: &[u8]) -> Result<Self, String> {
		if !(HEADER_BYTES..=MAX_PROBE_GRID_BYTES).contains(&bytes.len()) {
			return Err("Probe grid asset is truncated or exceeds its byte limit".into());
		}
		if &read_bytes::<4>(&mut bytes)? != MAGIC
			|| u16::from_le_bytes(read_bytes(&mut bytes)?) != VERSION
		{
			return Err("Unrecognized probe grid asset format or version".into());
		}
		let dimensions = read_bytes(&mut bytes)?;
		let min = decode_rgb(read_bytes(&mut bytes)?);
		let max = decode_rgb(read_bytes(&mut bytes)?);
		let source_fingerprint = read_bytes(&mut bytes)?;
		let layout = ProbeGridLayout::new(min, max, dimensions)?;
		if bytes.len() != layout.sample_count() * RGB_BYTES {
			return Err("Probe grid byte count does not match its dimensions".into());
		}
		let (samples, _) = bytes.as_chunks::<RGB_BYTES>();
		let irradiance = samples.iter().copied().map(decode_rgb).collect();
		Self::new(layout, source_fingerprint, irradiance)
	}

	pub fn to_bytes(&self) -> Vec<u8> {
		let mut bytes = Vec::with_capacity(HEADER_BYTES + self.irradiance.len() * RGB_BYTES);
		bytes.extend_from_slice(MAGIC);
		bytes.extend_from_slice(&VERSION.to_le_bytes());
		bytes.extend_from_slice(&self.layout.dimensions());
		for channel in self
			.layout
			.bounds
			.min()
			.into_iter()
			.chain(self.layout.bounds.max())
		{
			bytes.extend_from_slice(&channel.to_le_bytes());
		}
		bytes.extend_from_slice(&self.source_fingerprint);
		for channel in self.irradiance.iter().flatten() {
			bytes.extend_from_slice(&channel.to_le_bytes());
		}
		bytes
	}

	pub fn layout(&self) -> ProbeGridLayout {
		self.layout
	}

	pub fn source_fingerprint(&self) -> [u8; FINGERPRINT_BYTES] {
		self.source_fingerprint
	}

	pub fn irradiance(&self) -> &[[f32; 3]] {
		&self.irradiance
	}

	/// Sample trilinearly. Fade toward ambient within one lattice interval of the nearest face.
	pub fn sample(&self, point: [f32; 3]) -> Option<ProbeGridSample> {
		let min = self.layout.bounds.min();
		let max = self.layout.bounds.max();
		if (0..3).any(|axis| !(min[axis]..=max[axis]).contains(&point[axis])) {
			return None;
		}
		let dimensions = self.layout.dimensions().map(usize::from);
		let lattice: [f64; 3] = std::array::from_fn(|axis| {
			let offset = f64::from(point[axis]) - f64::from(min[axis]);
			let span = f64::from(max[axis]) - f64::from(min[axis]);
			offset / span * (dimensions[axis] - 1) as f64
		});
		let low = lattice.map(|coordinate| coordinate.floor() as usize);
		let high = std::array::from_fn::<_, 3, _>(|axis| (low[axis] + 1).min(dimensions[axis] - 1));
		let fraction = lattice.map(f64::fract);
		let mut irradiance = [0.0_f64; 3];
		for corner in 0..8 {
			let mut weight = 1.0;
			let [x, y, z] = std::array::from_fn(|axis| {
				if corner & (1 << axis) == 0 {
					weight *= 1.0 - fraction[axis];
					low[axis]
				} else {
					weight *= fraction[axis];
					high[axis]
				}
			});
			let rgb = self.irradiance[x + dimensions[0] * (y + dimensions[1] * z)];
			for (sum, channel) in irradiance.iter_mut().zip(rgb) {
				*sum += f64::from(channel) * weight;
			}
		}
		let edge = lattice
			.into_iter()
			.zip(dimensions)
			.map(|(coordinate, dimension)| coordinate.min((dimension - 1) as f64 - coordinate))
			.fold(1.0, f64::min)
			.clamp(0.0, 1.0);
		Some(ProbeGridSample {
			irradiance: irradiance.map(|channel| channel as f32),
			weight: (edge * edge * (3.0 - 2.0 * edge)) as f32,
		})
	}
}

/// Hash canonical bake records in the order supplied by the bake input collector.
pub struct ProbeBakeHasher(Sha256);

impl ProbeBakeHasher {
	pub fn new(layout: ProbeGridLayout) -> Self {
		let mut hasher = Self(Sha256::new());
		hasher.0.update(b"game-engine.diffuse-probe-bake\0");
		hasher.0.update(VERSION.to_le_bytes());
		hasher
			.0
			.update((PROBE_BAKE_DIRECTIONS as u32).to_le_bytes());
		hasher.0.update(layout.dimensions());
		for channel in layout.bounds.min().into_iter().chain(layout.bounds.max()) {
			hasher.0.update(channel.to_le_bytes());
		}
		hasher
	}

	/// Record labels and byte lengths unambiguously delimit structured input.
	pub fn append(&mut self, label: &str, bytes: &[u8]) {
		self.append_bytes(label.as_bytes());
		self.append_bytes(bytes);
	}

	pub fn finish(self) -> [u8; FINGERPRINT_BYTES] {
		self.0.finalize().into()
	}

	fn append_bytes(&mut self, bytes: &[u8]) {
		self.0.update((bytes.len() as u64).to_le_bytes());
		self.0.update(bytes);
	}
}

fn canonical_zero(value: f32) -> f32 {
	if value == 0.0 { 0.0 } else { value }
}

fn read_bytes<const N: usize>(bytes: &mut &[u8]) -> Result<[u8; N], String> {
	let (head, rest) = bytes
		.split_first_chunk()
		.ok_or("Truncated probe grid field")?;
	*bytes = rest;
	Ok(*head)
}

fn decode_rgb(bytes: [u8; RGB_BYTES]) -> [f32; 3] {
	let (channels, _) = bytes.as_chunks::<4>();
	std::array::from_fn(|axis| f32::from_le_bytes(channels[axis]))
}

#[cfg(test)]
mod tests {
	use super::*;

	fn fixture() -> ProbeGrid {
		let layout = ProbeGridLayout::new([0.0, -2.0, 1.0], [2.0, 4.0, 9.0], [3, 4, 5]).unwrap();
		let [nx, ny, nz] = layout.dimensions();
		let mut values = Vec::with_capacity(layout.sample_count());
		for z in 0..nz {
			for y in 0..ny {
				for x in 0..nx {
					let [x, y, z] = layout.position([x, y, z]).unwrap();
					values.push([x + z, y + 3.0, 10.0 * x]);
				}
			}
		}
		ProbeGrid::new(layout, [9; 32], values).unwrap()
	}

	#[test]
	fn codec_round_trips_volume_and_biggest_grid() {
		let grid = fixture();
		let bytes = grid.to_bytes();
		assert_eq!(&bytes[..9], b"GEPR\x01\x00\x03\x04\x05");
		assert_eq!(ProbeGrid::from_bytes(&bytes).unwrap(), grid);
		let layout = ProbeGridLayout::new([0.0; 3], [1.0; 3], [16; 3]).unwrap();
		let max_grid = ProbeGrid::new(layout, [1; 32], vec![[0.0; 3]; 4096]).unwrap();
		let bytes = max_grid.to_bytes();
		assert_eq!(bytes.len(), MAX_PROBE_GRID_BYTES);
		assert_eq!(ProbeGrid::from_bytes(&bytes).unwrap(), max_grid);
	}

	#[test]
	fn decoder_rejects_bad_dimensions_numbers_and_lengths() {
		let grid = fixture();
		let bytes = grid.to_bytes();
		for (offset, wrong) in [(0, 0), (4, 2), (6, 0), (6, 17)] {
			let mut bad = bytes.clone();
			bad[offset] = wrong;
			assert!(ProbeGrid::from_bytes(&bad).is_err());
		}
		for channel in [f32::NAN, f32::INFINITY, -1.0] {
			let mut bad = bytes.clone();
			bad[HEADER_BYTES..HEADER_BYTES + 4].copy_from_slice(&channel.to_le_bytes());
			assert!(ProbeGrid::from_bytes(&bad).is_err());
		}
		for length in [HEADER_BYTES - 1, HEADER_BYTES, bytes.len() - 1] {
			assert!(ProbeGrid::from_bytes(&bytes[..length]).is_err());
		}
		let mut trailing = bytes;
		trailing.push(0);
		assert!(ProbeGrid::from_bytes(&trailing).is_err());
		assert!(ProbeGrid::from_bytes(&vec![0; MAX_PROBE_GRID_BYTES + 1]).is_err());
		assert!(ProbeGrid::new(grid.layout(), [0; 32], Vec::new()).is_err());
	}

	#[test]
	fn layout_rejects_nonfinite_reversed_and_degenerate_bounds() {
		assert!(ProbeGridLayout::new([f32::NAN; 3], [1.0; 3], [2; 3]).is_err());
		assert!(ProbeGridLayout::new([10.0; 3], [1.0; 3], [2; 3]).is_err());
		assert!(ProbeGridLayout::new([1.0; 3], [1.0; 3], [2; 3]).is_err());
		assert!(ProbeGridLayout::new([-f32::MAX; 3], [f32::MAX; 3], [2; 3]).is_err());
		assert!(ProbeGridLayout::new([1.0; 3], [1.0 + f32::EPSILON; 3], [3; 3]).is_err());
	}

	#[test]
	fn trilinear_samples_use_xyz_order_and_fade_to_ambient() {
		let grid = fixture();
		assert_eq!(grid.layout().position([3, 0, 0]), None);
		assert_eq!(grid.sample([f32::INFINITY, 0.0, 5.0]), None);
		assert_eq!(grid.sample([2.1, 0.0, 5.0]), None);
		let face = grid.sample([0.0, 0.0, 5.0]).unwrap();
		assert_eq!(face.irradiance, [5.0, 3.0, 0.0]);
		assert_eq!(face.weight, 0.0);
		let interior = grid.sample([1.0, 0.5, 5.5]).unwrap();
		assert_eq!(interior.irradiance, [6.5, 3.5, 10.0]);
		assert_eq!(interior.weight, 1.0);
		let below_half_step = grid.sample([0.5, 0.5, 5.5]).unwrap();
		assert_eq!(below_half_step.irradiance, [6.0, 3.5, 5.0]);
		assert_eq!(below_half_step.weight, 0.5);
		let corner = grid.sample([2.0, 4.0, 9.0]).unwrap();
		assert_eq!(corner.irradiance, [11.0, 7.0, 20.0]);
		assert_eq!(corner.weight, 0.0);
	}

	#[test]
	fn fingerprint_frames_records_and_includes_layout() {
		let layout = ProbeGridLayout::new([0.0; 3], [2.0; 3], [2; 3]).unwrap();
		let record = |layout, label, payload: &[u8]| {
			let mut hasher = ProbeBakeHasher::new(layout);
			hasher.append(label, payload);
			hasher.finish()
		};
		let baseline = record(layout, "geometry", b"abc");
		assert_eq!(record(layout, "geometry", b"abc"), baseline);
		assert_ne!(record(layout, "geometry", b"abd"), baseline);
		assert_ne!(record(layout, "geometrya", b"bc"), baseline);
		let changed = ProbeGridLayout::new([0.0; 3], [2.0; 3], [3; 3]).unwrap();
		assert_ne!(record(changed, "geometry", b"abc"), baseline);
		let equivalent = ProbeGridLayout::new([-0.0; 3], [2.0; 3], [2; 3]).unwrap();
		assert_eq!(record(equivalent, "geometry", b"abc"), baseline);
	}
}
