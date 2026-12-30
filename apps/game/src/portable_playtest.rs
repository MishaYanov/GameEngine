//! Portable playtest startup, playback, and publication in the Player.

use super::*;
use ::game::launch::PlaytestRequest;
use runtime::{
	InputButton,
	input::PhysicalGamepadSample,
	playtest::{self, PlaytestReplay, ReplayAction},
	playtest_trace::{PlaytestFingerprint, PlaytestIdentity},
};

pub(super) enum PortablePlaytest {
	Record {
		path: PathBuf,
		identity: PlaytestIdentity,
	},
	Replay(Box<Replay>),
}

pub(super) struct Replay {
	driver: PlaytestReplay,
	held: Vec<InputButton>,
	controller: PhysicalGamepadSample,
	generation: u64,
	finished: bool,
}

impl PortablePlaytest {
	pub(super) fn prepare(
		request: PlaytestRequest,
		project: &ProjectData,
		asset_root: &Path,
	) -> Result<Self, String> {
		match request {
			PlaytestRequest::Record(path) => Ok(Self::Record {
				path: playtest::validate_trace_output(&path)?,
				identity: playable_identity(project, asset_root, &project.startup_scene_id)?,
			}),
			PlaytestRequest::Replay(path) => {
				let trace = playtest::read_trace(&path)?;
				let identity =
					playable_identity(project, asset_root, &trace.identity.entry_scene_id)?;
				let driver = PlaytestReplay::new(trace, &identity, project)?;
				Ok(Self::Replay(Box::new(Replay {
					driver,
					held: Vec::new(),
					controller: Default::default(),
					generation: 0,
					finished: false,
				})))
			}
		}
	}

	pub(super) fn entry(&self) -> &SceneId {
		match self {
			Self::Record { identity, .. } => &identity.entry_scene_id,
			Self::Replay(replay) => &replay.driver.identity().entry_scene_id,
		}
	}

	pub(super) fn start(
		&mut self,
		editor: &mut SceneEditor,
		scene: &mut Scene,
	) -> Result<(), String> {
		if let Self::Record { identity, .. } = self {
			editor.arm_playtest_recording(identity.clone())?;
		}
		editor.start_play(scene)
	}

	// Bind the replay cursor only after any opt-in QA checkpoint has restored the run.
	pub(super) fn begin_replay(&mut self, editor: &mut SceneEditor) -> Result<(), String> {
		if let Self::Replay(replay) = self {
			editor.set_playtest_replay_observing(true)?;
			let status = editor
				.play_status()
				.ok_or("Replay Play run is unavailable")?;
			replay
				.driver
				.begin(&status, editor.playtest_initial_position())?;
		}
		Ok(())
	}

	pub(super) fn finish(self, editor: &mut SceneEditor) -> Result<(), String> {
		let report = match self {
			Self::Record { path, .. } => {
				let trace = editor.finish_playtest_recording()?;
				playtest::write_trace(&path, &trace)?;
				trace.summary()?
			}
			Self::Replay(replay) => replay.driver.summary()?,
		};
		let json = serde_json::to_string(&report).map_err(|error| error.to_string())?;
		println!("{json}");
		engine_logger::info!(target: "game::playtest", "{json}");
		Ok(())
	}
}

fn playable_identity(
	project: &ProjectData,
	asset_root: &Path,
	entry: &SceneId,
) -> Result<PlaytestIdentity, String> {
	let entry_scene_path = project.scene_path(entry)?.to_owned();
	let fingerprint = compiler::packaged_playable_fingerprint(project, asset_root)?;
	Ok(PlaytestIdentity {
		entry_scene_id: entry.clone(),
		entry_scene_path,
		playable_fingerprint: PlaytestFingerprint(fingerprint),
		fixed_hz: project.fixed_hz,
	})
}

impl GameApp {
	pub(super) fn recording_gameplay(&self) -> bool {
		self.play_trace.is_some() || self.recording_portable_playtest()
	}

	pub(super) fn recording_portable_playtest(&self) -> bool {
		matches!(self.portable_playtest, Some(PortablePlaytest::Record { .. }))
	}

	pub(super) fn replaying_playtest(&self) -> bool {
		matches!(self.portable_playtest, Some(PortablePlaytest::Replay(_)))
	}

	pub(super) fn replay_finished(&self) -> bool {
		matches!(&self.portable_playtest, Some(PortablePlaytest::Replay(replay)) if replay.finished)
	}

	pub(super) fn update_portable_playtest(&mut self) -> Result<(), String> {
		let Some(PortablePlaytest::Replay(mut replay)) = self.portable_playtest.take() else {
			return Err("Player replay is unavailable".into());
		};
		let result = self.advance_replay(&mut replay);
		self.portable_playtest = Some(PortablePlaytest::Replay(replay));
		result
	}

	fn advance_replay(&mut self, replay: &mut Replay) -> Result<(), String> {
		// Cap non-tick dispatches as well as doing at most one fixed step per
		// presented frame. Loading, resize and close events stay responsive.
		for _ in 0..64 {
			let status = self
				.editor
				.play_status()
				.ok_or("Replay Play run was stopped")?;
			let new_scene = status.scene_generation != replay.generation;
			let initial = new_scene
				.then(|| self.editor.playtest_initial_position())
				.flatten();
			let action = replay.driver.next(&status, initial)?;
			if new_scene {
				replay.generation = status.scene_generation;
				replay.held.clear();
				replay.controller = Default::default();
				if !status.paused {
					self.editor
						.apply_playtest_controls(&[], replay.controller)?;
				}
			}
			match action {
				ReplayAction::Buttons(held) => {
					replay.held = held;
					self.editor
						.apply_playtest_controls(&replay.held, replay.controller)?;
				}
				ReplayAction::Controller(controller) => {
					replay.controller = controller;
					self.editor
						.apply_playtest_controls(&replay.held, replay.controller)?;
				}
				ReplayAction::Pointer(sample) => self.editor.submit_play_pointer(sample)?,
				ReplayAction::Look(intent) => self.editor.apply_playtest_camera(intent)?,
				ReplayAction::Pause(paused) => {
					self.editor.set_play_paused(paused)?;
					replay.held.clear();
					replay.controller = Default::default();
					if !paused {
						self.editor
							.apply_playtest_controls(&[], replay.controller)?;
					}
				}
				ReplayAction::Tick { elapsed } => {
					self.editor
						.require_presentation_clock(self.scene.needs_surface_clock());
					self.update_world_streaming(false)
						.map_err(|error| replay.driver.failure(&error))?;
					self.tick_replayed_play(elapsed, &mut replay.driver)?;
					if self.playtest_checkpoints {
						self.save_project_checkpoint();
						if self.project_checkpoint.notice.is_some() {
							return Err(replay.driver.failure("Cannot persist playtest checkpoint"));
						}
					}
					return Ok(());
				}
				ReplayAction::WaitForTransition => {
					if !self
						.drive_authored_scene_transition()
						.map_err(|error| replay.driver.failure(&error))?
						&& let Some(scene) = status.pending_scene_id
					{
						self.install_play_scene(scene, false)
							.map_err(|error| replay.driver.failure(&error))?;
					}
					return Ok(());
				}
				ReplayAction::Continue => {}
				ReplayAction::Complete => {
					replay.finished = true;
					return Ok(());
				}
			}
		}
		Ok(())
	}
}
