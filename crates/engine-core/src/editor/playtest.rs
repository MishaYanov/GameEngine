//! Transient recorder bound to the normal authored Play lifecycle.

use super::EditorSession;
use crate::{
	InputButton,
	game_session::GameSession,
	input::{ActionBinding, GamepadSample, InputProfile, MovementBindings, PhysicalGamepadSample},
	playtest_trace::{
		MAX_PLAYTEST_HELD_BUTTONS, PlaytestIdentity, PlaytestObservation, PlaytestRecord,
		PlaytestRecorder, PlaytestRecordingStatus, PlaytestScope, PlaytestTrace,
	},
	simulation_session::TickOutcome,
};
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct PlaytestCapture {
	armed: Option<(PlaytestIdentity, u64)>,
	observer: Option<Observer>,
	error: Option<String>,
	replaying: bool,
}

struct Observer {
	run_id: String,
	recorder: PlaytestRecorder,
	controls: AuthoredControls,
	held: Vec<InputButton>,
	controller: PhysicalGamepadSample,
	force_control_sample: bool,
}

#[derive(Default)]
struct AuthoredControls {
	buttons: Vec<(InputButton, String)>,
	left_stick: bool,
	right_stick: bool,
	face_buttons: [bool; 4],
}

impl EditorSession {
	pub fn arm_playtest_recording(&mut self, identity: PlaytestIdentity) -> Result<(), String> {
		self.require_edit()?;
		self.require_no_transaction()?;
		identity.validate()?;
		if identity.entry_scene_id != self.active_scene_id
			|| self.project.scene_path(&identity.entry_scene_id)? != identity.entry_scene_path
			|| identity.fixed_hz != self.project.fixed_hz
		{
			return Err(
				"Playtest identity must match the currently authored entry scene and fixed rate"
					.into(),
			);
		}
		if self.playtest.observer.is_some() {
			return Err("Finish or clear the previous playtest recording first".into());
		}
		self.playtest.error = None;
		self.playtest.armed = Some((identity, self.revision));
		Ok(())
	}

	pub fn finish_playtest_recording(&mut self) -> Result<PlaytestTrace, String> {
		if self.unsettled_playtest_transition() {
			return Err("Finish the current scene transition before exporting the playtest".into());
		}
		self.playtest.armed = None;
		if let Some(play) = &mut self.play {
			play.active_mut()
				.set_playtest_observing(self.playtest.replaying);
		}
		let observer = self.playtest.observer.take();
		if let Some(error) = self.playtest.error.take() {
			return Err(error);
		}
		observer
			.map(|observer| observer.recorder.finish())
			.ok_or("No playtest recording was started".into())
	}

	pub(super) fn note_playtest_stop(&mut self) {
		if self.unsettled_playtest_transition() {
			self.playtest.error = Some("Play ended during an unresolved scene transition. Cancel this recording and start again.".into());
		}
	}

	fn unsettled_playtest_transition(&self) -> bool {
		self.playtest.observer.as_ref().is_some_and(|observer| {
			!observer.recorder.is_full()
				&& self.play_status().is_some_and(|status| {
					status.run_id == observer.run_id
						&& (status.pending_scene_id.is_some() || status.failed_scene_id.is_some())
				})
		})
	}

	pub fn cancel_playtest_recording(&mut self) {
		self.playtest.armed = None;
		self.playtest.observer = None;
		self.playtest.error = None;
		if let Some(play) = &mut self.play {
			play.active_mut()
				.set_playtest_observing(self.playtest.replaying);
		}
	}

	pub fn playtest_recording_status(&self) -> PlaytestRecordingStatus {
		if self.playtest.error.is_some() {
			PlaytestRecordingStatus::Interrupted
		} else if self.playtest.armed.is_some() {
			PlaytestRecordingStatus::Armed
		} else if let Some(observer) = &self.playtest.observer {
			if observer.recorder.is_full() {
				PlaytestRecordingStatus::LimitReached
			} else if self
				.play
				.as_ref()
				.is_some_and(|play| play.run_id() == observer.run_id)
			{
				PlaytestRecordingStatus::Recording
			} else {
				PlaytestRecordingStatus::Ready
			}
		} else {
			PlaytestRecordingStatus::Idle
		}
	}

