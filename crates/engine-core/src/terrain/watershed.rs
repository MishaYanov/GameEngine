//! Author-time thermal erosion and drainage over a bounded regular terrain grid.

use serde::{Deserialize, Serialize};

pub const MAX_WATERSHED_SAMPLES: usize = 2_200_000;
pub const MAX_THERMAL_ITERATIONS: u16 = 128;
pub const MAX_DRAINAGE_OUTLETS: usize = 4096;

// Each visit considers up to four undirected edges. Validate the complete job
// budget before allocating working arrays or scheduling an authoring operation.
const MAX_THERMAL_SAMPLE_PASSES: usize = 8_000_000;
const CANCEL_INTERVAL: usize = 4096;
const NO_RECEIVER: u32 = u32::MAX;
const FORWARD_EDGES: [usize; 4] = [2, 3, 4, 5];

const NEIGHBORS: [([i32; 2], DrainageDirection); 8] = [
	([0, -1], DrainageDirection::North),
	([1, -1], DrainageDirection::NorthEast),
	([1, 0], DrainageDirection::East),
	([1, 1], DrainageDirection::SouthEast),
	([0, 1], DrainageDirection::South),
	([-1, 1], DrainageDirection::SouthWest),
	([-1, 0], DrainageDirection::West),
	([-1, -1], DrainageDirection::NorthWest),
];

/// Row-major height samples with +X along a row and +Z between rows.
#[derive(Clone, Copy)]
pub struct WatershedGrid<'a> {
	pub columns: u32,
	pub rows: u32,
	pub cell_size: [f32; 2],
	pub heights: &'a [f32],
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThermalErosionSettings {
	/// The angle a neighboring pair can sustain before transferring height.
	pub talus_degrees: f32,
	/// Fraction of the bounded transfer applied in each pass.
	pub strength: f32,
	pub iterations: u16,
}

/// Lower-neighbor direction from an individual sample. North means -Z.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DrainageDirection {
	Sink = 0,
	North = 1,
	NorthEast = 2,
	East = 3,
	SouthEast = 4,
	South = 5,
	SouthWest = 6,
	West = 7,
	NorthWest = 8,
	Outlet = 9,
}

impl DrainageDirection {
	/// Read the versioned direction code used by a derived drainage asset.
	pub fn from_code(code: u8) -> Option<Self> {
		match code {
			0 => Some(Self::Sink),
			9 => Some(Self::Outlet),
			1..=8 => Some(NEIGHBORS[usize::from(code - 1)].1),
			_ => None,
		}
	}

	/// Grid offset along the downstream link, if it stays inside the watershed.
	pub fn downstream_offset(self) -> Option<[i32; 2]> {
		(self as usize)
			.checked_sub(1)
			.and_then(|index| NEIGHBORS.get(index))
			.map(|&(offset, _)| offset)
	}
}

#[derive(Debug, Clone, PartialEq)]
pub struct DrainageField {
	pub columns: u32,
	pub rows: u32,
	pub directions: Vec<DrainageDirection>,
	/// The sample itself contributes one unit. Counts remain exact.
	pub accumulation: Vec<u32>,
	/// Square-root normalization of the incoming count against the grid maximum.
	pub moisture: Vec<f32>,
}

/// Check dimensions, payload length, and work limits before scheduling.
pub fn validate_thermal_work(
	grid: WatershedGrid<'_>,
	settings: ThermalErosionSettings,
) -> Result<(), String> {
	let layout = Layout::new(grid)?;
	validate_thermal_settings(layout.samples, settings)
}

