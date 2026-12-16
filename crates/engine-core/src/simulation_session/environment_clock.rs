//! Scene-local environmental motion is sampled in integer thousandths of a fixed step.
//! Gameplay, input, authored sequences and camera movement remain on the simulation clock.
use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
pub struct EnvironmentClock {
	whole_ticks: u64,
	remainder: u16,
	scale_milli: u16,
}

impl Default for EnvironmentClock {
	fn default() -> Self {
		Self { whole_ticks: 0, remainder: 0, scale_milli: 1000 }
	}
}

impl EnvironmentClock {
	pub fn elapsed_seconds(self, fixed_hz: u32) -> f64 {
		(self.whole_ticks as f64 + f64::from(self.remainder) / 1000.0) / f64::from(fixed_hz)
	}

	pub fn scale_milli(self) -> u16 {
		self.scale_milli
	}

	pub fn ticks(self) -> u64 {
		self.whole_ticks
	}

	pub fn validate_scale(scale_milli: u16) -> Result<(), String> {
		if scale_milli > 1000 {
			return Err("Environmental time scale must be between 0 and 1000 thousandths".into());
		}
		Ok(())
	}

	pub(super) fn set_scale(&mut self, scale_milli: u16) -> Result<(), String> {
		Self::validate_scale(scale_milli)?;
		self.scale_milli = scale_milli;
		Ok(())
	}

	/// Return whether a discrete weather, particle and animation step is due.
	pub(super) fn advance(&mut self) -> Result<bool, String> {
		let total = self.remainder + self.scale_milli;
		if total >= 1000 {
			self.whole_ticks = self.whole_ticks.checked_add(1)
				.ok_or("Environmental time exceeds the fixed step limit")?;
		}
		self.remainder = total % 1000;
		Ok(total >= 1000)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn fractional_phase_survives_hold_and_resumption() {
		let mut clock = EnvironmentClock::default();
		clock.set_scale(375).unwrap();
		assert!(!clock.advance().unwrap());
		clock.set_scale(0).unwrap();
		let held = clock;
		for _ in 0..120 {
			assert!(!clock.advance().unwrap());
		}
		assert_eq!(clock, held);
		assert!(clock.set_scale(1001).is_err());
		assert_eq!(clock, held);
		clock.set_scale(625).unwrap();
		assert!(clock.advance().unwrap());
		assert_eq!(clock.elapsed_seconds(60), 1.0 / 60.0);
	}
}
