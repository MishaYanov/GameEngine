//! Authored full-screen grading and bloom applied to the scene before overlays.

use serde::{Deserialize, Serialize};

/// Missing fields inherit the neutral profile, including a threshold of one for bloom.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PostProcessSettings {
	pub saturation: f32,
	pub contrast: f32,
	pub tint: [f32; 3],
	pub vignette: f32,
	pub bloom_intensity: f32,
	pub bloom_threshold: f32,
}

impl Default for PostProcessSettings {
	fn default() -> Self {
		Self {
			saturation: 1.0,
			contrast: 1.0,
			tint: [1.0; 3],
			vignette: 0.0,
			bloom_intensity: 0.0,
			bloom_threshold: 1.0,
		}
	}
}

impl PostProcessSettings {
	pub fn validate(self) -> Result<(), String> {
		for (label, value, maximum) in [
			("saturation", self.saturation, 2.0),
			("contrast", self.contrast, 2.0),
			("red tint", self.tint[0], 2.0),
			("green tint", self.tint[1], 2.0),
			("blue tint", self.tint[2], 2.0),
			("vignette", self.vignette, 1.0),
			("bloom intensity", self.bloom_intensity, 2.0),
			("bloom threshold", self.bloom_threshold, 16.0),
		] {
			if !(0.0..=maximum).contains(&value) {
				return Err(format!(
					"Post-processing {label} must be finite and between 0 and {maximum}"
				));
			}
		}
		Ok(())
	}

	/// The threshold alone has no effect while bloom intensity is zero.
	pub fn is_active(self) -> bool {
		self.saturation != 1.0
			|| self.contrast != 1.0
			|| self.tint != [1.0; 3]
			|| self.vignette != 0.0
			|| self.bloom_intensity != 0.0
	}
}
