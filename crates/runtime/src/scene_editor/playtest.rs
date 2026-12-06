//! Playtest hooks for the standalone native Player adapter.

use engine_core::{
	InputButton, InputState,
	camera_input::CameraIntent,
	input::{ControllerBindings, PhysicalGamepadSample},
	playtest_trace::{
		PlaytestIdentity, PlaytestObservation, PlaytestRecordingStatus, PlaytestTrace,
	},
};
use renderer::WindowRenderer;

use super::{Scene, SceneEditor, TickOutcome};

impl SceneEditor {
	pub fn arm_playtest_recording(&mut self, identity: PlaytestIdentity) -> Result<(), String> {
		self.session
			.as_mut()
			.ok_or("Native session is unavailable")?
			.arm_playtest_recording(identity)
	}
	pub fn finish_playtest_recording(&mut self) -> Result<PlaytestTrace, String> {
		self.session
			.as_mut()
			.ok_or("Native session is unavailable")?
			.finish_playtest_recording()
	}

	pub fn playtest_recording_status(&self) -> PlaytestRecordingStatus {
		self.session
			.as_ref()
			.map_or(PlaytestRecordingStatus::Idle, |session| {
				session.playtest_recording_status()
			})
	}
	pub fn set_playtest_replay_observing(&mut self, enabled: bool) -> Result<(), String> {
		self.session
			.as_mut()
			.ok_or("Native session is unavailable")?
			.set_playtest_replay_observing(enabled)
	}
	pub fn playtest_initial_position(&self) -> Option<PlaytestObservation> {
		self.session.as_ref()?.playtest_initial_position()
	}
	pub fn apply_playtest_controls(
		&mut self,
		held: &[InputButton],
		sample: PhysicalGamepadSample,
	) -> Result<(), String> {
		let mut input = InputState::default();
		for button in held {
			input.press(*button);
		}
		self.sample_play_action_controls(
			&input,
			ControllerBindings::default().resolve(sample),
			sample,
		)
	}
	pub fn apply_playtest_camera(&mut self, intent: CameraIntent) -> Result<(), String> {
		let owner = self
			.camera_input_owner()
			.ok_or("Replay has no active camera input owner")?;
		self.submit_camera_input(&owner, intent)
	}
	pub fn tick_playtest_with_draw(
		&mut self,
		scene: &mut Scene,
		elapsed: f64,
		renderer: Option<&WindowRenderer>,
	) -> Result<TickOutcome, String> {
		self.tick_prepared_play(scene, elapsed, renderer)
	}
}
