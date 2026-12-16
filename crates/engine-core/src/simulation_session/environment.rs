//! Transient environment state and deterministic cue evidence.

use super::{
	SimulationSession,
	sequence::{SequenceDirector, SequenceQueueError},
};
use crate::{
	environment_profile::{
		EnvironmentCue, EnvironmentCueDelivery, EnvironmentCueStatus, RuntimeEnvironment,
	},
	scene_catalog::SceneId,
	sequence::{SequenceEvent, SequenceLibrary},
};
use sha2::{Digest, Sha256};

#[derive(Default, Clone)]
pub(super) struct EnvironmentCueHistory {
	count: u64,
	digest: [u8; 32],
}

pub(super) struct PendingCue<'a> {
	cue: EnvironmentCue<'a>,
	rejection: Option<EnvironmentCueStatus>,
}

impl<'a> PendingCue<'a> {
	pub(super) fn queue(
		cue: EnvironmentCue<'a>,
		director: &mut SequenceDirector,
		library: &SequenceLibrary,
		scene: &SceneId,
	) -> Self {
		let rejection = director
			.queue(library, scene, cue.sequence_instance)
			.err()
			.map(|error| match error {
				SequenceQueueError::Busy => EnvironmentCueStatus::Busy,
				SequenceQueueError::Completed => EnvironmentCueStatus::Completed,
				SequenceQueueError::Unavailable => EnvironmentCueStatus::Unavailable,
			});
		Self { cue, rejection }
	}

	pub(super) fn finish(self, tick: u64, events: &[SequenceEvent]) -> EnvironmentCueDelivery {
		let cue = self.cue;
		let status = self
			.rejection
			.unwrap_or_else(|| delivered_cue_status(events, cue.sequence_instance, tick));
		EnvironmentCueDelivery {
			tick,
			phase_ticks: cue.tick,
			slot: cue.slot.clone(),
			sequence_instance: cue.sequence_instance.clone(),
			status,
		}
	}
}

impl SimulationSession {
	pub fn environment(&self) -> Option<&RuntimeEnvironment> {
		self.environment.as_ref()
	}

	/// Carry forward only committed clock state and cue evidence when replacing a scene.
	pub(crate) fn continue_environment_from(&mut self, source: &Self) -> Result<(), String> {
		if let (Some(previous), Some(next)) = (&source.environment, &mut self.environment)
			&& next.profile_id == previous.profile_id
		{
			let profile = self
				.project
				.environment_profile_for(&self.scene_id)
				.ok_or("Active environment profile could not be resolved")?;
			self.environment_clock = source.environment_clock;
			next.phase_ticks = previous.phase_ticks % profile.duration_ticks;
			next.values = profile
				.evaluate(next.phase_ticks)
				.ok_or("Invalid active environment profile")?;
		}
		self.environment_cues = source.environment_cues.clone();
		Ok(())
	}
}

impl EnvironmentCueHistory {
	pub(super) fn record(
		&mut self,
		scene: &crate::scene_catalog::SceneId,
		cues: &[EnvironmentCueDelivery],
	) {
		for cue in cues {
			let mut hash = Sha256::new();
			hash.update(b"game-engine.environment-cue-v1\0");
			hash.update(self.digest);
			for identifier in [
				scene.as_str(),
				cue.slot.as_str(),
				cue.sequence_instance.as_str(),
			] {
				hash.update((identifier.len() as u64).to_le_bytes());
				hash.update(identifier.as_bytes());
			}
			hash.update(cue.tick.to_le_bytes());
			hash.update(cue.phase_ticks.to_le_bytes());
			hash.update([match cue.status {
				EnvironmentCueStatus::Started => 0,
				EnvironmentCueStatus::Cancelled => 1,
				EnvironmentCueStatus::Busy => 2,
				EnvironmentCueStatus::Completed => 3,
				EnvironmentCueStatus::Unavailable => 4,
			}]);
			self.digest = hash.finalize().into();
			self.count = self.count.saturating_add(1);
		}
	}

	pub(super) fn replay_state(&self, effective: Option<&RuntimeEnvironment>) -> serde_json::Value {
		serde_json::json!({ "effective": effective, "cue_count": self.count, "cue_sha256": self.digest })
	}
}

fn delivered_cue_status(
	events: &[SequenceEvent],
	cue: &crate::EntityKey,
	tick: u64,
) -> EnvironmentCueStatus {
	if events.iter().any(|event| {
		matches!(event,
		SequenceEvent::Cancelled { instance, tick: at } if instance == cue && *at == tick)
	}) {
		EnvironmentCueStatus::Cancelled
	} else if events.iter().any(|event| {
		matches!(event,
		SequenceEvent::Started { instance, tick: at } if instance == cue && *at == tick)
	}) {
		EnvironmentCueStatus::Started
	} else {
		EnvironmentCueStatus::Unavailable
	}
}
