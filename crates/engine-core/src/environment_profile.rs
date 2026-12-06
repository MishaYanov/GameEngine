//! Authored cyclic environment profiles and their fixed-tick evaluation.

use crate::{
	EntityKey, SceneData,
	components::{LightSettings, SceneEnvironment, SceneFog, SkySettings},
	scene_catalog::{MAX_PROJECT_SCENES, SceneCatalog, SceneId},
	scene_data::LightKind,
	sequence::SequenceLibrary,
};
use glam::DVec3;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

pub const MAX_ENVIRONMENT_PROFILES: usize = 32;
pub const MAX_ENVIRONMENT_KEYS: usize = 64;
pub const ENVIRONMENT_PROFILE_SCHEMA_VERSION: u32 = 1;
const MAX_KEY_BYTES: usize = 256;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvironmentLibrary {
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub profiles: Vec<EnvironmentProfile>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvironmentProfile {
	pub id: EntityKey,
	pub schema_version: u32,
	pub duration_ticks: u32,
	pub start_phase_ticks: u32,
	pub members: Vec<EnvironmentMember>,
	pub keyframes: Vec<EnvironmentKeyframe>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvironmentMember {
	pub scene_id: SceneId,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub sun: Option<EntityKey>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub precipitation: Option<EntityKey>,
	#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
	pub cue_bindings: BTreeMap<EntityKey, EntityKey>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvironmentKeyframe {
	pub tick: u32,
	pub values: EnvironmentValues,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub cue_slot: Option<EntityKey>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvironmentValues {
	pub sun_direction: [f32; 3],
	pub sun_color: [f32; 3],
	pub sun_intensity: f32,
	pub sky_zenith: [f32; 3],
	pub sky_horizon: [f32; 3],
	pub sky_exposure_ev: f32,
	pub ambient_linear: [f32; 3],
	pub fog_density: f32,
	pub precipitation_scale: f32,
	pub wet_intensity: f32,
}

/// Play state for one committed scene and profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvironmentClock {
	profile_id: EntityKey,
	scene_id: SceneId,
	phase_ticks: u32,
}

/// A cue crossing, with the resolved scene-local sequence instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnvironmentCue<'a> {
	pub tick: u32,
	pub slot: &'a EntityKey,
	pub sequence_instance: &'a EntityKey,
}

/// Effective weather and lighting values. Bindings refer only to the active scene.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RuntimeEnvironment {
	pub profile_id: EntityKey,
	pub phase_ticks: u32,
	pub values: EnvironmentValues,
	pub sun: Option<EntityKey>,
	pub precipitation: Option<EntityKey>,
}

/// Outcome of requesting a sequence at an environment cue crossing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnvironmentCueStatus {
	Started,
	Cancelled,
	Busy,
	Completed,
	Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvironmentCueDelivery {
	pub tick: u64,
	pub phase_ticks: u32,
	pub slot: EntityKey,
	pub sequence_instance: EntityKey,
	pub status: EnvironmentCueStatus,
}

impl EnvironmentCueDelivery {
	/// Called by a host after accepting a fixed-step outcome.
	pub fn log_committed(&self, scene: &SceneId, run_id: &str, scene_generation: u64) {
		engine_logger::debug!(target: "environment::cue",
			"Committed environment cue: scene={}, run={}, generation={}, tick={}, phase={}, slot={}, sequence={}, status={:?}",
			scene.as_str(), run_id, scene_generation, self.tick, self.phase_ticks, self.slot.as_str(),
			self.sequence_instance.as_str(), self.status);
	}
}

impl EnvironmentLibrary {
	pub fn is_empty(&self) -> bool {
		self.profiles.is_empty()
	}

	pub fn profile_for(&self, scene: &SceneId) -> Option<&EnvironmentProfile> {
		self.profiles
			.iter()
			.find(|profile| profile.member(scene).is_some())
	}

	pub fn validate_catalog(
		&self,
		scenes: &SceneCatalog,
		sequences: &SequenceLibrary,
	) -> Result<(), String> {
		if self.profiles.len() > MAX_ENVIRONMENT_PROFILES {
			return Err(format!(
				"Project supports at most {MAX_ENVIRONMENT_PROFILES} environment profiles"
			));
		}
		let mut profile_ids = HashSet::new();
		let mut membership = HashSet::new();
		for profile in &self.profiles {
			profile.validate()?;
			if !profile_ids.insert(&profile.id) {
				return Err(format!(
					"Duplicate environment profile {}",
					profile.id.as_str()
				));
			}
			for member in &profile.members {
				scenes.get(&member.scene_id).map_err(|_| {
					format!(
						"Environment profile member {} is missing from the scene catalog",
						member.scene_id.as_str()
					)
				})?;
				if !membership.insert(&member.scene_id) {
					return Err(format!(
						"Scene {} can belong to only one environment profile",
						member.scene_id.as_str()
					));
				}
				for instance in member.cue_bindings.values() {
					if sequences.instance_for(&member.scene_id, instance).is_none() {
						return Err(format!(
							"Environment cue requires a sequence instance {} in scene {}",
							instance.as_str(),
							member.scene_id.as_str()
						));
					}
				}
			}
		}
		Ok(())
	}

	/// Verify scene-local bindings after validating the scene document.
	pub fn validate_scene(&self, scene_id: &SceneId, scene: &SceneData) -> Result<(), String> {
		let Some(member) = self
			.profile_for(scene_id)
			.and_then(|profile| profile.member(scene_id))
		else {
			return Ok(());
		};
		if member.sun.is_none() && member.precipitation.is_none() {
			return Ok(());
		}
		let entities: HashMap<_, _> = scene
			.entities
			.iter()
			.map(|entity| (&entity.key, entity))
			.collect();
		let active = |key: &EntityKey| {
			let mut current = Some(key);
			for _ in 0..entities.len() {
				let Some(key) = current else {
					return true;
				};
				let Some(entity) = entities.get(key).filter(|entity| entity.active) else {
					return false;
				};
				current = entity.parent.as_ref();
			}
			current.is_none()
		};
		if let Some(key) = &member.sun {
			let directional = entities.get(key).is_some_and(|entity| {
				entity.light.as_ref().is_some_and(|light| {
					light.enabled && light.settings.kind == LightKind::Directional
				})
			});
			let legacy_directional = scene
				.lights
				.iter()
				.any(|light| &light.key == key && light.kind == LightKind::Directional);
			if !(legacy_directional || directional && active(key)) {
				return Err(
					"Environment sun requires an active directional light in its scene".into(),
				);
			}
		}
		if let Some(key) = &member.precipitation {
			let emitter = entities.get(key).is_some_and(|entity| {
				entity
					.particle_emitter
					.as_ref()
					.is_some_and(|emitter| emitter.enabled)
			});
			if !emitter || !active(key) {
				return Err(
					"Environment precipitation requires an active particle emitter in its scene"
						.into(),
				);
			}
		}
		Ok(())
	}
}

impl EnvironmentProfile {
	pub fn validate(&self) -> Result<(), String> {
		validate_key(&self.id)?;
		if self.schema_version != ENVIRONMENT_PROFILE_SCHEMA_VERSION
			|| self.duration_ticks == 0
			|| self.start_phase_ticks >= self.duration_ticks
			|| !(1..=MAX_PROJECT_SCENES).contains(&self.members.len())
			|| !(1..=MAX_ENVIRONMENT_KEYS).contains(&self.keyframes.len())
		{
			return Err("Environment profile needs a supported version, valid cycle and phase, scene members, and 1–64 keys".into());
		}
		let mut prior = None;
		let mut slots = HashSet::new();
		for keyframe in &self.keyframes {
			if keyframe.tick >= self.duration_ticks
				|| prior.is_some_and(|tick| tick >= keyframe.tick)
			{
				return Err(
					"Environment keyframe ticks must be distinct, increasing, and inside the cycle"
						.into(),
				);
			}
			prior = Some(keyframe.tick);
			keyframe.values.validate()?;
			if let Some(slot) = &keyframe.cue_slot {
				validate_key(slot)?;
				slots.insert(slot);
			}
		}
		let mut scenes = HashSet::new();
		for member in &self.members {
			if !scenes.insert(&member.scene_id) {
				return Err("Environment profile repeats a member scene".into());
			}
			if let Some(sun) = &member.sun {
				validate_key(sun)?;
			}
			if let Some(precipitation) = &member.precipitation {
				validate_key(precipitation)?;
			}
			if member.cue_bindings.len() > slots.len() {
				return Err("Environment cue bindings exceed the profile's cue slots".into());
			}
			for (slot, instance) in &member.cue_bindings {
				if !slots.contains(slot) {
					return Err("Environment cue binding names an unknown profile slot".into());
				}
				validate_key(instance)?;
			}
		}
		Ok(())
	}

	pub fn member(&self, scene_id: &SceneId) -> Option<&EnvironmentMember> {
		self.members
			.iter()
			.find(|member| &member.scene_id == scene_id)
	}

	/// Sample a previously validated profile. The preview can seek beyond one cycle.
	pub fn evaluate(&self, phase_ticks: u32) -> Option<EnvironmentValues> {
		let phase = phase_ticks.checked_rem(self.duration_ticks)?;
		let first = self.keyframes.first()?;
		let last = self.keyframes.last()?;
		if self.keyframes.len() == 1 {
			return first.values.normalized();
		}
		let split = self.keyframes.partition_point(|key| key.tick <= phase);
		let duration = u64::from(self.duration_ticks);
		let (left, right, phase, next_tick) = if split == 0 {
			(
				last,
				first,
				u64::from(phase) + duration,
				u64::from(first.tick) + duration,
			)
		} else if split == self.keyframes.len() {
			(
				last,
				first,
				u64::from(phase),
				u64::from(first.tick) + duration,
			)
		} else {
			let next = &self.keyframes[split];
			(
				&self.keyframes[split - 1],
				next,
				u64::from(phase),
				u64::from(next.tick),
			)
		};
		let elapsed = phase.checked_sub(u64::from(left.tick))?;
		if elapsed == 0 {
			return left.values.normalized();
		}
		let interval = next_tick.checked_sub(u64::from(left.tick))?;
		(interval > elapsed)
			.then(|| {
				left.values
					.interpolated(right.values, elapsed as f64 / interval as f64)
			})
			.flatten()
	}
}

impl EnvironmentProfile {
	pub(crate) fn advance_from(&self, phase_ticks: u32) -> Result<u32, String> {
		if phase_ticks >= self.duration_ticks {
			return Err("Environment clock needs a phase inside its active cycle".into());
		}
		Ok((phase_ticks + 1) % self.duration_ticks)
	}

	pub(crate) fn cue_at(&self, scene: &SceneId, tick: u32) -> Option<EnvironmentCue<'_>> {
		let index = self
			.keyframes
			.binary_search_by_key(&tick, |key| key.tick)
			.ok()?;
		let slot = self.keyframes[index].cue_slot.as_ref()?;
		let sequence_instance = self.member(scene)?.cue_bindings.get(slot)?;
		Some(EnvironmentCue {
			tick,
			slot,
			sequence_instance,
		})
	}
}

