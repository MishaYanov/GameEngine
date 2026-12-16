//! Authored configuration for bounded, deterministic visual particle emitters.

use serde::{Deserialize, Serialize};
use std::{fmt, sync::Arc};

use super::ComponentId;
use crate::asset_catalog::AssetId;

pub const MAX_ENABLED_PARTICLE_EMITTERS: usize = 64;
pub(crate) const MAX_PARTICLES_PER_EMITTER: usize = 192;
pub const MAX_PARTICLE_LIFETIME_KEYS: usize = 8;
const MAX_SPRITE_SHEET_AXIS: u16 = 16;

/// Cutout remains the default for authored emitters from before soft sprites.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParticleSpriteBlend {
	#[default]
	Cutout,
	Alpha,
}

impl ParticleSpriteBlend {
	fn is_cutout(&self) -> bool {
		*self == Self::Cutout
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParticleSpritePlayback {
	Once,
	Loop,
}

/// The first `frame_count` cells of an equally sized row-major PNG grid play at birth.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParticleSpriteSheet {
	pub columns: u16,
	pub rows: u16,
	pub frame_count: u16,
	pub frames_per_second: f32,
	pub playback: ParticleSpritePlayback,
}

impl ParticleSpriteSheet {
	fn validate(&self) -> Result<(), String> {
		if !(1..=MAX_SPRITE_SHEET_AXIS).contains(&self.columns)
			|| !(1..=MAX_SPRITE_SHEET_AXIS).contains(&self.rows)
			|| !(1..=self.columns * self.rows).contains(&self.frame_count)
			|| !(1.0..=60.0).contains(&self.frames_per_second)
		{
			return Err("Particle sprite sheets require 1–16 rows and columns, a frame count within the grid, and 1–60 FPS".into());
		}
		Ok(())
	}

	pub(crate) fn frame_at(&self, age_steps: u32, fixed_hz: u32) -> u16 {
		let elapsed_frames =
			(f64::from(age_steps) * f64::from(self.frames_per_second) / f64::from(fixed_hz)) as u32;
		let frame_count = u32::from(self.frame_count);
		match self.playback {
			ParticleSpritePlayback::Once => elapsed_frames.min(frame_count - 1) as u16,
			ParticleSpritePlayback::Loop => (elapsed_frames % frame_count) as u16,
		}
	}
}

/// Symmetric per-birth variation. The first three values are fractions of the base setting.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ParticleVariation {
	pub speed: f32,
	pub lifetime: f32,
	pub size: f32,
	pub rotation_degrees: f32,
}