	pub fn set_playtest_replay_observing(&mut self, enabled: bool) -> Result<(), String> {
		let play = self
			.play
			.as_mut()
			.ok_or("Start an isolated Play run before observing a replay")?;
		if enabled && self.playtest.records_run(play.run_id()) {
			return Err("A Play run cannot record itself while replaying a trace".into());
		}
		self.playtest.replaying = enabled;
		let observing = enabled || self.playtest.records_run(play.run_id());
		play.active_mut().set_playtest_observing(observing);
		Ok(())
	}

	pub fn playtest_initial_position(&self) -> Option<PlaytestObservation> {
		self.play.as_ref()?.active().playtest_initial_position()
	}

	/// Hosts with a separate native routing path pass only the accepted gameplay sample here.
	pub fn record_accepted_playtest_controls(
		&mut self,
		owner: PlaytestScope<'_>,
		held: &[InputButton],
		physical: PhysicalGamepadSample,
	) {
		if let Some(play) = self.play.as_ref()
			&& play.active().accepts_playtest_controls()
			&& scope(play) == owner
		{
			self.playtest
				.controls(owner, |button, _| held.contains(&button), physical);
		}
	}

	pub(crate) fn record_accepted_playtest_codes(
		&mut self,
		held: &HashSet<String>,
		physical: PhysicalGamepadSample,
	) {
		if let Some(play) = self.play.as_ref()
			&& play.active().accepts_playtest_controls()
		{
			self.playtest
				.controls(scope(play), |_, code| held.contains(code), physical);
		}
	}

	/// Native Player calls this after processing its owned keyboard and controller sample.
	pub fn record_accepted_playtest_input(
		&mut self,
		input: &crate::InputState,
		physical: PhysicalGamepadSample,
		logical: GamepadSample,
	) {
		let Some(play) = &self.play else {
			return;
		};
		if self.playtest.records_run(play.run_id()) && play.active().accepts_playtest_controls() {
			let physical = if play.active().input_action_map().is_some() {
				physical
			} else {
				legacy_playtest_gamepad(logical)
			};
			self.playtest
				.controls(scope(play), |button, _| input.is_held(button), physical);
		}
	}

	pub(super) fn check_playtest_start(&self) -> Result<(), String> {
		if let Some((identity, revision)) = &self.playtest.armed
			&& (*revision != self.revision || identity.entry_scene_id != self.active_scene_id)
		{
			return Err(
				"The authored Play scope changed. Re-arm the playtest for the current scene."
					.into(),
			);
		}
		Ok(())
	}

	pub(super) fn playtest_is_armed(&self) -> bool {
		self.playtest.armed.is_some()
	}
}

impl PlaytestCapture {
	pub(super) fn begin(&mut self, play: &mut GameSession) {
		let Some((identity, _)) = self.armed.take() else {
			return;
		};
		self.observer = PlaytestRecorder::new(identity, play.run_id())
			.map(|recorder| Observer {
				run_id: play.run_id().to_owned(),
				recorder,
				controls: authored_controls(play),
				held: Vec::new(),
				controller: PhysicalGamepadSample::default(),
				force_control_sample: false,
			})
			.map_err(|error| self.error = Some(error))
			.ok();
		play.active_mut()
			.set_playtest_observing(self.observer.is_some());
		self.initial_position(play);
	}