impl EnvironmentValues {
	pub fn validate(&self) -> Result<(), String> {
		if unit_direction(self.sun_direction).is_none() {
			return Err("Environment sun needs a finite nonzero direction".into());
		}
		LightSettings {
			kind: LightKind::Directional,
			color: self.sun_color,
			intensity: self.sun_intensity,
			range: 1.0,
			spot: None,
		}
		.validate()?;
		SkySettings {
			zenith: self.sky_zenith,
			horizon: self.sky_horizon,
			..Default::default()
		}
		.validate()?;
		SceneEnvironment::validate_lighting(self.ambient_linear, self.sky_exposure_ev)?;
		SceneFog {
			color_linear: self.sky_horizon,
			density: self.fog_density,
			base_height: 0.0,
			height_falloff: 0.0,
			start_distance: 0.0,
		}
		.validate()?;
		if !(0.0..=1.0).contains(&self.precipitation_scale)
			|| !(0.0..=1.0).contains(&self.wet_intensity)
		{
			return Err(
				"Environment precipitation scale and wet intensity must be from 0 to 1".into(),
			);
		}
		Ok(())
	}

	fn normalized(self) -> Option<Self> {
		Some(Self {
			sun_direction: unit_direction(self.sun_direction)?.as_vec3().to_array(),
			..self
		})
	}

