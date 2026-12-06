//! Scoped scene observations produced from the same world and triggers as Play.

use super::SimulationSession;
use crate::{
	EntityKey,
	playtest_trace::{
		MAX_PLAYTEST_RECORDS, PLAYTEST_POSITION_CADENCE_TICKS, PlaytestObservation,
		playtest_checkpoint_name,
	},
	triggers::{TriggerEvent, TriggerPhase},
	world::RuntimeWorld,
};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct PlaytestSampler {
	checkpoints: BTreeMap<EntityKey, Vec<String>>,
}

impl PlaytestSampler {
	fn new(world: &RuntimeWorld) -> Self {
		let mut sampler = Self::default();
		for (binding, target) in &world.data().bindings {
			let Some(name) = playtest_checkpoint_name(binding) else {
				continue;
			};
			if world
				.entity_index(target)
				.and_then(|index| world.effective_collider(index))
				.is_some_and(|collider| collider.interaction().sensor)
			{
				sampler
					.checkpoints
					.entry(target.clone())
					.or_default()
					.push(name.to_owned());
			}
		}
		sampler
	}

	pub(super) fn checkpoints(
		&self,
		trigger_events: &[TriggerEvent],
		actor: &EntityKey,
		output: &mut Vec<PlaytestObservation>,
	) {
		for event in trigger_events {
			if event.phase != TriggerPhase::Enter || &event.other != actor {
				continue;
			}
			if let Some(checkpoints) = self.checkpoints.get(&event.sensor) {
				for name in checkpoints {
					if output.len() == MAX_PLAYTEST_RECORDS {
						return;
					}
					output.push(PlaytestObservation::Checkpoint {
						scene_tick: event.step,
						name: name.clone(),
					});
				}
			}
		}
	}

	pub(super) fn sample_position(
		world: &RuntimeWorld,
		actor: &EntityKey,
		scene_tick: u64,
		output: &mut Vec<PlaytestObservation>,
	) {
		if output.len() < MAX_PLAYTEST_RECORDS
			&& let Some(position) = Self::position(world, actor, scene_tick)
		{
			output.push(position);
		}
	}

	pub(super) fn position(
		world: &RuntimeWorld,
		actor: &EntityKey,
		scene_tick: u64,
	) -> Option<PlaytestObservation> {
		if !scene_tick.is_multiple_of(u64::from(PLAYTEST_POSITION_CADENCE_TICKS)) {
			return None;
		}
		let index = world.entity_index(actor)?;
		let position = world.world_matrices()[index].w_axis.truncate();
		position.is_finite().then(|| PlaytestObservation::Position {
			scene_tick,
			actor: actor.clone(),
			position: position.to_array(),
		})
	}
}

impl SimulationSession {
	pub(crate) fn accepts_playtest_controls(&self) -> bool {
		!self.paused
			&& !self.inputs.awaiting_neutral
			&& (!self.possession.managed || self.possession.owner.is_some())
	}

	pub(crate) fn playtest_needs_neutral_input(&self) -> bool {
		self.inputs.awaiting_neutral
	}

	pub(crate) fn set_playtest_observing(&mut self, enabled: bool) {
		self.playtest_sampler = enabled.then(|| PlaytestSampler::new(&self.world));
	}

	pub(crate) fn playtest_initial_position(&self) -> Option<PlaytestObservation> {
		if self.tick_index() != 0 {
			return None;
		}
		PlaytestSampler::position(
			&self.world,
			self.playtest_actor(&self.possession)?,
			self.tick_index(),
		)
	}

	pub(super) fn playtest_actor<'a>(
		&'a self,
		possession: &'a super::possession::LocalPossession,
	) -> Option<&'a EntityKey> {
		if possession.managed {
			Some(&possession.owner.as_ref()?.key)
		} else {
			self.controlled_targets.first()
		}
	}
}