/// Relax slopes above the angle of repose with a fixed, closed boundary.
///
/// Each pair reads from the same snapshot. Transfers are accumulated in f64
/// and the final grid is converted to f32 once. Pair transfers conserve total
/// height within numeric rounding.
pub fn thermal_erode(
	grid: WatershedGrid<'_>,
	settings: ThermalErosionSettings,
	mut cancelled: impl FnMut() -> bool,
) -> Result<Vec<f32>, String> {
	let layout = Layout::new(grid)?;
	validate_thermal_settings(layout.samples, settings)?;
	check_heights(grid.heights, &mut cancelled)?;
	if settings.strength == 0.0 || layout.columns == 2 || layout.rows == 2 {
		checkpoint(0, &mut cancelled)?;
		return Ok(grid.heights.to_vec());
	}
	let mut heights: Vec<_> = grid.heights.iter().copied().map(f64::from).collect();
	let mut changes = vec![0.0; layout.samples];
	let talus = f64::from(settings.talus_degrees).to_radians().tan();
	let thresholds = layout.distances.map(|distance| distance * talus);
	// With at most eight edges per sample and this normalization, every updated
	// height is a weighted average of its prior height and its neighbors.
	let strength = f64::from(settings.strength) / NEIGHBORS.len() as f64;
	for _ in 0..settings.iterations {
		changes.fill(0.0);
		for (index, &height) in heights.iter().enumerate() {
			checkpoint(index, &mut cancelled)?;
			let coordinate = layout.coordinates(index);
			if !layout.is_interior(coordinate) {
				continue;
			}
			for direction in FORWARD_EDGES {
				let Some(other) = neighbor_coordinates(coordinate, direction)
					.filter(|&coordinate| layout.is_interior(coordinate))
				else {
					continue;
				};
				let other = other[1] * layout.columns + other[0];
				let difference = height - heights[other];
				let excess = (difference.abs() - thresholds[direction]).max(0.0);
				let transfer = (excess * strength).copysign(difference);
				changes[index] -= transfer;
				changes[other] += transfer;
			}
		}
		for (height, change) in heights.iter_mut().zip(&changes) {
			*height += change;
		}
	}
	drop(changes);
	checkpoint(0, &mut cancelled)?;
	let mut result = grid.heights.to_vec();
	for (index, height) in heights.into_iter().enumerate() {
		checkpoint(index, &mut cancelled)?;
		if layout.is_interior(layout.coordinates(index)) {
			let height = height as f32;
			if !height.is_finite() {
				return Err("Thermal erosion exceeds the supported height range".into());
			}
			result[index] = height;
		}
	}
	Ok(result)
}

/// Route each sample to its steepest strictly lower D8 neighbor.
///
/// Ties keep the first direction in clockwise order from North. Only selected
/// edge samples discharge outside the grid. Other samples without downhill
/// neighbors retain their accumulation as sinks.
pub fn compute_drainage(
	grid: WatershedGrid<'_>,
	outlets: &[[u32; 2]],
	mut cancelled: impl FnMut() -> bool,
) -> Result<DrainageField, String> {
	let layout = Layout::new(grid)?;
	if outlets.len() > MAX_DRAINAGE_OUTLETS.min(2 * (layout.columns + layout.rows) - 4) {
		return Err("Drainage exceeds its outer edge outlet limit".into());
	}
	check_heights(grid.heights, &mut cancelled)?;
	let mut directions = vec![DrainageDirection::Sink; layout.samples];
	for (index, &[x, z]) in outlets.iter().enumerate() {
		checkpoint(index, &mut cancelled)?;
		let coordinate = [x as usize, z as usize];
		let Some(sample) = layout
			.index(coordinate)
			.filter(|_| !layout.is_interior(coordinate))
		else {
			return Err("Drainage outlets must be on the outer grid edge".into());
		};
		if directions[sample] == DrainageDirection::Outlet {
			return Err("Drainage outlet samples must be distinct".into());
		}
		directions[sample] = DrainageDirection::Outlet;
	}

	let mut receivers = vec![NO_RECEIVER; layout.samples];
	let mut upstream = vec![0_u8; layout.samples];
	for (index, direction) in directions.iter_mut().enumerate() {
		checkpoint(index, &mut cancelled)?;
		if *direction == DrainageDirection::Outlet {
			continue;
		}
		let coordinate = layout.coordinates(index);
		let height = f64::from(grid.heights[index]);
		let mut steepest = 0.0;
		for (candidate, &(_, candidate_direction)) in NEIGHBORS.iter().enumerate() {
			let Some(receiver) = layout.neighbor(coordinate, candidate) else {
				continue;
			};
			let grade = (height - f64::from(grid.heights[receiver])) / layout.distances[candidate];
			if grade > steepest {
				steepest = grade;
				*direction = candidate_direction;
				receivers[index] = receiver as u32;
			}
		}
		if receivers[index] != NO_RECEIVER {
			upstream[receivers[index] as usize] += 1;
		}
	}

	// Strict descent orders each flow path. Process a sample after all of its
	// higher contributors, without sorting the entire grid by height.
	let mut queue = Vec::with_capacity(layout.samples);
	for (index, &incoming) in upstream.iter().enumerate() {
		checkpoint(index, &mut cancelled)?;
		if incoming == 0 {
			queue.push(index as u32);
		}
	}
	let mut accumulation = vec![1_u32; layout.samples];
	let mut maximum = 1;
	let mut next = 0;
	while let Some(&source) = queue.get(next) {
		checkpoint(next, &mut cancelled)?;
		next += 1;
		let source = source as usize;
		let receiver = receivers[source];
		if receiver == NO_RECEIVER {
			continue;
		}
		let receiver = receiver as usize;
		accumulation[receiver] = accumulation[receiver]
			.checked_add(accumulation[source])
			.ok_or("Drainage accumulation exceeds its count limit")?;
		maximum = maximum.max(accumulation[receiver]);
		upstream[receiver] -= 1;
		if upstream[receiver] == 0 {
			queue.push(receiver as u32);
		}
	}
	if next != layout.samples {
		return Err("Drainage contains a flow cycle".into());
	}
	drop(receivers);
	drop(upstream);
	drop(queue);

	let mut moisture = Vec::with_capacity(layout.samples);
	for (index, &accumulated) in accumulation.iter().enumerate() {
		checkpoint(index, &mut cancelled)?;
		moisture.push(normalized_moisture(accumulated, maximum));
	}
	checkpoint(0, &mut cancelled)?;
	Ok(DrainageField {
		columns: grid.columns,
		rows: grid.rows,
		directions,
		accumulation,
		moisture,
	})
}