	fn interpolated(self, end: Self, t: f64) -> Option<Self> {
		let scalar = |a: f32, b: f32| (f64::from(a) * (1.0 - t) + f64::from(b) * t) as f32;
		let color = |a: [f32; 3], b: [f32; 3]| std::array::from_fn(|axis| scalar(a[axis], b[axis]));
		let a = unit_direction(self.sun_direction)?;
		let b = unit_direction(end.sun_direction)?;
		Some(Self {
			sun_direction: interpolate_direction(a, b, t).as_vec3().to_array(),
			sun_color: color(self.sun_color, end.sun_color),
			sun_intensity: scalar(self.sun_intensity, end.sun_intensity),
			sky_zenith: color(self.sky_zenith, end.sky_zenith),
			sky_horizon: color(self.sky_horizon, end.sky_horizon),
			sky_exposure_ev: scalar(self.sky_exposure_ev, end.sky_exposure_ev),
			ambient_linear: color(self.ambient_linear, end.ambient_linear),
			fog_density: scalar(self.fog_density, end.fog_density),
			precipitation_scale: scalar(self.precipitation_scale, end.precipitation_scale),
			wet_intensity: scalar(self.wet_intensity, end.wet_intensity),
		})
	}
}

impl EnvironmentClock {
	/// Start or restart at the authored phase without firing a cue.
	pub fn new(profile: &EnvironmentProfile, scene_id: &SceneId) -> Option<Self> {
		profile.member(scene_id)?;
		(profile.start_phase_ticks < profile.duration_ticks).then(|| Self {
			profile_id: profile.id.clone(),
			scene_id: scene_id.clone(),
			phase_ticks: profile.start_phase_ticks,
		})
	}

