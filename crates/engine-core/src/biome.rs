//! Persistent biome rules and stable candidate sampling for foliage regeneration.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::{
	asset_catalog::{AssetId, MeshSubassetId},
	project::RegionBounds,
	scene_catalog::SceneId,
	terrain::{DrainageAsset, DrainageLayout, DrainageSource},
};

pub const BIOME_RULE_SUFFIX: &str = ".biome.json";
pub const MAX_BIOME_RULE_BYTES: usize = 64 * 1024;
pub const MAX_BIOME_PALETTE_ITEMS: usize = 8;
pub const MAX_BIOME_EXCLUSION_AREAS: usize = 32;
pub const MAX_GENERATED_PER_REGION: usize = 500;
pub const MAX_CANDIDATES_PER_REGION: usize = MAX_GENERATED_PER_REGION * 16;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BiomeRule {
	pub schema_version: u32,
	pub rule_id: AssetId,
	pub seed: u32,
	pub density_per_square_metre: f32,
	pub minimum_spacing_metres: f32,
	pub palette: Vec<BiomePaletteItem>,
	pub scale_range: [f32; 2],
	pub yaw_range_degrees: [f32; 2],
	pub surface_layers: u32,
	pub elevation: [f32; 2],
	pub slope_degrees: [f32; 2],
	pub moisture: Option<[f32; 2]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BiomePaletteItem {
	pub model: AssetId,
	pub mesh: MeshSubassetId,
	pub weight: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BiomeExclusion {
	pub candidate: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BiomeExclusionArea {
	pub min_xz: [f32; 2],
	pub max_xz: [f32; 2],
}

impl BiomeExclusionArea {
	pub fn contains(&self, point: [f32; 2]) -> bool {
		(0..2).all(|axis| (self.min_xz[axis]..self.max_xz[axis]).contains(&point[axis]))
	}

	fn validate(&self) -> Result<(), String> {
		if (0..2).any(|axis| {
			!(-10_000_000.0..=10_000_000.0).contains(&self.min_xz[axis])
				|| !(-10_000_000.0..=10_000_000.0).contains(&self.max_xz[axis])
				|| self.min_xz[axis] >= self.max_xz[axis]
		}) {
			return Err(
				"Biome exclusion areas require distinct finite lower and upper XZ bounds".into(),
			);
		}
		Ok(())
	}
}

/// A region retains its stable rule and the exact catalog revision it uses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BiomeAssignment {
	pub rule_id: AssetId,
	pub rule_revision: AssetId,
	pub scene_id: SceneId,
	pub bounds: RegionBounds,
	pub drainage: Option<AssetId>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub exclusions: Vec<BiomeExclusion>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub exclusion_areas: Vec<BiomeExclusionArea>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BiomeProvenance {
	pub rule_id: AssetId,
	pub candidate: u32,
}

impl BiomeAssignment {
	pub fn validate(&self) -> Result<(), String> {
		self.bounds.validate()?;
		if self.exclusion_areas.len() > MAX_BIOME_EXCLUSION_AREAS {
			return Err("A biome assignment supports at most 32 exclusion areas".into());
		}
		for area in &self.exclusion_areas {
			area.validate()?;
		}
		SceneId::new(self.scene_id.as_str())?;
		if self.exclusions.len() > MAX_GENERATED_PER_REGION
			|| self
				.exclusions
				.iter()
				.any(|entry| entry.candidate as usize >= MAX_CANDIDATES_PER_REGION)
			|| self
				.exclusions
				.windows(2)
				.any(|pair| pair[0].candidate >= pair[1].candidate)
		{
			return Err(
				"Biome exclusions must be bounded, distinct candidate indices in sorted order"
					.into(),
			);
		}
		Ok(())
	}

	pub fn excludes(&self, candidate: u32) -> bool {
		self.exclusions
			.binary_search_by_key(&candidate, |entry| entry.candidate)
			.is_ok()
	}

	pub fn exclude(&mut self, candidate: u32) -> Result<(), String> {
		if candidate as usize >= MAX_CANDIDATES_PER_REGION {
			return Err("Biome candidate is outside the generation range".into());
		}
		if let Err(index) = self
			.exclusions
			.binary_search_by_key(&candidate, |entry| entry.candidate)
		{
			if self.exclusions.len() >= MAX_GENERATED_PER_REGION {
				return Err("This biome assignment already has 500 exclusions".into());
			}
			self.exclusions.insert(index, BiomeExclusion { candidate });
		}
		Ok(())
	}
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BiomeCandidate {
	pub index: u32,
	pub position_xz: [f32; 2],
	pub palette_index: usize,
	pub scale: f32,
	pub yaw_radians: f32,
}

/// A world-space view of drainage whose source revisions have been checked.
pub struct BiomeMoisture<'a> {
	drainage: &'a DrainageAsset,
	origin_xz: [f32; 2],
}

impl<'a> BiomeMoisture<'a> {
	pub fn new(
		drainage: &'a DrainageAsset,
		layout: &DrainageLayout,
		sources: &[DrainageSource],
		origin_xz: [f32; 2],
	) -> Result<Self, String> {
		if !drainage.matches_source(layout, sources)
			|| origin_xz.iter().any(|value| !value.is_finite())
		{
			return Err(
				"Biome moisture requires drainage from the current terrain revisions".into(),
			);
		}
		Ok(Self {
			drainage,
			origin_xz,
		})
	}

	pub fn sample(&self, point: [f32; 2]) -> Option<f32> {
		self.interpolate(self.grid_sample(point)?)
	}

	pub(crate) fn source_revisions(&self) -> impl Iterator<Item = &AssetId> {
		self.drainage.sources.iter().map(|source| &source.asset_id)
	}

	/// Return moisture only for the terrain revision that supports the point.
	/// Shared seams may be supported by either adjacent tile.
	pub fn sample_on_terrain(&self, point: [f32; 2], terrain_revision: &AssetId) -> Option<f32> {
		let sample = self.grid_sample(point)?;
		let tile_counts = self.drainage.layout.tile_counts;
		let cells = self
			.drainage
			.layout
			.tile_samples
			.map(|samples| samples.saturating_sub(1));
		if cells.contains(&0) || tile_counts.contains(&0) {
			return None;
		}
		let owner = [0, 1].map(|axis| {
			((sample[axis] / f64::from(cells[axis])).floor() as u32).min(tile_counts[axis] - 1)
		});
		for x in owner[0].saturating_sub(1)..=owner[0] {
			for z in owner[1].saturating_sub(1)..=owner[1] {
				let offset = z.checked_mul(tile_counts[0])?.checked_add(x)? as usize;
				let source = self.drainage.sources.get(offset)?;
				let tile = [x, z];
				if &source.asset_id == terrain_revision
					&& (0..2).all(|axis| {
						let first = f64::from(tile[axis]) * f64::from(cells[axis]);
						(first..=first + f64::from(cells[axis])).contains(&sample[axis])
					}) {
					return self.interpolate(sample);
				}
			}
		}
		None
	}

	fn grid_sample(&self, point: [f32; 2]) -> Option<[f64; 2]> {
		let field = &self.drainage.field;
		let end = [field.columns.checked_sub(1)?, field.rows.checked_sub(1)?];
		let spacing = self.drainage.layout.cell_size;
		let sample = [0, 1].map(|axis| {
			(f64::from(point[axis]) - f64::from(self.origin_xz[axis])) / f64::from(spacing[axis])
		});
		(0..2)
			.all(|axis| (0.0..=f64::from(end[axis])).contains(&sample[axis]))
			.then_some(sample)
	}

	fn interpolate(&self, sample: [f64; 2]) -> Option<f32> {
		let field = &self.drainage.field;
		let end = [field.columns.checked_sub(1)?, field.rows.checked_sub(1)?];
		let [column, row] = sample.map(|value| value.floor() as u32);
		let next_x = column.saturating_add(1).min(end[0]);
		let next_z = row.saturating_add(1).min(end[1]);
		let value = |x: u32, z: u32| {
			let index = z.checked_mul(field.columns)?.checked_add(x)?;
			field.moisture.get(index as usize).copied().map(f64::from)
		};
		let u = sample[0].fract();
		let v = sample[1].fract();
		let first = value(column, row)? * (1.0 - u) + value(next_x, row)? * u;
		let second = value(column, next_z)? * (1.0 - u) + value(next_x, next_z)? * u;
		Some((first * (1.0 - v) + second * v) as f32)
	}
}

impl BiomeRule {
	pub fn from_json(bytes: &[u8]) -> Result<Self, String> {
		if bytes.len() > MAX_BIOME_RULE_BYTES {
			return Err("Biome rule exceeds 64 KiB".into());
		}
		let rule: Self = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
		rule.validate()?;
		Ok(rule)
	}

	pub fn validate(&self) -> Result<(), String> {
		if self.schema_version != 1
			|| !(0.000_001..=100.0).contains(&self.density_per_square_metre)
			|| !(0.01..=1000.0).contains(&self.minimum_spacing_metres)
			|| !valid_range(self.scale_range, 0.01, 100.0)
			|| !valid_range(self.yaw_range_degrees, -360.0, 360.0)
			|| self.surface_layers == 0
			|| !valid_range(self.elevation, -1_000_000.0, 1_000_000.0)
			|| !valid_range(self.slope_degrees, 0.0, 90.0)
			|| self
				.moisture
				.is_some_and(|range| !valid_range(range, 0.0, 1.0))
		{
			return Err("Biome needs finite density, spacing, transform, elevation, slope and moisture ranges".into());
		}
		if !(1..=MAX_BIOME_PALETTE_ITEMS).contains(&self.palette.len()) {
			return Err("Biome needs 1–8 palette meshes".into());
		}
		let mut meshes = HashSet::new();
		for item in &self.palette {
			if !(0.001..=1000.0).contains(&item.weight) || !meshes.insert((&item.model, &item.mesh))
			{
				return Err(
					"Biome palette needs distinct mesh identities and positive finite weights"
						.into(),
				);
			}
		}
		Ok(())
	}

	/// A candidate's identity and properties are independent of prior rejection
	/// and the traversal order of scene cells. The caller owns the shared
	/// spacing index and ground filters.
	pub fn candidates(
		&self,
		region: &SceneId,
		bounds: RegionBounds,
	) -> Result<(usize, impl ExactSizeIterator<Item = BiomeCandidate> + '_), String> {
		self.validate()?;
		bounds.validate()?;
		let low = [bounds.min[0], bounds.min[2]];
		let high = [bounds.max[0], bounds.max[2]];
		let extent = [0, 1].map(|axis| f64::from(high[axis]) - f64::from(low[axis]));
		let count = (extent[0] * extent[1] * f64::from(self.density_per_square_metre)).round();
		if count > MAX_GENERATED_PER_REGION as f64 {
			return Err(
				"Biome density exceeds 500 placements in this area. Reduce the density or area."
					.into(),
			);
		}
		let count = count as usize;
		let seed = self
			.rule_id
			.as_str()
			.bytes()
			.chain(region.as_str().bytes())
			.fold(
				0xcbf2_9ce4_8422_2325 ^ u64::from(self.seed),
				|hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3),
			);
		let total = self
			.palette
			.iter()
			.map(|item| f64::from(item.weight))
			.sum::<f64>();
		let stream = (0..count * 16).map(move |index| {
			let mut state = seed.wrapping_add((index as u64).wrapping_mul(0xd134_2543_de82_ef95));
			let position_xz = [0, 1].map(|axis| {
				let position = (f64::from(low[axis]) + extent[axis] * random(&mut state)) as f32;
				position.min(high[axis].next_down()).max(low[axis])
			});
			let mut ticket = random(&mut state) * total;
			let palette_index = self
				.palette
				.iter()
				.position(|item| {
					ticket -= f64::from(item.weight);
					ticket < 0.0
				})
				.unwrap_or(self.palette.len() - 1);
			BiomeCandidate {
				index: index as u32,
				position_xz,
				palette_index,
				scale: interpolate(self.scale_range, random(&mut state)),
				yaw_radians: interpolate(self.yaw_range_degrees, random(&mut state)).to_radians(),
			}
		});
		Ok((count, stream))
	}
}

fn random(state: &mut u64) -> f64 {
	*state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
	let mut value = *state;
	value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
	value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
	value ^= value >> 31;
	(value >> 11) as f64 / (1_u64 << 53) as f64
}

fn interpolate([low, high]: [f32; 2], weight: f64) -> f32 {
	(f64::from(low) + (f64::from(high) - f64::from(low)) * weight) as f32
}

fn valid_range([min, max]: [f32; 2], low: f32, high: f32) -> bool {
	(low..=high).contains(&min) && (min..=high).contains(&max)
}

#[cfg(test)]
mod tests {
	use super::*;

	fn rule() -> BiomeRule {
		BiomeRule {
			schema_version: 1,
			rule_id: AssetId::generate(),
			seed: 312,
			density_per_square_metre: 0.4,
			minimum_spacing_metres: 0.75,
			palette: vec![BiomePaletteItem {
				model: AssetId::generate(),
				mesh: MeshSubassetId::generate(),
				weight: 1.0,
			}],
			scale_range: [0.8, 1.3],
			yaw_range_degrees: [-180.0, 180.0],
			surface_layers: u32::MAX,
			elevation: [-3.0, 20.0],
			slope_degrees: [0.0, 27.0],
			moisture: Some([0.05, 0.8]),
		}
	}

	#[test]
	fn stable_candidates_keep_exclusive_region_edges_and_identity_after_skips() {
		let rule = rule();
		let left = SceneId::new("left-cell").unwrap();
		let right = SceneId::new("right-cell").unwrap();
		let west = RegionBounds {
			min: [-10.0, -3.0, -5.0],
			max: [0.0, 20.0, 5.0],
		};
		let east = RegionBounds {
			min: [0.0, -3.0, -5.0],
			max: [10.0, 20.0, 5.0],
		};
		let (count, candidates) = rule.candidates(&left, west).unwrap();
		let first = candidates.collect::<Vec<_>>();
		assert_eq!(count, 40);
		assert_eq!(first.len(), count * 16);
		assert!(
			first
				.iter()
				.all(|candidate| (-10.0..0.0).contains(&candidate.position_xz[0]))
		);
		let (_, east_stream) = rule.candidates(&right, east).unwrap();
		assert!(
			east_stream
				.into_iter()
				.all(|candidate| (0.0..10.0).contains(&candidate.position_xz[0]))
		);
		let (_, repeated) = rule.candidates(&left, west).unwrap();
		let candidate = repeated.skip(11).next().unwrap();
		assert_eq!(candidate.index, 11);
		assert_eq!(candidate, first[11]);
		assert_ne!(candidate, first[12]);
	}

	#[test]
	fn malformed_factors_and_excessive_area_fail_before_candidate_sampling() {
		let mut rule = rule();
		let region = SceneId::new("cell").unwrap();
		let area = RegionBounds {
			min: [-100.0; 3],
			max: [100.0; 3],
		};
		assert!(rule.candidates(&region, area).is_err());
		rule.moisture = Some([0.7, 0.4]);
		assert!(rule.validate().is_err());
		rule.moisture = None;
		rule.palette.push(rule.palette[0].clone());
		assert!(rule.validate().is_err());
	}
}
