//! Authored reference to an immutable water geometry recipe.

use super::ComponentId;
use crate::asset_catalog::AssetId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WaterSurfaceSettings {
	pub asset_id: AssetId,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WaterSurfaceComponent {
	pub id: ComponentId,
	pub enabled: bool,
	pub settings: WaterSurfaceSettings,
}