	/// Change bindings after committing a scene transition. Entering the same profile carries the phase.
	pub fn enter(
		&mut self,
		profile: &EnvironmentProfile,
		scene_id: &SceneId,
	) -> Result<(), String> {
		let mut next = Self::new(profile, scene_id).ok_or("Invalid environment profile entry")?;
		if next.profile_id == self.profile_id {
			next.phase_ticks = self.phase_ticks % profile.duration_ticks;
		}
		*self = next;
		Ok(())
	}

	pub fn profile_id(&self) -> &EntityKey {
		&self.profile_id
	}

	pub fn scene_id(&self) -> &SceneId {
		&self.scene_id
	}

	pub fn phase_ticks(&self) -> u32 {
		self.phase_ticks
	}

	/// Advance one committed fixed tick. A cue fires on the destination tick, including tick zero on wrap.
	/// Unbound slots advance the phase and yield no request.
	pub fn advance<'a>(
		&mut self,
		profile: &'a EnvironmentProfile,
	) -> Result<Option<EnvironmentCue<'a>>, String> {
		if self.profile_id != profile.id || profile.member(&self.scene_id).is_none() {
			return Err("Environment clock needs its active profile and member scene".into());
		}
		self.phase_ticks = profile.advance_from(self.phase_ticks)?;
		Ok(profile.cue_at(&self.scene_id, self.phase_ticks))
	}
}

impl RuntimeEnvironment {
	/// Sample a project profile for a paused authoring preview or a new simulation.
	pub fn evaluate(
		project: &crate::project::ProjectData,
		scene: &SceneId,
		phase_ticks: u32,
	) -> Option<Self> {
		let profile = project.environment_profile_for(scene)?;
		let phase_ticks = phase_ticks.checked_rem(profile.duration_ticks)?;
		let member = profile.member(scene);
		Some(Self {
			profile_id: profile.id.clone(),
			phase_ticks,
			values: profile.evaluate(phase_ticks)?,
			sun: member.and_then(|member| member.sun.clone()),
			precipitation: member.and_then(|member| member.precipitation.clone()),
		})
	}
}

fn validate_key(key: &EntityKey) -> Result<(), String> {
	key.validate()?;
	if key.as_str().len() > MAX_KEY_BYTES || key.as_str().chars().any(char::is_control) {
		return Err(
			"Environment identifiers require at most 256 bytes without control characters".into(),
		);
	}
	Ok(())
}

fn unit_direction(direction: [f32; 3]) -> Option<DVec3> {
	DVec3::from_array(direction.map(f64::from)).try_normalize()
}

