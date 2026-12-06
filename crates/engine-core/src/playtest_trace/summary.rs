//! Position-based route evidence and comparison without rerunning either trace.

use super::{
	PLAYTEST_POSITION_CADENCE_TICKS, PlaytestEnd, PlaytestIdentity, PlaytestRecord, PlaytestTrace,
};
use crate::{EntityKey, scene_catalog::SceneId};
use serde::{Deserialize, Serialize};

const IDLE_DISTANCE_METRES: f64 = 0.05;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlaytestRouteSummary {
	pub identity: PlaytestIdentity,
	pub end: PlaytestEnd,
	pub elapsed_ticks: u32,
	pub sampled_ticks: u32,
	pub idle_ticks: u32,
	pub position_samples: u32,
	pub scenes: Vec<PlaytestScene>,
	pub checkpoints: Vec<PlaytestCheckpoint>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlaytestScene {
	pub scene_id: SceneId,
	pub scene_generation: u64,
	pub entry_tick: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlaytestCheckpoint {
	pub name: String,
	pub scene_id: SceneId,
	pub scene_generation: u64,
	pub tick: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlaytestComparison {
	pub baseline: PlaytestRouteSummary,
	pub revised: PlaytestRouteSummary,
	pub same_identity: bool,
	pub same_checkpoint_order: bool,
	pub elapsed_seconds_delta: f64,
	pub idle_seconds_delta: f64,
}

impl PlaytestTrace {
	pub fn summary(&self) -> Result<PlaytestRouteSummary, String> {
		self.validate()?;
		let mut previous_position: Option<(u32, &EntityKey, &[f32; 3])> = None;
		let mut summary = PlaytestRouteSummary {
			identity: self.identity.clone(),
			end: self.end,
			elapsed_ticks: 0,
			sampled_ticks: 0,
			idle_ticks: 0,
			position_samples: 0,
			scenes: vec![PlaytestScene {
				scene_id: self.identity.entry_scene_id.clone(),
				scene_generation: 0,
				entry_tick: 0,
			}],
			checkpoints: Vec::new(),
		};
		for record in &self.records {
			match record {
				PlaytestRecord::Tick { count } => summary.elapsed_ticks += count,
				PlaytestRecord::Transition {
					scene_id,
					scene_generation,
					tick,
				} => {
					summary.scenes.push(PlaytestScene {
						scene_id: scene_id.clone(),
						scene_generation: *scene_generation,
						entry_tick: *tick,
					});
					previous_position = None;
				}
				PlaytestRecord::Position {
					tick,
					actor,
					position,
				} => {
					summary.position_samples += 1;
					if let Some((previous_tick, previous_actor, previous)) = previous_position
						&& previous_actor == actor
						&& tick - previous_tick == PLAYTEST_POSITION_CADENCE_TICKS
					{
						let duration = tick - previous_tick;
						summary.sampled_ticks += duration;
						let distance_squared: f64 = position
							.iter()
							.zip(previous)
							.map(|(a, b)| (f64::from(*a) - f64::from(*b)).powi(2))
							.sum();
						if distance_squared <= IDLE_DISTANCE_METRES.powi(2) {
							summary.idle_ticks += duration;
						}
					}
					previous_position = Some((*tick, actor, position));
				}
				PlaytestRecord::Checkpoint { tick, name } => {
					let scene = summary
						.scenes
						.last()
						.ok_or("Playtest trace needs an entry scene")?;
					summary.checkpoints.push(PlaytestCheckpoint {
						name: name.clone(),
						scene_id: scene.scene_id.clone(),
						scene_generation: scene.scene_generation,
						tick: *tick,
					});
				}
				_ => {}
			}
		}
		Ok(summary)
	}
}

impl PlaytestRouteSummary {
	/// Idle intervals estimate displacement between recorded samples of the same actor and scene.
	pub fn compare(self, revised: Self) -> PlaytestComparison {
		let elapsed_seconds_delta = seconds(revised.elapsed_ticks, &revised.identity)
			- seconds(self.elapsed_ticks, &self.identity);
		let idle_seconds_delta = seconds(revised.idle_ticks, &revised.identity)
			- seconds(self.idle_ticks, &self.identity);
		let same_identity = self.identity == revised.identity;
		let same_checkpoint_order = self
			.checkpoints
			.iter()
			.map(|checkpoint| (&checkpoint.scene_id, &checkpoint.name))
			.eq(revised
				.checkpoints
				.iter()
				.map(|checkpoint| (&checkpoint.scene_id, &checkpoint.name)));
		PlaytestComparison {
			baseline: self,
			revised,
			same_identity,
			same_checkpoint_order,
			elapsed_seconds_delta,
			idle_seconds_delta,
		}
	}
}

fn seconds(ticks: u32, identity: &PlaytestIdentity) -> f64 {
	f64::from(ticks) / f64::from(identity.fixed_hz.max(1))
}