	pub(super) fn committed(&mut self, play: &mut GameSession, outcome: &TickOutcome) {
		if outcome.steps == 0 || !self.records_run(play.run_id()) {
			return;
		}
		let recorder_tick = self
			.observer
			.as_ref()
			.map_or(0, |observer| observer.recorder.tick());
		let scope = scope(play);
		let mut previous_step = outcome.tick - u64::from(outcome.steps);
		let start = previous_step;
		for observation in &outcome.playtest_observations {
			let step = observation.scene_tick();
			if step > previous_step {
				self.record(
					scope,
					PlaytestRecord::Tick {
						count: (step - previous_step) as u32,
					},
				);
				previous_step = step;
			}
			self.record(
				scope,
				observation_record(observation, recorder_tick + (step - start) as u32),
			);
			if !self.records_run(scope.run_id) {
				break;
			}
		}
		if outcome.tick > previous_step {
			self.record(
				scope,
				PlaytestRecord::Tick {
					count: (outcome.tick - previous_step) as u32,
				},
			);
		}
		if play.active().playtest_needs_neutral_input()
			&& let Some(observer) = &mut self.observer
		{
			// Record the first accepted neutral sample even when its raw values
			// match the previous sample. Possession and sequence gates need the
			// same neutral rearm before a subsequent replayed press is admitted.
			observer.force_control_sample = true;
		}
		if !self.records_run(scope.run_id) {
			play.active_mut().set_playtest_observing(self.replaying);
		}
	}

	pub(super) fn transition(&mut self, play: &mut GameSession) {
		let recording = self.records_run(play.run_id());
		play.active_mut()
			.set_playtest_observing(recording || self.replaying);
		if !recording {
			return;
		}
		let Some(observer) = self.observer.as_mut() else {
			return;
		};
		let tick = observer.recorder.tick();
		observer.held.clear();
		observer.controller = PhysicalGamepadSample::default();
		observer.force_control_sample = false;
		observer.controls = authored_controls(play);
		self.record(
			scope(play),
			PlaytestRecord::Transition {
				scene_id: play.active().scene_id().clone(),
				scene_generation: play.scene_generation(),
				tick,
			},
		);
		self.initial_position(play);
	}

	pub(super) fn stop(&mut self) {
		self.replaying = false;
	}

	pub(super) fn record(&mut self, scope: PlaytestScope<'_>, record: PlaytestRecord) {
		let Some(observer) = self
			.observer
			.as_mut()
			.filter(|observer| self.error.is_none() && !observer.recorder.is_full())
		else {
			return;
		};
		if let Err(error) = observer.recorder.record(scope, record) {
			self.error = Some(format!("Playtest recording interrupted: {error}"));
		}
	}

	pub(super) fn records_run(&self, run_id: &str) -> bool {
		self.error.is_none()
			&& self
				.observer
				.as_ref()
				.is_some_and(|observer| observer.run_id == run_id && !observer.recorder.is_full())
	}

	pub(super) fn neutralize(&mut self, scope: PlaytestScope<'_>) {
		if let Some(observer) = self.observer.as_mut()
			&& observer.run_id == scope.run_id
		{
			observer.held.clear();
			observer.controller = PhysicalGamepadSample::default();
		}
	}

	fn initial_position(&mut self, play: &GameSession) {
		if let Some(observer) = &self.observer
			&& let Some(observation) = play.active().playtest_initial_position()
		{
			self.record(
				scope(play),
				observation_record(&observation, observer.recorder.tick()),
			);
		}
	}

	fn controls(
		&mut self,
		scope: PlaytestScope<'_>,
		mut is_held: impl FnMut(InputButton, &str) -> bool,
		mut controller: PhysicalGamepadSample,
	) {
		let Some(observer) = self.observer.as_mut().filter(|observer| {
			observer.run_id == scope.run_id
				&& observer.recorder.scene_generation() == scope.scene_generation
				&& !observer.recorder.is_full()
				&& self.error.is_none()
		}) else {
			return;
		};
		controller.menu = Default::default();
		controller.face_buttons = std::array::from_fn(|index| {
			controller.face_buttons[index] && observer.controls.face_buttons[index]
		});
		if !observer.controls.left_stick {
			controller.left_x = 0;
			controller.left_y = 0;
		}
		if !observer.controls.right_stick {
			controller.right_x = 0;
			controller.right_y = 0;
		}
		let mut held = [None; MAX_PLAYTEST_HELD_BUTTONS];
		let mut length = 0;
		for (button, code) in &observer.controls.buttons {
			if is_held(*button, code) {
				let Some(slot) = held.get_mut(length) else {
					observer.recorder.reach_limit();
					return;
				};
				*slot = Some(*button);
				length += 1;
			}
		}
		let forced = std::mem::take(&mut observer.force_control_sample);
		if forced || !held.into_iter().flatten().eq(observer.held.iter().copied()) {
			observer.held.clear();
			observer.held.extend(held.into_iter().flatten());
			self.record(
				scope,
				PlaytestRecord::Buttons {
					held: held.into_iter().flatten().collect(),
				},
			);
		}
		if let Some(observer) = self.observer.as_mut()
			&& (forced || observer.controller != controller)
		{
			observer.controller = controller;
			self.record(
				scope,
				PlaytestRecord::Controller {
					left_x: controller.left_x,
					left_y: controller.left_y,
					right_x: controller.right_x,
					right_y: controller.right_y,
					face_buttons: controller.face_buttons,
				},
			);
		}
	}
}

