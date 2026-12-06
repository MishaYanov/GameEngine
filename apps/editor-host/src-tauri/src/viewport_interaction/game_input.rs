use std::borrow::Cow;

use super::*;
#[cfg(feature = "native-examples")]
use native_game_examples::cinder_oath::{CinderProgress, Phase};
use runtime::MouseButton;

/// Identity established by a successful native grab. Every sample retains it until release.
pub(crate) struct GameCameraCapture {
	workspace: u64,
	epoch: u64,
	pub(super) owner: CameraInputOwner,
}

impl GameCameraCapture {
	pub fn acquire<G>(
		interaction: &ViewportInteraction,
		workspace: &EditorWorkspace,
		native_focused: bool,
		grab: impl FnOnce() -> Result<G, String>,
	) -> Result<Option<(Self, G)>, String> {
		if workspace.playtest_replaying()
			|| cinder_finished(workspace)
			|| !workspace.backend.session().action_map_uses_pointer_look()
			|| !native_focused
			|| !interaction.keyboard_focused()
			|| !interaction.game_keyboard_active()
			|| interaction.generation != Some(workspace.generation)
		{
			return Ok(None);
		}
		let Some(owner) = workspace.backend.camera_input_owner() else {
			return Ok(None);
		};
		let native_grab = grab()?;
		Ok(Some((
			Self {
				workspace: workspace.generation,
				epoch: workspace.camera_capture_epoch,
				owner,
			},
			native_grab,
		)))
	}

	pub fn current(&self, workspace: &EditorWorkspace) -> bool {
		self.workspace == workspace.generation
			&& self.epoch == workspace.camera_capture_epoch
			&& workspace.backend.owns_camera_input(&self.owner)
	}

	pub fn accepts_input(&self, workspace: &EditorWorkspace) -> bool {
		self.current(workspace) && !workspace.playtest_replaying() && !cinder_finished(workspace)
	}

	pub fn release(
		self,
		interaction: &mut ViewportInteraction,
		workspace: Option<&mut EditorWorkspace>,
	) {
		interaction.clear_captured_primary();
		// Terminal progress disables input while the grab still owns the
		// current camera. Clear its queued camera and action samples on release.
		if let Some(workspace) = workspace.filter(|w| self.current(w)) {
			interaction.clear_play_input(workspace);
		}
	}

	/// Route a button transition only while this native capture still owns Play.
	pub fn set_primary_button(
		&self,
		interaction: &mut ViewportInteraction,
		workspace: &mut EditorWorkspace,
		pressed: bool,
	) -> Result<(), String> {
		if !self.accepts_input(workspace)
			|| !interaction.keyboard_focused()
			|| !interaction.game_keyboard_active()
			|| interaction.preview_active()
			|| interaction.captured_primary_held == pressed
		{
			return Ok(());
		}
		interaction.captured_primary_held = pressed;
		interaction.route_game_input(workspace)
	}

	pub fn submit(
		&self,
		workspace: &mut EditorWorkspace,
		mut intent: CameraIntent,
	) -> Result<(), String> {
		if !self.accepts_input(workspace) {
			return Err("Game camera capture expired".into());
		}
		if workspace.backend.session().first_person_state().is_some() {
			intent.log_distance_delta = 0.0;
			if intent.is_empty() {
				return Ok(());
			}
		}
		workspace.backend.submit_camera_input(
			&self.owner.run_id,
			self.owner.scene_generation,
			intent,
		)
	}
}

#[cfg(feature = "native-examples")]
fn cinder_finished(workspace: &EditorWorkspace) -> bool {
	workspace
		.backend
		.session()
		.play_progress::<CinderProgress>()
		.is_some_and(|progress| matches!(progress.phase(), Phase::Victory | Phase::Defeat))
}

#[cfg(not(feature = "native-examples"))]
fn cinder_finished(_workspace: &EditorWorkspace) -> bool {
	false
}

