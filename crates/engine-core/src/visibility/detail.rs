//! Stable mesh detail selection for a projected full-detail bound.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;

use crate::{
	Bounds3,
	asset_catalog::{AssetId, MeshSubassetId},
};

const MAX_VARIANTS: usize = 3;
const MIN_HEIGHT: f32 = 4.0;
const MAX_HEIGHT: f32 = 8192.0;
const HYSTERESIS: f32 = 0.10;
const MAX_MESH_LOD_CHAINS: usize = 128;
const MAX_OCCLUDER_MESHES: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LodMesh {
	pub model: AssetId,
	pub mesh: MeshSubassetId,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VisibilitySettings {
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub mesh_lods: Vec<MeshLodChain>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub occluders: Vec<LodMesh>,
}

impl VisibilitySettings {
	pub fn is_empty(&self) -> bool {
		self.mesh_lods.is_empty() && self.occluders.is_empty()
	}

	pub fn validate(&self) -> Result<(), String> {
		if self.mesh_lods.len() > MAX_MESH_LOD_CHAINS || self.occluders.len() > MAX_OCCLUDER_MESHES
		{
			return Err(
				"Project visibility supports at most 128 LOD chains and 128 occluder meshes".into(),
			);
		}
		let mut seen = HashSet::new();
		for chain in &self.mesh_lods {
			chain.validate()?;
			if !seen.insert(&chain.base) {
				return Err("A mesh can own only one LOD chain".into());
			}
		}
		seen.clear();
		for mesh in &self.occluders {
			if !seen.insert(mesh) {
				return Err("A mesh can be listed as an occluder only once".into());
			}
		}
		Ok(())
	}
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeshLodChain {
	pub base: LodMesh,
	pub variants: Vec<MeshLodVariant>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeshLodVariant {
	pub source: LodMesh,
	pub below_height_px: f32,
}

impl MeshLodChain {
	pub fn validate(&self) -> Result<(), String> {
		if !(1..=MAX_VARIANTS).contains(&self.variants.len()) {
			return Err("A mesh LOD chain needs one to three variants".into());
		}
		let mut seen = HashSet::from([&self.base]);
		let mut previous = f32::INFINITY;
		for variant in &self.variants {
			if !(MIN_HEIGHT..=MAX_HEIGHT).contains(&variant.below_height_px)
				|| variant.below_height_px >= previous
			{
				return Err(
					"Mesh LOD needs strictly decreasing thresholds from 4 to 8192 pixels".into(),
				);
			}
			if !seen.insert(&variant.source) {
				return Err("Mesh LOD variants need distinct model and mesh identities".into());
			}
			previous = variant.below_height_px;
		}
		Ok(())
	}

	/// Zero is the base mesh. An uncertain projection always chooses full detail.
	pub fn select(&self, projected_height_px: Option<f32>, previous: Option<usize>) -> usize {
		let Some(height) =
			projected_height_px.filter(|height| height.is_finite() && *height >= 0.0)
		else {
			return 0;
		};
		let Some(mut level) = previous.filter(|&level| level <= self.variants.len()) else {
			return self
				.variants
				.iter()
				.take_while(|variant| height < variant.below_height_px)
				.count();
		};
		while level > 0 && height >= self.variants[level - 1].below_height_px * (1.0 + HYSTERESIS) {
			level -= 1;
		}
		while self
			.variants
			.get(level)
			.is_some_and(|variant| height < variant.below_height_px * (1.0 - HYSTERESIS))
		{
			level += 1;
		}
		level
	}
}

/// Use full projected bounds. Returning None protects bounds cut by the near plane.
pub fn projected_height_px(
	bounds: Bounds3,
	view_projection: glam::Mat4,
	viewport_height: u32,
) -> Option<f32> {
	if !view_projection.is_finite() || viewport_height == 0 {
		return None;
	}
	let minimum = bounds.min();
	let maximum = bounds.max();
	let mut low = f64::INFINITY;
	let mut high = f64::NEG_INFINITY;
	for corner in 0..8 {
		let point: [f32; 3] = std::array::from_fn(|axis| {
			if corner & (1 << axis) == 0 {
				minimum[axis]
			} else {
				maximum[axis]
			}
		});
		let clip = view_projection * glam::Vec3::from_array(point).extend(1.0);
		if !clip.is_finite() || clip.w <= 1e-5 || clip.z <= 0.0 {
			return None;
		}
		let y = f64::from(clip.y) / f64::from(clip.w);
		low = low.min(y);
		high = high.max(y);
	}
	let pixels = ((high - low) * 0.5 * f64::from(viewport_height)) as f32;
	pixels.is_finite().then_some(pixels)
}

#[cfg(test)]
mod tests {
	use super::*;

	fn mesh() -> LodMesh {
		LodMesh {
			model: AssetId::generate(),
			mesh: MeshSubassetId::generate(),
		}
	}

	#[test]
	fn thresholds_use_a_band_and_converge_across_multiple_levels() {
		let mut chain = MeshLodChain {
			base: mesh(),
			variants: vec![
				MeshLodVariant {
					source: mesh(),
					below_height_px: 100.0,
				},
				MeshLodVariant {
					source: mesh(),
					below_height_px: 30.0,
				},
			],
		};
		assert!(chain.validate().is_ok());
		assert_eq!(chain.select(Some(94.0), Some(0)), 0);
		assert_eq!(chain.select(Some(89.0), Some(0)), 1);
		assert_eq!(chain.select(Some(105.0), Some(1)), 1);
		assert_eq!(chain.select(Some(200.0), Some(2)), 0);
		assert_eq!(chain.select(Some(12.0), Some(0)), 2);
		assert_eq!(chain.select(None, Some(2)), 0);
		chain.variants[1].below_height_px = 101.0;
		assert!(chain.validate().is_err());
	}

	#[test]
	fn orthographic_height_ignores_depth_and_near_intersections_keep_base() {
		let plane = |depth: f32| {
			Bounds3::new([-1.0, -1.0, depth - 0.1], [1.0, 1.0, depth + 0.1]).unwrap()
		};
		use glam::camera::rh::proj::vulkan::{orthographic, perspective};
		let orthographic = orthographic(-2.0, 2.0, -2.0, 2.0, 0.1, 50.0);
		assert_eq!(
			projected_height_px(plane(-3.0), orthographic, 720),
			Some(360.0)
		);
		assert_eq!(
			projected_height_px(plane(-9.0), orthographic, 720),
			Some(360.0)
		);
		let perspective = perspective(0.8, 1.0, 0.1, 50.0);
		assert!(
			projected_height_px(plane(-3.0), perspective, 720)
				> projected_height_px(plane(-9.0), perspective, 720)
		);
		assert_eq!(projected_height_px(plane(-0.11), perspective, 720), None);
	}
}
