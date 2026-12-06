//! Bounded authoring values for the depth-aware scene atmosphere.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VolumetricQuality {
	Low,
	High,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VolumetricFog {
	pub tint_linear: [f32; 3],
	pub density: f32,
	pub height_falloff: f32,
	pub base_height: f32,
	pub start_distance: f32,
	pub end_distance: f32,
	pub scattering_intensity: f32,
	pub phase_anisotropy: f32,
	pub quality: VolumetricQuality,
}

impl VolumetricFog {
	pub fn validate(self) -> Result<(), String> {
		let unit_values = self.tint_linear.into_iter().chain([
			self.density,
			self.height_falloff,
			self.scattering_intensity,
		]);
		if !unit_values
			.into_iter()
			.all(|value| (0.0..=1.0).contains(&value))
		{
			return Err("Volumetric fog tint, density, falloff, and scattering require finite values from zero to one".into());
		}
		if !self.base_height.is_finite()
			|| !(0.0..self.end_distance).contains(&self.start_distance)
			|| !self.end_distance.is_finite()
		{
			return Err("Volumetric fog requires a finite base height and finite distances with 0 ≤ start < end".into());
		}
		if !(-0.8..=0.8).contains(&self.phase_anisotropy) {
			return Err(
				"Volumetric fog anisotropy requires a finite value from -0.8 to 0.8".into(),
			);
		}
		Ok(())
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn limits_keep_zero_density_and_reject_degenerate_intervals() {
		let profile = VolumetricFog {
			tint_linear: [0.1, 0.2, 0.3],
			density: 0.0,
			height_falloff: 0.1,
			base_height: -1.0,
			start_distance: 1.0,
			end_distance: 6.0,
			scattering_intensity: 0.75,
			phase_anisotropy: -0.8,
			quality: VolumetricQuality::High,
		};
		assert!(profile.validate().is_ok());
		assert!(
			VolumetricFog {
				end_distance: profile.start_distance,
				..profile
			}
			.validate()
			.is_err()
		);
		assert!(
			VolumetricFog {
				phase_anisotropy: f32::NAN,
				..profile
			}
			.validate()
			.is_err()
		);
		assert!(
			VolumetricFog {
				start_distance: -0.001,
				..profile
			}
			.validate()
			.is_err()
		);
	}
}