impl ViewportInteraction {
	/// Runtime status has its own publication path; it never invalidates an authored snapshot.
	pub fn sync_game_status(&mut self, workspace: &EditorWorkspace) {
		self.sync_orbit_status(workspace);
		let workspace_changed = self
			.game_status_revision
			.is_none_or(|(generation, _)| generation != workspace.generation);
		self.game_status_revision =
			Some((workspace.generation, workspace.backend.session().revision()));
		let status = workspace.backend.play_status();
		if self.settings.acoustics_bypass
			&& (workspace_changed
				|| self.game_status.as_ref().map(|status| &status.run_id)
					!= status.as_ref().map(|status| &status.run_id))
		{
			self.settings.acoustics_bypass = false;
			self.changed();
		}
		if status.is_none() {
			self.update_region_streaming(None);
		}
		let focus_position = workspace.backend.session().streaming_focus();
		if self.game_status != status || self.focus_position != focus_position {
			self.game_status = status;
			self.focus_position = focus_position;
			self.changed();
		}
	}

	pub(super) fn sync_orbit_status(&mut self, workspace: &EditorWorkspace) {
		let status = workspace
			.backend
			.session()
			.orbit_state()
			.map(|rig| OrbitStatusDto {
				blocker: rig
					.obstruction
					.as_ref()
					.map(|hit| hit.blocker.as_str().to_owned()),
				recovering: !rig.target_lost && !rig.arm_settled,
				target_lost: rig.target_lost,
			});
		if status != self.orbit_status {
			self.orbit_status = status;
			self.changed();
		}
	}

	pub fn sync_game_status_after_tick(
		&mut self,
		workspace: &EditorWorkspace,
		outcome: &Result<TickOutcome, BackendError>,
	) {
		// Progress, sequences, scene requests and a pause after rejection can
		// change the HUD without touching the authored revision.
		let changed = match outcome {
			Ok(outcome) => {
				outcome.progress_changed
					|| outcome.sequence_subtitle_changed
					|| !outcome.sequence_events.is_empty()
					|| outcome.requested_scene.is_some()
					|| !outcome.changes.is_empty()
			}
			Err(_) => true,
		};
		if changed {
			self.sync_game_status(workspace);
		} else if outcome
			.as_ref()
			.is_ok_and(|tick| tick.camera_status_changed)
		{
			self.sync_orbit_status(workspace);
		}
	}

	/// The Scene navigation camera stays in this controller, including during preview.
	pub fn game_camera(&self, workspace: &EditorWorkspace) -> Option<runtime::Camera> {
		workspace.active_camera_preview().cloned().or_else(|| {
			(self.settings.view == ViewportView::Game)
				.then(|| workspace.backend.session().render_camera())
		})
	}

	pub fn preview_active(&self) -> bool {
		self.camera_preview_active
	}

	pub fn keyboard_focused(&self) -> bool {
		self.focused
	}

	pub fn game_keyboard_active(&self) -> bool {
		self.playing && self.settings.view == ViewportView::Game
	}

	pub(super) fn set_keyboard_focus(
		&mut self,
		focused: bool,
		workspace: &mut EditorWorkspace,
	) -> Result<(), String> {
		if self.focused == focused && (focused || !self.captured()) {
			return Ok(());
		}
		self.focused = focused;
		self.changed();
		if !focused {
			// Internal asset drags belong to the WebView and handle app blur there.
			self.navigation = None;
			self.click = None;
			self.clear_play_input(workspace);
			self.cancel_transform(workspace)?;
		}
		Ok(())
	}

	pub fn clear_captured_primary(&mut self) {
		self.captured_primary_held = false;
	}

	pub fn clear_play_input(&mut self, workspace: &mut EditorWorkspace) {
		self.clear_captured_primary();
		self.keys.clear();
		self.play_gamepad.reset();
		if !workspace.playtest_replaying() {
			workspace.backend.clear_play_input();
		}
	}