#[derive(Clone, Copy)]
struct Layout {
	columns: usize,
	rows: usize,
	samples: usize,
	distances: [f64; NEIGHBORS.len()],
}

impl Layout {
	fn new(grid: WatershedGrid<'_>) -> Result<Self, String> {
		let columns = grid.columns as usize;
		let rows = grid.rows as usize;
		let Some(samples) = columns.checked_mul(rows) else {
			return Err("Watershed grid dimensions exceed the sample limit".into());
		};
		if columns < 2 || rows < 2 || samples > MAX_WATERSHED_SAMPLES {
			return Err("Watershed grid dimensions exceed the sample limit".into());
		}
		if grid.heights.len() != samples {
			return Err("Watershed height count does not match its grid dimensions".into());
		}
		let [x, z] = grid.cell_size.map(f64::from);
		if !(x.is_finite() && x > 0.0 && z.is_finite() && z > 0.0) {
			return Err("Watershed cell spacing must be finite and positive".into());
		}
		let diagonal = x.hypot(z);
		Ok(Self {
			columns,
			rows,
			samples,
			distances: [z, diagonal, x, diagonal, z, diagonal, x, diagonal],
		})
	}

	fn coordinates(self, index: usize) -> [usize; 2] {
		[index % self.columns, index / self.columns]
	}

	fn index(self, [x, z]: [usize; 2]) -> Option<usize> {
		(x < self.columns && z < self.rows).then(|| z * self.columns + x)
	}

	fn is_interior(self, [x, z]: [usize; 2]) -> bool {
		x > 0 && z > 0 && x < self.columns - 1 && z < self.rows - 1
	}

	fn neighbor(self, coordinate: [usize; 2], direction: usize) -> Option<usize> {
		self.index(neighbor_coordinates(coordinate, direction)?)
	}
}

fn neighbor_coordinates([x, z]: [usize; 2], direction: usize) -> Option<[usize; 2]> {
	let ([dx, dz], _) = NEIGHBORS[direction];
	Some([
		x.checked_add_signed(dx as isize)?,
		z.checked_add_signed(dz as isize)?,
	])
}

pub(super) fn normalized_moisture(accumulation: u32, maximum: u32) -> f32 {
	(f64::from(accumulation - 1) / f64::from((maximum - 1).max(1))).sqrt() as f32
}

pub(super) fn validate_thermal_settings(
	samples: usize,
	settings: ThermalErosionSettings,
) -> Result<(), String> {
	let ThermalErosionSettings {
		talus_degrees,
		strength,
		iterations,
	} = settings;
	if !(0.0..=89.0).contains(&talus_degrees) || !(0.0..=1.0).contains(&strength) {
		return Err("Use a 0–89 degree thermal talus and a strength from 0 to 1".into());
	}
	if !(1..=MAX_THERMAL_ITERATIONS).contains(&iterations)
		|| samples.saturating_mul(usize::from(iterations)) > MAX_THERMAL_SAMPLE_PASSES
	{
		return Err("Thermal erosion exceeds its grid and iteration work limit".into());
	}
	Ok(())
}

fn check_heights(heights: &[f32], cancelled: &mut impl FnMut() -> bool) -> Result<(), String> {
	for (index, &height) in heights.iter().enumerate() {
		checkpoint(index, cancelled)?;
		if !height.is_finite() {
			return Err("Watershed heights must be finite".into());
		}
	}
	Ok(())
}

