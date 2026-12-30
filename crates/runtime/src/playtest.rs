//! Shared native playtest playback and file handling for Editor and Player.

mod files;
#[cfg(test)]
mod tests;

use std::{
	collections::{HashSet, VecDeque},
	time::{Duration, Instant},
};

use engine_core::{
	Engine, InputButton,
	camera_input::CameraIntent,
	command::PlayStatusDto,
	input::{ControllerBindings, PhysicalGamepadSample},
	playtest_trace::{
		PlaytestEnd, PlaytestIdentity, PlaytestObservation, PlaytestRecord, PlaytestRouteSummary,
		PlaytestTrace,
	},
	project::ProjectData,
	scene_catalog::SceneId,
	simulation_session::TickOutcome,
};

pub use files::{read_trace, validate_trace_output, write_trace};

const TRANSITION_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq)]
pub enum ReplayAction {
	Pointer(Option<[f32; 3]>),
	Buttons(Vec<InputButton>),
	Controller(PhysicalGamepadSample),
	Look(CameraIntent),
	Pause(bool),
	Tick {
		elapsed: f64,
	},
	WaitForTransition,
	/// The cursor consumed a route observation or a confirmed transition.
	Continue,
	Complete,
}

/// A native host provides actual step outcomes and lets its normal scene
/// transition path publish any recorded destination. The driver never loads a
/// scene or advances the authored project.
pub struct PlaytestReplay {
	trace: PlaytestTrace,
	run_id: Option<String>,
	scene: SceneId,
	generation: u64,
	paused: bool,
	global_tick: u32,
	local_tick: u64,
	next_record: usize,
	record_steps: u32,
	tick_in_flight: bool,
	transition_since: Option<Instant>,
	observations: VecDeque<PlaytestObservation>,
	complete: bool,
}

impl PlaytestReplay {
	pub fn new(
		trace: PlaytestTrace,
		identity: &PlaytestIdentity,
		project: &ProjectData,
	) -> Result<Self, String> {
		trace.validate()?;
		trace.verify_identity(identity)?;
		trace.validate_project_scenes(project)?;
		Ok(Self {
			scene: identity.entry_scene_id.clone(),
			trace,
			run_id: None,
			generation: 0,
			paused: false,
			global_tick: 0,
			local_tick: 0,
			next_record: 0,
			record_steps: 0,
			tick_in_flight: false,
			transition_since: None,
			observations: VecDeque::new(),
			complete: false,
		})
	}

	pub fn begin(
		&mut self,
		status: &PlayStatusDto,
		initial_position: Option<PlaytestObservation>,
	) -> Result<(), String> {
		if self.run_id.is_some()
			|| status.scene_id != self.scene
			|| status.scene_generation != 0
			|| status.paused
			|| status.pending_scene_id.is_some()
		{
			return Err(self.failure("Replay needs a fresh isolated Play run in its entry scene"));
		}
		self.run_id = Some(status.run_id.clone());
		self.observations.extend(initial_position);
		Ok(())
	}

	pub fn identity(&self) -> &PlaytestIdentity {
		&self.trace.identity
	}

	/// Process one trace record or request a single committed step. Call
	/// `accept_tick` with its actual host result before requesting another action.
	pub fn next(
		&mut self,
		status: &PlayStatusDto,
		initial_position: Option<PlaytestObservation>,
	) -> Result<ReplayAction, String> {
		if self.run_id.as_deref() != Some(status.run_id.as_str()) {
			return Err(self.failure("Play run was cancelled or replaced"));
		}
		if self.tick_in_flight {
			return Err(self.failure("A requested fixed step has no committed outcome"));
		}
		if let Some(failed) = &status.failed_scene_id {
			return Err(self.failure(&format!("Scene transition to {} failed", failed.as_str())));
		}
		if let Some(PlaytestRecord::Transition {
			scene_id,
			scene_generation,
			..
		}) = self.trace.records.get(self.next_record)
		{
			return self.transition(
				status,
				initial_position,
				scene_id.clone(),
				*scene_generation,
			);
		}
		if status.scene_id != self.scene
			|| status.scene_generation != self.generation
			|| (status.paused != self.paused && status.pending_scene_id.is_none())
		{
			return Err(self.failure("Unexpected scene or pause state"));
		}
		let Some(record) = self.trace.records.get(self.next_record) else {
			if self.trace.end == PlaytestEnd::Complete {
				if status.pending_scene_id.is_some() {
					return Err(self.failure(
						"Game requested an unrecorded scene transition at the end of the trace",
					));
				}
				self.require_no_observations()?;
			}
			self.complete = true;
			return Ok(ReplayAction::Complete);
		};
		let action = match record {
			PlaytestRecord::Position {
				actor, position, ..
			} => {
				let matches = matches!(self.observations.front(), Some(PlaytestObservation::Position {
					scene_tick, actor: actual_actor, position: actual_position,
				}) if *scene_tick == self.local_tick && actual_actor == actor && actual_position == position);
				if !matches {
					return Err(self.failure("Actor position differs from the trace"));
				}
				self.observations.pop_front();
				ReplayAction::Continue
			}
			PlaytestRecord::Checkpoint { name, .. } => {
				let matches = matches!(self.observations.front(), Some(PlaytestObservation::Checkpoint {
					scene_tick, name: actual,
				}) if *scene_tick == self.local_tick && actual == name);
				if !matches {
					return Err(self.failure(&format!("Expected checkpoint {name}")));
				}
				self.observations.pop_front();
				ReplayAction::Continue
			}
			PlaytestRecord::Tick { count } => {
				self.require_no_observations()?;
				if status.pending_scene_id.is_some() {
					return Err(
						self.failure("A scene transition interrupted a recorded fixed step")
					);
				}
				if self.record_steps == 0 {
					self.record_steps = *count;
				}
				self.tick_in_flight = true;
				return Ok(ReplayAction::Tick {
					elapsed: f64::from(self.trace.identity.fixed_hz).recip(),
				});
			}
			PlaytestRecord::Pointer { sample } => ReplayAction::Pointer(*sample),
			PlaytestRecord::Buttons { held } => ReplayAction::Buttons(held.clone()),
			PlaytestRecord::Look {
				yaw_delta,
				pitch_delta,
				log_distance_delta,
			} => ReplayAction::Look(CameraIntent {
				yaw_delta: *yaw_delta,
				pitch_delta: *pitch_delta,
				log_distance_delta: *log_distance_delta,
			}),
			PlaytestRecord::Controller {
				left_x,
				left_y,
				right_x,
				right_y,
				face_buttons,
			} => ReplayAction::Controller(PhysicalGamepadSample {
				left_x: *left_x,
				left_y: *left_y,
				right_x: *right_x,
				right_y: *right_y,
				face_buttons: *face_buttons,
				..Default::default()
			}),
			PlaytestRecord::Pause { paused } => {
				self.paused = *paused;
				ReplayAction::Pause(*paused)
			}
			PlaytestRecord::Transition { .. } => unreachable!("handled before active-scene check"),
		};
		self.next_record += 1;
		Ok(action)
	}

