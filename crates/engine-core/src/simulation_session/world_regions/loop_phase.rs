//! Persistent phase for a region-owned, local visual animation loop.

use serde::{Deserialize, Serialize};

use super::{PreparedRegionAnimation, SimulationSession};
use crate::{
	EntityKey, runtime_lifecycle::RuntimeLifecycle, scene_catalog::SceneId, world::RuntimeWorld,
};

use crate::animation::{
	AnimationAsset, AnimationComponent, AnimationPlayback, MAX_ANIMATION_ELAPSED_TICKS,
	PreparedAnimationBindings,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LoopPhase {
	source_sha256: String,
	clip_index: u32,
	speed_numerator: u16,
	speed_denominator: u16,
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	environment_time: bool,
	elapsed_ticks: u64,
}

impl LoopPhase {
	pub(super) fn elapsed_ticks(&self) -> u64 {
		self.elapsed_ticks
	}
	pub(super) fn capture(
		component: &AnimationComponent,
		asset: &AnimationAsset,
		elapsed_ticks: u64,
	) -> Result<Self, String> {
		let AnimationPlayback::SingleClip {
			clip_index,
			looping: true,
		} = component.settings.playback
		else {
			return Err("Only an animated region loop can retain a phase".into());
		};
		let phase = Self {
			source_sha256: asset.source_sha256.clone(),
			clip_index,
			speed_numerator: component.settings.speed_numerator,
			speed_denominator: component.settings.speed_denominator,
			environment_time: component.settings.environment_time,
			elapsed_ticks,
		};
		phase.validate()?;
		Ok(phase)
	}

	pub(super) fn validate(&self) -> Result<(), String> {
		if self.source_sha256.len() != 64
			|| !self
				.source_sha256
				.bytes()
				.all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
			|| self.clip_index >= 32
			|| self.elapsed_ticks > MAX_ANIMATION_ELAPSED_TICKS
		{
			return Err("Region loop phase has an invalid clip source, slot or tick count".into());
		}
		let numerator = u32::from(self.speed_numerator);
		let denominator = u32::from(self.speed_denominator);
		if !(1..=16).contains(&numerator)
			|| !(1..=16).contains(&denominator)
			|| numerator > denominator * 4
			|| numerator * 4 < denominator
		{
			return Err("Region loop phase has an invalid speed ratio".into());
		}
		Ok(())
	}

	/// An authored replacement begins at zero. A corrupt record is an error.
	pub(super) fn matching_elapsed_ticks(
		&self,
		component: &AnimationComponent,
		asset: &AnimationAsset,
	) -> Result<Option<u64>, String> {
		self.validate()?;
		let current = Self::capture(component, asset, self.elapsed_ticks)?;
		Ok((current == *self).then_some(self.elapsed_ticks))
	}
}

impl SimulationSession {
	pub(super) fn prepare_region_animation(
		&self,
		scene_id: &SceneId,
		world: &RuntimeWorld,
		lifecycle: &RuntimeLifecycle,
		added_start: usize,
		removed: &[EntityKey],
		incoming_bindings: PreparedAnimationBindings,
	) -> Result<(Option<PreparedRegionAnimation>, Vec<EntityKey>), String> {
		let mut restarted = Vec::new();
		let mut loops = Vec::new();
		let saved = self.regions.saved.get(scene_id.as_str());
		for (index, entity) in world.data().entities[added_start..].iter().enumerate() {
			let phase = saved.and_then(|delta| delta.loop_phases.get(&entity.key));
			let Some(component) = &entity.animation else {
				if phase.is_some() {
					restarted.push(entity.key.clone());
				}
				continue;
			};
			let asset = incoming_bindings.get(&entity.key).ok_or_else(|| {
				format!(
					"Prepare the region's animation on {:?}",
					entity.key.as_str()
				)
			})?;
			let elapsed_ticks = if let Some(phase) = phase {
				match phase.matching_elapsed_ticks(component, asset)? {
					Some(ticks) => ticks,
					None => {
						restarted.push(entity.key.clone());
						0
					}
				}
			} else {
				0
			};
			loops.push((added_start + index, elapsed_ticks));
		}
		if incoming_bindings.len() != loops.len() {
			return Err("Region animation preparation contains foreign bindings".into());
		}
		let animation = if !loops.is_empty()
			|| removed
				.iter()
				.any(|key| self.animation_bindings.contains_key(key))
		{
			let mut bindings = self.animation_bindings.clone();
			for key in removed {
				bindings.remove(key);
			}
			for (key, incoming) in incoming_bindings {
				// A new cell commonly reuses a decoded clip already resident elsewhere.
				let shared = bindings.values().find(|resident| {
					resident.source_sha256 == incoming.source_sha256
						&& resident.source_scene == incoming.source_scene
						&& resident.skin.source_mesh_node == incoming.skin.source_mesh_node
						&& resident.skin.source_skin == incoming.skin.source_skin
				});
				bindings.insert(key, shared.cloned().unwrap_or(incoming));
			}
			let bank = self.animations.prepare_region_loops(
				world,
				lifecycle,
				&bindings,
				&loops,
				self.project.fixed_hz,
			)?;
			Some(PreparedRegionAnimation { bank, bindings })
		} else {
			None
		};
		Ok((animation, restarted))
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn loop_phase_persists_exact_timer_and_checks_limits() {
		let phase = LoopPhase {
			source_sha256: "a".repeat(64),
			clip_index: 1,
			speed_numerator: 3,
			speed_denominator: 2,
			environment_time: false,
			elapsed_ticks: 143,
		};
		assert!(phase.validate().is_ok());
		assert_eq!(
			serde_json::from_str::<LoopPhase>(&serde_json::to_string(&phase).unwrap()).unwrap(),
			phase
		);
		assert!(
			LoopPhase {
				elapsed_ticks: MAX_ANIMATION_ELAPSED_TICKS + 1,
				..phase.clone()
			}
			.validate()
			.is_err()
		);
		assert!(
			LoopPhase {
				speed_denominator: 0,
				..phase.clone()
			}
			.validate()
			.is_err()
		);
		assert!(
			LoopPhase {
				source_sha256: "A".repeat(64),
				..phase
			}
			.validate()
			.is_err()
		);
	}
}
