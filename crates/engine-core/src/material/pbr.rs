//! Optional metallic-roughness overrides on an authored mesh material.

use serde::{Deserialize, Serialize};

use crate::asset_catalog::AssetId;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PbrMaterialOverride {
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub metallic: Option<f32>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub roughness: Option<f32>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub weathering: Option<PbrWeatheringLayer>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PbrWeatheringLayer {
	pub mask_asset_id: AssetId,
	pub base_color_linear: [f32; 3],
	pub metallic: f32,
	pub roughness: f32,
	pub strength: f32,
}

impl PbrMaterialOverride {
	pub fn validate(&self) -> Result<(), String> {
		if self.metallic.is_some_and(|factor| !unit(factor))
			|| self.roughness.is_some_and(|factor| !unit(factor))
		{
			return Err(
				"Metallic and roughness overrides must be finite values from zero to one".into(),
			);
		}
		if let Some(layer) = &self.weathering {
			layer.validate()?;
		}
		Ok(())
	}
}

impl PbrWeatheringLayer {
	fn validate(&self) -> Result<(), String> {
		if !self.base_color_linear.into_iter().all(unit)
			|| ![self.metallic, self.roughness, self.strength]
				.into_iter()
				.all(unit)
		{
			return Err("Weathering color, metallic, roughness and strength must be finite values from zero to one".into());
		}
		Ok(())
	}
}

fn unit(value: f32) -> bool {
	(0.0..=1.0).contains(&value)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn zero_is_an_authored_roughness_override_and_omission_inherits() {
		let settings: PbrMaterialOverride = serde_json::from_str("{}").unwrap();
		assert_eq!(settings, PbrMaterialOverride::default());
		let settings: PbrMaterialOverride = serde_json::from_str(r#"{"roughness":0}"#).unwrap();
		assert_eq!(settings.roughness, Some(0.0));
		assert!(settings.validate().is_ok());
	}

	#[test]
	fn nonfinite_or_out_of_range_layers_fail_validation() {
		let layer = PbrWeatheringLayer {
			mask_asset_id: AssetId::generate(),
			base_color_linear: [0.4, 0.2, 0.0],
			metallic: 0.2,
			roughness: 0.7,
			strength: 0.6,
		};
		assert!(layer.validate().is_ok());
		assert!(
			PbrWeatheringLayer {
				strength: f32::NAN,
				..layer.clone()
			}
			.validate()
			.is_err()
		);
		assert!(
			PbrWeatheringLayer {
				metallic: -0.01,
				..layer
			}
			.validate()
			.is_err()
		);
	}
}