fn checkpoint(index: usize, cancelled: &mut impl FnMut() -> bool) -> Result<(), String> {
	if index.is_multiple_of(CANCEL_INTERVAL) && cancelled() {
		Err("Watershed calculation was cancelled".into())
	} else {
		Ok(())
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn grid(columns: u32, rows: u32, heights: &[f32]) -> WatershedGrid<'_> {
		WatershedGrid {
			columns,
			rows,
			cell_size: [1.0; 2],
			heights,
		}
	}

	fn erosion(talus_degrees: f32, strength: f32, iterations: u16) -> ThermalErosionSettings {
		ThermalErosionSettings {
			talus_degrees,
			strength,
			iterations,
		}
	}

	#[test]
	fn thermal_moves_only_excess_from_one_snapshot_and_fixes_outer_samples() {
		let mut heights = [0.0; 30];
		for (index, height) in heights.iter_mut().enumerate() {
			let x = index % 6;
			let z = index / 6;
			if x == 0 || x == 5 || z == 0 || z == 4 {
				*height = 50.0 - index as f32;
			}
		}
		heights[14] = 16.0;
		let input = grid(6, 5, &heights);
		let result = thermal_erode(input, erosion(0.0, 1.0, 1), || false).unwrap();
		assert_eq!(result[14], 0.0);
		for (index, &value) in result.iter().enumerate() {
			let x = index % 6;
			let z = index / 6;
			let expected = if x == 0 || x == 5 || z == 0 || z == 4 {
				heights[index]
			} else if (1..=3).contains(&x) && index != 14 {
				2.0
			} else {
				0.0
			};
			assert_eq!(value, expected, "sample {x},{z}");
		}

		let settings = erosion(45.0, 0.7, 25);
		let result = thermal_erode(input, settings, || false).unwrap();
		let again = thermal_erode(input, settings, || false).unwrap();
		assert_eq!(result, again);
		let mass = |values: &[f32]| values.iter().map(|&value| f64::from(value)).sum::<f64>();
		assert!((mass(&result) - mass(&heights)).abs() < 1.0e-5);
		assert_eq!(
			thermal_erode(input, erosion(89.0, 1.0, 4), || false).unwrap(),
			heights
		);
	}

	#[test]
	fn drainage_prefers_steepest_distance_normalized_grade_then_direction_order() {
		let heights = [10.0, 7.0, 10.0, 10.0, 10.0, 2.0, 10.0, 7.0, 10.0];
		let input = WatershedGrid {
			cell_size: [4.0, 1.0],
			..grid(3, 3, &heights)
		};
		let result = compute_drainage(input, &[[1, 0], [1, 2]], || false).unwrap();
		assert_eq!(result.directions[4], DrainageDirection::North);
		assert_eq!(result.directions[1], DrainageDirection::Outlet);
		assert_eq!(result.directions[7], DrainageDirection::Outlet);
		assert_eq!(result.directions[5], DrainageDirection::Sink);
	}

	#[test]
	fn drainage_collects_two_outlets_and_retains_flat_sinks() {
		let heights = [
			4.0, 6.0, 11.0, 6.0, 4.0, 0.0, 5.0, 10.0, 5.0, 0.0, 4.0, 6.0, 11.0, 6.0, 4.0,
		];
		let input = grid(5, 3, &heights);
		let result = compute_drainage(input, &[[0, 1], [4, 1]], || false).unwrap();
		assert_eq!(result.accumulation[5], 6);
		assert_eq!(result.accumulation[9], 9);
		assert_eq!(result.moisture[9], 1.0);
		assert!(result.moisture[5] < result.moisture[9]);
		assert_eq!(
			result,
			compute_drainage(input, &[[4, 1], [0, 1]], || false).unwrap()
		);
		let flat = compute_drainage(grid(3, 4, &[3.0; 12]), &[], || false).unwrap();
		assert_eq!(flat.directions, vec![DrainageDirection::Sink; 12]);
		assert_eq!(flat.accumulation, vec![1; 12]);
		assert_eq!(flat.moisture, vec![0.0; 12]);
	}

	#[test]
	fn both_operations_reject_malformed_work_and_cancel_without_mutating_input() {
		let excessive = grid(u32::MAX, u32::MAX, &[]);
		assert!(validate_thermal_work(excessive, erosion(0.0, 1.0, 1)).is_err());
		let heights = [1.0; 65_536];
		let input = grid(256, 256, &heights);
		assert!(validate_thermal_work(input, erosion(0.0, 1.0, 128)).is_err());
		assert!(thermal_erode(input, erosion(f32::NAN, 1.0, 1), || false).is_err());
		let mut visits = 0;
		let cancelled = thermal_erode(input, erosion(0.0, 1.0, 2), || {
			visits += 1;
			visits > 25
		});
		assert!(cancelled.unwrap_err().contains("cancelled"));
		assert_eq!(visits, 26);
		assert!(heights.iter().all(|&height| height == 1.0));
		assert!(
			compute_drainage(input, &[], || true)
				.unwrap_err()
				.contains("cancelled")
		);
		assert!(compute_drainage(input, &[[1, 1]], || false).is_err());
		assert!(compute_drainage(input, &[[0, 0], [0, 0]], || false).is_err());
		assert!(compute_drainage(input, &[[u32::MAX, u32::MAX]], || false).is_err());
		let invalid = [0.0, f32::INFINITY, 1.0, 1.0];
		assert!(compute_drainage(grid(2, 2, &invalid), &[], || false).is_err());
	}
}