	pub fn accept_tick(&mut self, outcome: &TickOutcome) -> Result<(), String> {
		if !self.tick_in_flight
			|| outcome.steps != 1
			|| outcome.pending_steps != 0
			|| outcome.tick != self.local_tick + 1
			|| outcome.dropped_seconds != 0.0
		{
			return Err(self.failure("Host did not commit the requested fixed step"));
		}
		self.tick_in_flight = false;
		self.global_tick += 1;
		self.local_tick = outcome.tick;
		self.record_steps -= 1;
		if self.record_steps == 0 {
			self.next_record += 1;
		}
		self.observations
			.extend(outcome.playtest_observations.iter().cloned());
		Ok(())
	}

	pub fn summary(&self) -> Result<PlaytestRouteSummary, String> {
		if !self.complete {
			return Err(self.failure("Replay ended before all verified records"));
		}
		self.trace.summary()
	}

	/// Give host-side errors the same scene, tick, and record context as a mismatch.
	pub fn failure(&self, message: &str) -> String {
		format!(
			"Playtest scene {} at tick {} (record {}): {message}",
			self.scene.as_str(),
			self.global_tick,
			self.next_record + 1
		)
	}

	fn transition(
		&mut self,
		status: &PlayStatusDto,
		initial: Option<PlaytestObservation>,
		to: SceneId,
		generation: u64,
	) -> Result<ReplayAction, String> {
		self.require_no_observations()?;
		if status.scene_id == to && status.scene_generation == generation {
			if status.paused != self.paused {
				return Err(self.failure("Scene transition changed the replay pause state"));
			}
			self.scene = to;
			self.generation = generation;
			self.local_tick = 0;
			self.next_record += 1;
			self.transition_since = None;
			self.observations.extend(initial);
			return Ok(ReplayAction::Continue);
		}
		if status.scene_id != self.scene
			|| status.scene_generation != self.generation
			|| status.pending_scene_id.as_ref() != Some(&to)
		{
			return Err(self.failure(&format!(
				"Game did not request the recorded scene {}",
				to.as_str()
			)));
		}
		if self
			.transition_since
			.get_or_insert_with(Instant::now)
			.elapsed()
			>= TRANSITION_TIMEOUT
		{
			return Err(self.failure(&format!(
				"Timed out preparing recorded scene {}",
				to.as_str()
			)));
		}
		Ok(ReplayAction::WaitForTransition)
	}

	fn require_no_observations(&self) -> Result<(), String> {
		if self.observations.is_empty() {
			Ok(())
		} else {
			Err(self.failure("Game produced an unexpected route observation"))
		}
	}
}

/// Submit a portable sample to Editor's core route. The legacy format stores
/// resolved A/X actions. The typed layout takes the complete physical sample.
pub fn replay_engine_input(
	engine: &mut Engine,
	held: &[InputButton],
	sample: PhysicalGamepadSample,
) -> Result<(), String> {
	let codes: HashSet<_> = held
		.iter()
		.filter_map(|button| match button {
			InputButton::Key(key) => Some(key.physical_code()),
			InputButton::Mouse(button) => button.input_code().map(str::to_owned),
		})
		.collect();
	engine.set_action_controls_from_codes(
		&codes,
		sample,
		ControllerBindings::default().resolve(sample),
	)
}