impl ParticleVariation {
	fn validate(&self) -> Result<(), String> {
		for (label, value, max) in [
			("speed", self.speed, 1.0),
			("lifetime", self.lifetime, 1.0),
			("size", self.size, 1.0),
			("rotation", self.rotation_degrees, 180.0),
		] {
			if !(0.0..=max).contains(&value) {
				return Err(format!("Particle {label} variation must be from 0 to {max}"));
			}
		}
		Ok(())
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParticleSimulationSpace {
	/// Keep both spawning and live motion aligned with world axes.
	World,
	/// Move and rotate all live particles with the emitter.
	Object,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParticleEmissionDirection {
	#[default]
	Up,
	Down,
}

impl ParticleEmissionDirection {
	fn is_up(&self) -> bool {
		*self == Self::Up
	}

	pub(crate) fn axis_sign(self) -> f32 {
		match self {
			Self::Up => 1.0,
			Self::Down => -1.0,
		}
	}
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParticleEmitterSettings {
	/// Preallocate a fixed set of slots. An omitted capacity grows on demand.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub pool_capacity: Option<u16>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub collision: Option<ParticleCollisionSettings>,
	pub rate_per_second: f32,
	pub lifetime_seconds: f32,
	pub speed: f32,
	/// Half-angle of the cone around the selected emission direction.
	pub spread_degrees: f32,
	/// Emission direction along the simulation space's Y axis.
	#[serde(default, skip_serializing_if = "ParticleEmissionDirection::is_up")]
	pub emission_direction: ParticleEmissionDirection,
	/// Omission preserves older emitters: births use owner axes and then move in world space.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub simulation_space: Option<ParticleSimulationSpace>,
	/// World-unit radius of a filled disc perpendicular to the emission cone.
	/// Zero emits from the object origin and preserves existing point emitters.
	#[serde(default, skip_serializing_if = "is_zero")]
	pub spawn_radius: f32,
	/// Signed Y acceleration in scene units per second squared, local in Object mode.
	pub gravity: f32,
	pub size: f32,
	pub color: [f32; 3],
	/// Optional linear keyframes in normalized lifetime. Omission preserves
	/// the existing RGB tint and the default size reduction over particle age.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub lifetime_curve: Option<ParticleLifetimeCurve>,
	pub seed: u32,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub sprite_asset_id: Option<AssetId>,
	#[serde(default, skip_serializing_if = "ParticleSpriteBlend::is_cutout")]
	pub sprite_blend: ParticleSpriteBlend,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub sprite_sheet: Option<ParticleSpriteSheet>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub variation: Option<ParticleVariation>,
	#[serde(default, skip_serializing_if = "is_false")]
	pub linger_on_despawn: bool,
	/// Advance emission and particle lifetimes on environment clock steps.
	#[serde(default, skip_serializing_if = "is_false")]
	pub environment_time: bool,
}

impl Default for ParticleEmitterSettings {
	fn default() -> Self {
		Self {
			pool_capacity: None,
			collision: None,
			rate_per_second: 32.0,
			lifetime_seconds: 1.8,
			speed: 2.0,
			spread_degrees: 28.0,
			emission_direction: ParticleEmissionDirection::Up,
			simulation_space: None,
			spawn_radius: 0.0,
			gravity: 0.5,
			size: 0.15,
			color: [1.0, 0.35, 0.08],
			lifetime_curve: None,
			seed: 1,
			sprite_asset_id: None,
			sprite_blend: ParticleSpriteBlend::Cutout,
			sprite_sheet: None,
			variation: None,
			linger_on_despawn: false,
			environment_time: false,
		}
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParticleLifetimeKey {
	pub time: f32,
	pub size_scale: f32,
	pub color: [f32; 3],
	pub opacity: f32,
}

/// A small immutable curve shared by emitter settings and playback snapshots.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(transparent)]
pub struct ParticleLifetimeCurve(Arc<[ParticleLifetimeKey]>);

impl ParticleLifetimeCurve {
	pub fn new(keys: Vec<ParticleLifetimeKey>) -> Result<Self, String> {
		if !(2..=MAX_PARTICLE_LIFETIME_KEYS).contains(&keys.len()) {
			return Err(format!(
				"A particle lifetime curve requires 2 to {MAX_PARTICLE_LIFETIME_KEYS} keys"
			));
		}
		if keys[0].time != 0.0
			|| keys.last().is_none_or(|key| key.time != 1.0)
			|| !keys.windows(2).all(|pair| pair[0].time < pair[1].time)
		{
			return Err("Particle lifetime keys must increase in time from 0 to 1".into());
		}
		if keys.iter().any(|key| {
			!(0.0..=4.0).contains(&key.size_scale)
				|| !(0.0..=1.0).contains(&key.opacity)
				|| !key
					.color
					.iter()
					.all(|channel| (0.0..=1.0).contains(channel))
		}) {
			return Err("Particle lifetime keys require size scale from 0 to 4 and color and opacity from 0 to 1".into());
		}
		Ok(Self(keys.into()))
	}
	pub fn keys(&self) -> &[ParticleLifetimeKey] {
		&self.0
	}
	pub(crate) fn sample(&self, time: f32) -> ParticleLifetimeKey {
		let time = time.clamp(0.0, 1.0);
		let right = self
			.0
			.partition_point(|key| key.time < time)
			.clamp(1, self.0.len() - 1);
		let (from, to) = (self.0[right - 1], self.0[right]);
		let fraction = (time - from.time) / (to.time - from.time);
		let lerp = |a, b| a + (b - a) * fraction;
		ParticleLifetimeKey {
			time,
			size_scale: lerp(from.size_scale, to.size_scale),
			color: std::array::from_fn(|axis| lerp(from.color[axis], to.color[axis])),
			opacity: lerp(from.opacity, to.opacity),
		}
	}
}

impl<'de> Deserialize<'de> for ParticleLifetimeCurve {
	fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
		struct CurveVisitor;
		impl<'de> serde::de::Visitor<'de> for CurveVisitor {
			type Value = ParticleLifetimeCurve;
			fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
				write!(
					formatter,
					"2 to {MAX_PARTICLE_LIFETIME_KEYS} particle lifetime keys"
				)
			}
			fn visit_seq<A: serde::de::SeqAccess<'de>>(
				self,
				mut items: A,
			) -> Result<Self::Value, A::Error> {
				use serde::de::Error;
				let mut keys = Vec::with_capacity(
					items
						.size_hint()
						.unwrap_or(0)
						.min(MAX_PARTICLE_LIFETIME_KEYS),
				);
				while let Some(key) = items.next_element()? {
					if keys.len() == MAX_PARTICLE_LIFETIME_KEYS {
						return Err(A::Error::invalid_length(
							MAX_PARTICLE_LIFETIME_KEYS + 1,
							&self,
						));
					}
					keys.push(key);
				}
				ParticleLifetimeCurve::new(keys).map_err(A::Error::custom)
			}
		}
		deserializer.deserialize_seq(CurveVisitor)
	}
}

impl ParticleEmitterSettings {
	pub fn validate(&self) -> Result<(), String> {
		if self
			.pool_capacity
			.is_some_and(|n| !(1..=MAX_PARTICLES_PER_EMITTER).contains(&usize::from(n)))
		{
			return Err(format!(
				"Particle pool capacity must be from 1 to {MAX_PARTICLES_PER_EMITTER}"
			));
		}
		for (name, value, min, max) in [
			("Rate", self.rate_per_second, 0.0, 128.0),
			("Lifetime", self.lifetime_seconds, 0.05, 10.0),
			("Speed", self.speed, 0.0, 40.0),
			("Spread", self.spread_degrees, 0.0, 90.0),
			("Spawn radius", self.spawn_radius, 0.0, 1000.0),
			("Gravity", self.gravity, -30.0, 30.0),
			("Size", self.size, 0.01, 2.0),
		] {
			if !(min..=max).contains(&value) {
				return Err(format!("Particle {name} must be from {min} to {max}"));
			}
		}
		if !self.color.iter().all(|value| (0.0..=1.0).contains(value)) {
			return Err("Particle color must have RGB channels from 0 to 1".into());
		}
		if let Some(sheet) = self.sprite_sheet {
			if self.sprite_asset_id.is_none() {
				return Err("A particle sprite sheet requires a PNG sprite".into());
			}
			sheet.validate()?;
		}
		if let Some(variation) = self.variation {
			variation.validate()?;
		}
		Ok(())
	}
}

/// A particle is deactivated by the first solid accepted by these physics layers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParticleCollisionSettings {
	pub layers: u32,
	pub mask: u32,
	#[serde(default)]
	pub require_open_sky: bool,
}

/// One-shot emission with the same particle motion and visual settings as a trail.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParticleBurstSettings {
	pub count: u16,
	/// Burst emission ignores the continuous rate and trail retirement option.
	pub settings: ParticleEmitterSettings,
}

impl Default for ParticleBurstSettings {
	fn default() -> Self {
		Self {
			count: 12,
			settings: ParticleEmitterSettings::default(),
		}
	}
}

impl ParticleBurstSettings {
	pub fn validate(&self) -> Result<(), String> {
		if !(1..=MAX_PARTICLES_PER_EMITTER).contains(&usize::from(self.count)) {
			return Err(format!(
				"Particle burst count must be from 1 to {MAX_PARTICLES_PER_EMITTER}"
			));
		}
		self.settings.validate()
	}
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParticleEmitterComponent {
	pub id: ComponentId,
	pub enabled: bool,
	pub settings: ParticleEmitterSettings,
}

fn is_zero(value: &f32) -> bool {
	*value == 0.0
}

fn is_false(value: &bool) -> bool {
	!*value
}
