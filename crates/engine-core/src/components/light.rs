//! Authored light settings and their world-space renderer projection.
use glam::{Mat4, Vec3};
use serde::{Deserialize, Serialize};

use crate::{
	EntityKey,
	scene_data::{LightData, LightKind},
};

use super::ComponentId;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LightComponent {
	pub id: ComponentId,
	pub enabled: bool,
	pub settings: LightSettings,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LightSettings {
	pub kind: LightKind,
	pub color: [f32; 3],
	pub intensity: f32,
	pub range: f32,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub spot: Option<SpotCone>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpotCone {
	pub inner_degrees: f32,
	pub outer_degrees: f32,
}

impl Default for SpotCone {
	fn default() -> Self {
		Self { inner_degrees: 20.0, outer_degrees: 35.0 }
	}
}

impl SpotCone {
	fn validate(self) -> Result<(), String> {
		if self.outer_degrees > 0.0 && self.outer_degrees < 90.0
			&& (0.0..=self.outer_degrees).contains(&self.inner_degrees) {
			return Ok(());
		}
		Err("Spot requires finite half-angles with 0 ≤ inner ≤ outer < 90 degrees and positive outer angle".into())
	}
}

impl LightSettings {
	pub(crate) fn validate_output(color: [f32; 3], intensity: f32) -> Result<(), String> {
		if !color.iter().all(|value| (0.0..=1.0).contains(value))
			|| !(0.0..=1_000_000.0).contains(&intensity)
		{
			return Err("Light requires a linear RGB color and intensity from 0 to 1000000".into());
		}
		Ok(())
	}

	pub fn validate(self) -> Result<(), String> {
		Self::validate_output(self.color, self.intensity)?;
		if !self.range.is_finite() || self.range <= 0.0 {
			return Err("Light requires a finite positive range".into());
		}
		match (self.kind, self.spot) {
			(LightKind::Spot, Some(cone)) => cone.validate()?,
			(LightKind::Directional | LightKind::Point, None) => (),
			_ => return Err("Only a Spot light uses a cone, and it requires one".into()),
		}
		Ok(())
	}

	pub fn world_direction(world: Mat4) -> [f32; 3] {
		world
			.transform_vector3(Vec3::NEG_Z)
			.try_normalize()
			.unwrap_or(Vec3::NEG_Z)
			.to_array()
	}

	pub fn project(self, key: &EntityKey, name: &str, world: Mat4) -> LightData {
		LightData {
			key: key.clone(),
			name: name.into(),
			kind: self.kind,
			position: world.transform_point3(Vec3::ZERO).to_array(),
			direction: Self::world_direction(world),
			color: self.color,
			intensity: self.intensity,
			range: self.range,
			spot: self.spot,
		}
	}
}

impl From<&LightData> for LightSettings {
	fn from(light: &LightData) -> Self {
		Self {
			kind: light.kind,
			color: light.color,
			intensity: light.intensity,
			range: light.range,
			spot: light.spot,
		}
	}
}
