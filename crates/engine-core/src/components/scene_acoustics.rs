//! Validated local acoustic zones shared by both native hosts.

use serde::{Deserialize, Serialize};

use crate::{EntityKey, project::RegionBounds};

pub const MAX_ACOUSTIC_ZONES: usize = 32;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneAcoustics {
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub zones: Vec<AcousticZone>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AcousticZone {
	pub id: EntityKey,
	pub bounds: RegionBounds,
	pub priority: i32,
	pub room: RoomAcoustics,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoomAcoustics {
	pub dry_gain: f32,
	pub wet_gain: f32,
	pub decay_seconds: f32,
	pub damping: f32,
}

impl SceneAcoustics {
	pub fn validate(&self) -> Result<(), String> {
		if self.zones.len() > MAX_ACOUSTIC_ZONES {
			return Err(format!(
				"A scene supports at most {MAX_ACOUSTIC_ZONES} acoustic zones"
			));
		}
		let mut ids = std::collections::HashSet::with_capacity(self.zones.len());
		for zone in &self.zones {
			zone.id.validate()?;
			if !ids.insert(&zone.id) {
				return Err("Acoustic zone identities must be unique".into());
			}
			zone.bounds.validate()?;
			zone.room.validate()?;
		}
		Ok(())
	}

	pub fn zone_at(&self, position: [f32; 3]) -> Option<&AcousticZone> {
		self.zones
			.iter()
			.filter(|zone| {
				(0..3).all(|axis| {
					(zone.bounds.min[axis]..=zone.bounds.max[axis]).contains(&position[axis])
				})
			})
			.min_by(|left, right| {
				right
					.priority
					.cmp(&left.priority)
					.then_with(|| left.id.cmp(&right.id))
			})
	}
}

impl RoomAcoustics {
	pub fn validate(self) -> Result<(), String> {
		if ![self.dry_gain, self.wet_gain, self.damping]
			.into_iter()
			.all(|value| (0.0..=1.0).contains(&value))
			|| !(0.1..=8.0).contains(&self.decay_seconds)
		{
			return Err("Acoustic gain and damping require values from zero to one, with decay from 0.1 to 8 seconds".into());
		}
		Ok(())
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn overlapping_zones_prefer_priority_then_stable_identity() {
		let zone = |id, priority| AcousticZone {
			id: EntityKey::new(id).unwrap(),
			bounds: RegionBounds {
				min: [0.0; 3],
				max: [1.0; 3],
			},
			priority,
			room: RoomAcoustics {
				dry_gain: 1.0,
				wet_gain: 0.2,
				decay_seconds: 1.5,
				damping: 0.6,
			},
		};
		let mut settings = SceneAcoustics {
			zones: vec![zone("b", 2), zone("a", 2), zone("first", 1)],
		};
		assert!(settings.validate().is_ok());
		assert_eq!(settings.zone_at([0.5; 3]).unwrap().id.as_str(), "a");
		assert!(settings.zone_at([2.0; 3]).is_none());
		assert!(settings.zone_at([f32::NAN; 3]).is_none());
		settings.zones[0].priority = 3;
		assert_eq!(settings.zone_at([0.5; 3]).unwrap().id.as_str(), "b");
		settings.zones.push(zone("a", 10));
		assert!(settings.validate().is_err());
	}

	#[test]
	fn deserialized_zone_identity_must_be_a_valid_entity_key() {
		for id in ["", "room west"] {
			let settings: SceneAcoustics = serde_json::from_value(serde_json::json!({
				"zones": [{
					"id": id,
					"bounds": {"min": [0.0, 0.0, 0.0], "max": [1.0, 1.0, 1.0]},
					"priority": 0,
					"room": {"dry_gain": 1.0, "wet_gain": 0.2, "decay_seconds": 1.5, "damping": 0.6},
				}],
			}))
			.unwrap();
			assert!(settings.validate().unwrap_err().contains("Entity key"));
		}
	}
}
