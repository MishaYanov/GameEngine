//! Authored settings for scene lighting, local shadows, and exposure.

use serde::{Deserialize, Serialize};

use crate::{EntityKey, asset_catalog::AssetId, scene_data::LightKind};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneLighting {
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub local_shadow_light: Option<EntityKey>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub probe_grid: Option<AssetId>,
	#[serde(default)]
	pub exposure: ExposureSettings,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum ExposureSettings {
	#[default]
	Legacy,
	Manual {
		compensation_ev: f32,
	},
	Adaptive {
		compensation_ev: f32,
		min_ev: f32,
		max_ev: f32,
		brighten_seconds: f32,
		darken_seconds: f32,
	},
}

impl SceneLighting {
	pub fn validate(&self) -> Result<(), String> {
		self.exposure.validate()
	}
}

impl ExposureSettings {
	pub fn validate(self) -> Result<(), String> {
		let ev = |value| (-8.0..=8.0).contains(&value);
		match self {
			Self::Legacy => Ok(()),
			Self::Manual { compensation_ev } if ev(compensation_ev) => Ok(()),
			Self::Adaptive { compensation_ev, min_ev, max_ev, brighten_seconds, darken_seconds }
				if ev(compensation_ev) && ev(min_ev) && ev(max_ev) && min_ev <= max_ev
					&& [brighten_seconds, darken_seconds].into_iter().all(|seconds| (0.05..=10.0).contains(&seconds)) => Ok(()),
			_ => Err("Exposure requires ordered bounds and compensation from -8 to 8 EV, with adaptive times from 0.05 to 10 seconds".into()),
		}
	}
}

impl crate::SceneData {
	pub(crate) fn validate_scene_lighting(&self) -> Result<(), String> {
		let Some(lighting) = &self.environment.lighting else {
			return Ok(());
		};
		lighting.validate()?;
		if let Some(key) = &lighting.local_shadow_light {
			let caster = self
				.projected_lights()?
				.into_iter()
				.find(|light| &light.key == key)
				.ok_or("Local shadows require an enabled light in this Scene")?;
			if !matches!(caster.kind, LightKind::Point | LightKind::Spot) {
				return Err("Choose a Point or Spot light for local shadows".into());
			}
			if !(0.02..=10000.0).contains(&caster.range) {
				return Err("Local shadow range must be from 0.02 to 10,000 scene units".into());
			}
		}
		Ok(())
	}
}