fn interpolate_direction(start: DVec3, end: DVec3, t: f64) -> DVec3 {
	let axis = start.cross(end);
	let dot = start.dot(end).clamp(-1.0, 1.0);
	let sine = axis.length();
	if sine > f64::EPSILON {
		let tangent = (axis / sine).cross(start);
		let (sin, cos) = (sine.atan2(dot) * t).sin_cos();
		return (start * cos + tangent * sin).normalize();
	}
	if dot >= 0.0 {
		return start;
	}
	// Strict comparison gives X, then Y, then Z priority for equally aligned axes.
	let cardinal = [DVec3::X, DVec3::Y, DVec3::Z]
		.into_iter()
		.reduce(|best, candidate| {
			if start.dot(candidate).abs() < start.dot(best).abs() {
				candidate
			} else {
				best
			}
		})
		.unwrap_or(DVec3::X);
	let tangent = start.cross(cardinal).normalize().cross(start);
	let (sin, cos) = (std::f64::consts::PI * t).sin_cos();
	(start * cos + tangent * sin).normalize()
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::{
		components::{ComponentId, LightComponent, NO_MESH_PATH, ParticleEmitterComponent},
		scene_catalog::SceneDescriptor,
		scene_data::{CURRENT_SCHEMA_VERSION, EntityData},
		sequence::SequenceInstance,
	};

	fn scene(value: &str) -> SceneId {
		SceneId::new(value).unwrap()
	}

	fn key(value: &str) -> EntityKey {
		EntityKey::new(value).unwrap()
	}

	fn values(sun_direction: [f32; 3], wet_intensity: f32) -> EnvironmentValues {
		EnvironmentValues {
			sun_direction,
			sun_color: [wet_intensity; 3],
			sun_intensity: 100.0 * wet_intensity,
			sky_zenith: [wet_intensity; 3],
			sky_horizon: [wet_intensity; 3],
			sky_exposure_ev: 4.0 * wet_intensity - 2.0,
			ambient_linear: [wet_intensity; 3],
			fog_density: wet_intensity,
			precipitation_scale: wet_intensity,
			wet_intensity,
		}
	}

	fn fixture() -> EnvironmentProfile {
		EnvironmentProfile {
			id: key("day-cycle"),
			schema_version: ENVIRONMENT_PROFILE_SCHEMA_VERSION,
			duration_ticks: 24,
			start_phase_ticks: 5,
			members: vec![
				EnvironmentMember {
					scene_id: scene("world"),
					sun: None,
					precipitation: None,
					cue_bindings: BTreeMap::from([(key("rain"), key("rain-world"))]),
				},
				EnvironmentMember {
					scene_id: scene("valley"),
					sun: None,
					precipitation: None,
					cue_bindings: BTreeMap::from([
						(key("rain"), key("rain-valley")),
						(key("dawn"), key("dawn-valley")),
					]),
				},
			],
			keyframes: vec![
				EnvironmentKeyframe {
					tick: 0,
					values: values([2.0, 0.0, 0.0], 0.0),
					cue_slot: Some(key("dawn")),
				},
				EnvironmentKeyframe {
					tick: 6,
					values: values([0.0, 5.0, 0.0], 1.0),
					cue_slot: Some(key("rain")),
				},
			],
		}
	}

	#[test]
	fn eval_interpolates_in_linear_light_and_joins_last_and_first() {
		let model = fixture();
		model.validate().unwrap();
		let sample = model.evaluate(3).unwrap();
		assert_eq!(sample.sun_color, [0.5; 3]);
		assert_eq!(sample.sun_intensity, 50.0);
		assert_eq!(sample.sky_exposure_ev, 0.0);
		assert_eq!(sample.ambient_linear, [0.5; 3]);
		assert_eq!(sample.fog_density, 0.5);
		assert_eq!(sample.precipitation_scale, 0.5);
		assert_eq!(sample.wet_intensity, 0.5);
		assert!(
			DVec3::from_array(sample.sun_direction.map(f64::from))
				.abs_diff_eq(DVec3::new(1.0, 1.0, 0.0).normalize(), 1e-7)
		);
		assert_eq!(model.evaluate(15), Some(sample));
		assert_eq!(model.evaluate(27), Some(sample));
		assert_eq!(model.evaluate(0).unwrap().sun_direction, [1.0, 0.0, 0.0]);
		assert_eq!(model.evaluate(6).unwrap().sun_direction, [0.0, 1.0, 0.0]);
	}

	#[test]
	fn antipodes_take_a_repeatable_tied_cardinal_path() {
		let mut model = fixture();
		model.keyframes[1].values.sun_direction = [-1.0, 0.0, 0.0];
		let midpoint = model.evaluate(3).unwrap().sun_direction;
		assert!(midpoint[0].abs() < 1e-6);
		assert_eq!(midpoint[1], 1.0);
		assert_eq!(midpoint[2], 0.0);

		model.keyframes[1].values.sun_direction = [-1.0, 0.0, 1e-6];
		let midpoint = model.evaluate(3).unwrap().sun_direction;
		assert!(midpoint[0].abs() < 1e-6);
		assert_eq!(midpoint[1], 0.0);
		assert_eq!(midpoint[2], 1.0);
	}

	#[test]
	fn longest_cycle_wraps_without_overflow_even_when_zero_is_not_a_key() {
		let mut model = fixture();
		model.duration_ticks = u32::MAX;
		model.start_phase_ticks = u32::MAX - 1;
		model.keyframes[0].tick = 2;
		model.keyframes[1].tick = u32::MAX - 2;
		model.validate().unwrap();
		let mut time = EnvironmentClock::new(&model, &scene("world")).unwrap();
		assert_eq!(model.evaluate(0).unwrap().wet_intensity, 0.5);
		assert!(time.advance(&model).unwrap().is_none());
		assert_eq!(time.phase_ticks(), 0);
		assert!(time.advance(&model).unwrap().is_none());
		assert!(
			time.advance(&model).unwrap().is_none(),
			"Dawn is unbound in the world"
		);
		assert_eq!(time.phase_ticks(), 2);
		assert_eq!(
			model.evaluate(time.phase_ticks()).unwrap().wet_intensity,
			0.0
		);
	}

	#[test]
	fn crossings_follow_current_member_and_committed_transitions_carry_phase() {
		let model = fixture();
		let mut time = EnvironmentClock::new(&model, &scene("world")).unwrap();
		assert_eq!(time.phase_ticks(), 5);
		let cue = time.advance(&model).unwrap().unwrap();
		assert_eq!(cue.tick, 6);
		assert_eq!(cue.slot, &key("rain"));
		assert_eq!(cue.sequence_instance, &key("rain-world"));
		time.enter(&model, &scene("valley")).unwrap();
		assert_eq!(time.phase_ticks(), 6);
		for _ in 7..24 {
			assert!(time.advance(&model).unwrap().is_none());
		}
		let cue = time.advance(&model).unwrap().unwrap();
		assert_eq!(cue.tick, 0);
		assert_eq!(cue.sequence_instance, &key("dawn-valley"));
		for _ in 1..6 {
			assert!(time.advance(&model).unwrap().is_none());
		}
		let cue = time.advance(&model).unwrap().unwrap();
		assert_eq!(cue.sequence_instance, &key("rain-valley"));

		let before = time.clone();
		assert!(time.enter(&model, &scene("absent")).is_err());
		assert_eq!(time, before);
		let mut second = model.clone();
		second.id = key("another-profile");
		second.start_phase_ticks = 17;
		time.enter(&second, &scene("valley")).unwrap();
		assert_eq!(time.profile_id(), &second.id);
		assert_eq!(time.phase_ticks(), 17);
		assert_eq!(
			EnvironmentClock::new(&second, &scene("valley"))
				.unwrap()
				.phase_ticks(),
			17
		);
	}

	#[test]
	fn single_tick_profile_is_constant_and_one_crossing_occurs_per_cycle() {
		let mut model = fixture();
		model.keyframes.truncate(1);
		for member in &mut model.members {
			member.cue_bindings.remove(&key("rain"));
		}
		model.duration_ticks = 1;
		model.start_phase_ticks = 0;
		model.validate().unwrap();
		let mut time = EnvironmentClock::new(&model, &scene("valley")).unwrap();
		assert_eq!(model.evaluate(u32::MAX), model.evaluate(0));
		for _ in 0..2 {
			let cue = time.advance(&model).unwrap().unwrap();
			assert_eq!(cue.tick, 0);
			assert_eq!(cue.sequence_instance, &key("dawn-valley"));
		}
	}

	#[test]
	fn serde_round_trips_and_profile_rejects_invalid_content() {
		let model = fixture();
		let encoded = serde_json::to_value(&model).unwrap();
		assert_eq!(encoded["schema_version"], 1);
		assert_eq!(encoded["keyframes"][1]["values"]["wet_intensity"], 1.0);
		assert_eq!(encoded["members"][1]["cue_bindings"]["dawn"], "dawn-valley");
		assert_eq!(
			serde_json::from_value::<EnvironmentProfile>(encoded).unwrap(),
			model
		);
		assert!(
			serde_json::from_str::<EnvironmentLibrary>("{}")
				.unwrap()
				.is_empty()
		);

		let mut invalid = model.clone();
		invalid.keyframes[1].tick = 0;
		assert!(invalid.validate().is_err());
		invalid = model.clone();
		invalid.keyframes[1].values.sun_direction = [f32::NAN; 3];
		assert!(invalid.validate().is_err());
		invalid = model.clone();
		invalid.keyframes[1].values.precipitation_scale = 1.01;
		assert!(invalid.validate().is_err());
		invalid = model.clone();
		invalid.members[0]
			.cue_bindings
			.insert(key("unknown-cue"), key("instance"));
		assert!(invalid.validate().is_err());
		invalid = model.clone();
		invalid
			.keyframes
			.resize(MAX_ENVIRONMENT_KEYS + 1, model.keyframes[1].clone());
		assert!(invalid.validate().is_err());
		invalid = model;
		invalid.start_phase_ticks = invalid.duration_ticks;
		assert!(invalid.validate().is_err());
	}

	#[test]
	fn library_rejects_cross_scene_cues_duplicates_and_profile_overflow() {
		let model = fixture();
		let mut catalog = SceneCatalog::default();
		let mut sequences = SequenceLibrary::default();
		for member in &model.members {
			let path = format!("scenes/{}.json", member.scene_id.as_str());
			catalog
				.insert(SceneDescriptor::new(member.scene_id.clone(), path).unwrap())
				.unwrap();
			for instance in member.cue_bindings.values() {
				sequences.instances.push(SequenceInstance {
					id: instance.clone(),
					scene_id: member.scene_id.clone(),
					sequence_id: key("sequence"),
					bindings: BTreeMap::new(),
					trigger: None,
					once_per_entry: false,
				});
			}
		}
		let library = EnvironmentLibrary {
			profiles: vec![model.clone()],
		};
		library.validate_catalog(&catalog, &sequences).unwrap();
		sequences.instances[0].scene_id = scene("valley");
		assert!(library.validate_catalog(&catalog, &sequences).is_err());
		sequences.instances[0].scene_id = scene("world");
		let mut another = model.clone();
		another.id = key("second");
		let duplicated = EnvironmentLibrary {
			profiles: vec![model.clone(), another],
		};
		assert!(duplicated.validate_catalog(&catalog, &sequences).is_err());
		let large = EnvironmentLibrary {
			profiles: vec![model; MAX_ENVIRONMENT_PROFILES + 1],
		};
		assert!(large.validate_catalog(&catalog, &sequences).is_err());
	}

	#[test]
	fn scene_binding_requires_an_enabled_directional_sun_in_active_hierarchy() {
		let mut model = fixture();
		model.members[0].sun = Some(key("sun"));
		let library = EnvironmentLibrary {
			profiles: vec![model],
		};
		let sun = LightComponent {
			id: ComponentId::new("light").unwrap(),
			enabled: true,
			settings: LightSettings {
				kind: LightKind::Directional,
				color: [1.0; 3],
				intensity: 1.0,
				range: 1.0,
				spot: None,
			},
		};
		let mut group = EntityData::new(key("group"), "Group", NO_MESH_PATH);
		group.active = false;
		let mut star = EntityData::new(key("sun"), "Sun", NO_MESH_PATH);
		star.parent = Some(group.key.clone());
		star.light = Some(Box::new(sun));
		let mut document = SceneData {
			schema_version: CURRENT_SCHEMA_VERSION,
			entities: vec![group, star],
			bindings: BTreeMap::new(),
			camera: Default::default(),
			default_game_camera: None,
			environment: Default::default(),
			lights: Vec::new(),
			organization: Default::default(),
			navigation: None,
		};
		assert!(library.validate_scene(&scene("world"), &document).is_err());
		document.entities[0].active = true;
		library.validate_scene(&scene("world"), &document).unwrap();
		document.entities[1].light.as_mut().unwrap().settings.kind = LightKind::Point;
		assert!(library.validate_scene(&scene("world"), &document).is_err());

		document.entities[1].light.as_mut().unwrap().settings.kind = LightKind::Directional;
		let mut library = library;
		library.profiles[0].members[0].precipitation = Some(key("group"));
		assert!(library.validate_scene(&scene("world"), &document).is_err());
		document.entities[0].particle_emitter = Some(ParticleEmitterComponent {
			id: ComponentId::new("rain").unwrap(),
			enabled: true,
			settings: Default::default(),
		});
		library.validate_scene(&scene("world"), &document).unwrap();
		document.entities[0]
			.particle_emitter
			.as_mut()
			.unwrap()
			.enabled = false;
		assert!(library.validate_scene(&scene("world"), &document).is_err());
	}
}
