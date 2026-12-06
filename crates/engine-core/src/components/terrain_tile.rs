//! Authored reference to an immutable terrain tile revision in the asset catalog.

use super::ComponentId;
use crate::{asset_catalog::AssetId, collider::ColliderInteraction};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerrainTileSettings {
	pub asset_id: AssetId,
	pub max_walkable_slope_degrees: f32,
	pub interaction: ColliderInteraction,
}

impl TerrainTileSettings {
	pub fn validate(&self) -> Result<(), String> {
		if !(0.0..=89.0).contains(&self.max_walkable_slope_degrees) || self.interaction.sensor {
			return Err(
				"Terrain Tile requires a slope from 0 through 89 degrees and solid collision"
					.into(),
			);
		}
		Ok(())
	}
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerrainTileComponent {
	pub id: ComponentId,
	pub enabled: bool,
	pub settings: TerrainTileSettings,
}