	pub(super) fn set_bound_game_mouse(
		&mut self,
		workspace: &mut EditorWorkspace,
		button: Option<&str>,
		pressed: bool,
		inside_game: bool,
	) -> Result<(), String> {
		let button = match button {
			Some("left") => MouseButton::Left,
			Some("right") => MouseButton::Right,
			Some("middle") => MouseButton::Middle,
			Some("back") => MouseButton::Back,
			Some("forward") => MouseButton::Forward,
			_ => return Ok(()),
		};
		let Some(code) = button.input_code() else {
			return Ok(());
		};
		let changed = if pressed {
			let session = workspace.backend.session();
			let bound = inside_game
				&& !session.is_paused()
				&& !session.has_authored_input_actions()
				&& session
				.project()
				.input_profile
				.as_ref()
				.is_some_and(|profile| profile.contains_mouse_button(button));
			bound && self.keys.insert(code.into())
		} else {
			// A release can arrive outside the letterboxed Game content.
			self.keys.remove(code)
		};
		if changed {
			self.route_game_input(workspace)?;
		}
		Ok(())
	}

	pub(crate) fn route_game_input(
		&mut self,
		workspace: &mut EditorWorkspace,
	) -> Result<(), String> {
		if workspace.playtest_replaying() {
			return Ok(());
		}
		let physical = self.play_gamepad.sample();
		let keys = if let Some(key) = self.cinder_attack_key(workspace) {
			let mut keys = self.keys.clone();
			keys.insert(key.physical_code());
			Cow::Owned(keys)
		} else {
			Cow::Borrowed(&self.keys)
		};
		workspace.backend.set_action_controls_from_codes(
			&keys,
			physical,
			runtime::input::ControllerBindings::default().resolve(physical),
		)
	}

	/// Cinder Oath's legacy profile gives captured left-click the same
	/// attack action as its keyboard binding, matching the standalone Player.
	#[cfg(feature = "native-examples")]
	fn cinder_attack_key(&self, workspace: &EditorWorkspace) -> Option<runtime::Key> {
		let session = workspace.backend.session();
		if !self.captured_primary_held
			|| session.has_authored_input_actions()
			|| session.play_progress::<CinderProgress>()?.phase() != Phase::Duel
		{
			return None;
		}
		let profile = session.project().input_profile.as_ref()?;
		if profile.contains_mouse_button(MouseButton::Left) {
			return None;
		}
		profile
			.actions
			.iter()
			.find(|binding| binding.id == "attack")
			.map(|binding| binding.key)
	}

	#[cfg(not(feature = "native-examples"))]
	fn cinder_attack_key(&self, _workspace: &EditorWorkspace) -> Option<runtime::Key> {
		None
	}

	#[cfg(windows)]
	pub(crate) fn gamepad_context(
		&self,
		workspace: &EditorWorkspace,
		pause_ui: bool,
	) -> Option<(u64, u64)> {
		let session = workspace.backend.session();
		(self.game_keyboard_active()
			&& !workspace.playtest_replaying()
			&& self.keyboard_focused()
			&& !self.preview_active()
			&& self.generation == Some(workspace.generation)
			&& session.is_playing()
			&& (!session.is_paused() || pause_ui))
			.then(|| (workspace.generation, session.revision()))
	}

	#[cfg(windows)]
	pub(crate) fn ui_gamepad_sample(&self) -> Option<runtime::input::PhysicalGamepadSample> {
		self.play_gamepad
			.connected()
			.then(|| self.play_gamepad.sample())
	}

	#[cfg(windows)]
	pub(crate) fn poll_gamepad(&mut self, now: std::time::Instant) -> bool {
		self.play_gamepad.poll(now, runtime::input::poll_gamepad)
	}

	#[cfg(windows)]
	pub(crate) fn gamepad_deadline(&self) -> Option<std::time::Instant> {
		self.play_gamepad.deadline()
	}

	#[cfg(windows)]
	pub(crate) fn reset_gamepad(&mut self) {
		self.play_gamepad.reset();
	}
}