pub(super) fn scope(play: &GameSession) -> PlaytestScope<'_> {
	PlaytestScope {
		run_id: play.run_id(),
		scene_generation: play.scene_generation(),
	}
}

pub(crate) fn legacy_playtest_gamepad(logical: GamepadSample) -> PhysicalGamepadSample {
	PhysicalGamepadSample {
		left_x: logical.left_x,
		left_y: logical.left_y,
		face_buttons: [logical.jump, false, logical.interact, false],
		..Default::default()
	}
}

fn observation_record(observation: &PlaytestObservation, tick: u32) -> PlaytestRecord {
	match observation {
		PlaytestObservation::Position {
			actor, position, ..
		} => PlaytestRecord::Position {
			tick,
			actor: actor.clone(),
			position: *position,
		},
		PlaytestObservation::Checkpoint { name, .. } => PlaytestRecord::Checkpoint {
			tick,
			name: name.clone(),
		},
	}
}

fn authored_controls(play: &GameSession) -> AuthoredControls {
	let mut buttons = HashSet::new();
	let mut controls = AuthoredControls::default();
	fn movement(keys: MovementBindings) -> [InputButton; 4] {
		[
			keys.negative_x.into(),
			keys.positive_x.into(),
			keys.negative_y.into(),
			keys.positive_y.into(),
		]
	}
	if let Some(map) = play.active().input_action_map() {
		for binding in map
			.actions
			.iter()
			.flat_map(|action| &action.bindings)
			.chain(
				map.layouts
					.iter()
					.flat_map(|layout| layout.overrides.iter())
					.flat_map(|item| &item.bindings),
			) {
			match binding {
				ActionBinding::Key { key } => {
					buttons.insert((*key).into());
				}
				ActionBinding::KeyboardVector { keys } | ActionBinding::KeyboardLook { keys } => {
					buttons.extend(movement(*keys));
				}
				ActionBinding::GamepadButton { button } => {
					controls.face_buttons[*button as usize] = true
				}
				ActionBinding::GamepadLeftStick => controls.left_stick = true,
				ActionBinding::GamepadRightStick => controls.right_stick = true,
				ActionBinding::PointerDelta => (),
			}
		}
	} else {
		let defaults = InputProfile::default();
		let profile = play
			.active()
			.project()
			.input_profile
			.as_ref()
			.unwrap_or(&defaults);
		buttons.extend(movement(profile.movement));
		buttons.extend(
			profile
				.actions
				.iter()
				.map(|binding| InputButton::Key(binding.key)),
		);
		controls.left_stick = true;
		for binding in &profile.actions {
			match binding.id.as_str() {
				"jump" => controls.face_buttons[0] = true,
				"interact" => controls.face_buttons[2] = true,
				_ => (),
			}
		}
		buttons.extend(
			profile
				.mouse_actions
				.iter()
				.map(|binding| InputButton::Mouse(binding.button)),
		);
	}
	let mut buttons: Vec<_> = buttons
		.into_iter()
		.filter_map(|button| {
			let code = match button {
				InputButton::Key(crate::Key::Escape | crate::Key::Unidentified(_)) => return None,
				InputButton::Key(key) => key.physical_code(),
				InputButton::Mouse(button) => button.input_code()?.into(),
			};
			Some((button, code))
		})
		.collect();
	buttons.sort_unstable_by(|left, right| left.1.cmp(&right.1));
	controls.buttons = buttons;
	controls
}
