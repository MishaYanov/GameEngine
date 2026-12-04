//! Indexed, two-sided surface geometry used by particle segment queries.
use super::ColliderInteraction;
use crate::Bounds3;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParticleSurfaceData {
	pub vertices: Arc<[[f32; 3]]>,
	pub indices: Arc<[u32]>,
	pub offset: [f32; 3],
	#[serde(default, skip_serializing_if = "ColliderInteraction::is_default")]
	pub interaction: ColliderInteraction,
}

impl ParticleSurfaceData {
	const MAX_VERTICES: usize = 65_536;
	const MAX_TRIANGLES: usize = 65_536;

	pub fn validate(&self) -> Result<(), String> {
		if !(3..=Self::MAX_VERTICES).contains(&self.vertices.len())
			|| !(3..=3 * Self::MAX_TRIANGLES).contains(&self.indices.len())
			|| !self.indices.len().is_multiple_of(3)
			|| self
				.indices
				.iter()
				.any(|&i| i as usize >= self.vertices.len())
			|| !self
				.vertices
				.iter()
				.flatten()
				.chain(&self.offset)
				.all(|v| v.is_finite())
		{
			return Err("Particle surface needs bounded, finite vertices and complete, valid triangle indices".into());
		}
		Ok(())
	}

	pub fn local_bounds(&self) -> Result<Bounds3, String> {
		let offset = Vec3::from_array(self.offset);
		Bounds3::from_points(
			self.vertices
				.iter()
				.map(|&p| (Vec3::from_array(p) + offset).to_array()),
		)?
		.ok_or_else(|| "Particle surface needs vertices".into())
	}

	pub(crate) fn authored_bytes(&self) -> usize {
		self.vertices
			.len()
			.saturating_mul(12)
			.saturating_add(self.indices.len().saturating_mul(4))
	}
}
