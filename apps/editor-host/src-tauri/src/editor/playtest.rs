//! Workspace-owned native playtest state and reproducible saved input identity.

use runtime::{
	input::PhysicalGamepadSample,
	playtest::{replay_engine_input, PlaytestReplay, ReplayAction},
	playtest_trace::{
		PlaytestFingerprint, PlaytestIdentity, PlaytestRecordingStatus, PlaytestRouteSummary,
		PlaytestTrace,
	},
	simulation_session::TickOutcome,
};
use serde::Serialize;

use super::*;

#[derive(Default)]
pub(super) struct EditorPlaytest {
	replay: Option<ReplayRun>,
	armed: Option<PlaytestSourceFence>,
	export: Option<Arc<PlaytestTrace>>,
	result: Option<PlaytestRouteSummary>,
	error: Option<String>,
}

struct ReplayRun {
	driver: PlaytestReplay,
	return_scene: SceneId,
	input_generation: u64,
	held: Vec<runtime::InputButton>,
	controller: PhysicalGamepadSample,
}

pub(crate) struct SavedPlaytestInputs {
	root: PathBuf,
	manifest: PathBuf,
	saved: SavedFiles,
	entry: SceneId,
}

pub(crate) struct VerifiedPlaytestInputs {
	pub(crate) project: ProjectData,
	pub(crate) identity: PlaytestIdentity,
	pub(crate) source: PlaytestSourceFence,
}

pub(crate) struct PlaytestSourceFence {
	manifest: PathBuf,
	manifest_hash: documents::Fingerprint,
	assets: compiler::PlayableSourceReceipts,
}

#[derive(Serialize)]
pub struct EditorPlaytestStatus {
	recording: PlaytestRecordingStatus,
	replaying: bool,
	#[serde(skip_serializing_if = "Option::is_none")]
	result: Option<PlaytestRouteSummary>,
	#[serde(skip_serializing_if = "Option::is_none")]
	error: Option<String>,
}

impl SavedPlaytestInputs {
	pub(crate) fn verify(self) -> Result<VerifiedPlaytestInputs, String> {
		let (project, fingerprint) =
			read_project_with_fingerprint(&self.manifest, "prepare_playtest")?;
		if Some(fingerprint) != self.saved.manifest {
			return Err(
				"Project settings changed on disk. Reload before running a playtest.".into(),
			);
		}
		let prepared = compiler::prepare_project(&project, &self.root)?;
		prepared.verify_saved_scenes(|path| self.saved.scene(path))?;
		let identity = PlaytestIdentity {
			entry_scene_path: project.scene_path(&self.entry)?.into(),
			entry_scene_id: self.entry,
			playable_fingerprint: PlaytestFingerprint(prepared.playable_fingerprint()?),
			fixed_hz: project.fixed_hz,
		};
		Ok(VerifiedPlaytestInputs {
			project,
			identity,
			source: PlaytestSourceFence {
				manifest: self.manifest,
				manifest_hash: fingerprint,
				assets: prepared.into_playable_source_receipts(),
			},
		})
	}
}

impl PlaytestSourceFence {
	fn verify(&self) -> Result<(), String> {
		let (_, actual) = read_project_with_fingerprint(&self.manifest, "start_playtest")?;
		if actual != self.manifest_hash {
			return Err("The project changed on disk after playtest verification".into());
		}
		self.assets.verify()
	}
}

impl EditorWorkspace {
	pub(crate) fn check_playtest_generation(&self, generation: u64) -> Result<(), String> {
		if generation != self.generation {
			return Err("Playtest request belongs to a previous workspace".into());
		}
		Ok(())
	}

	pub(crate) fn capture_playtest_inputs(
		&self,
		generation: u64,
		revision: u64,
		entry: Option<&SceneId>,
	) -> Result<SavedPlaytestInputs, String> {
		self.check_playtest_generation(generation)?;
		self.check_revision(revision)?;
		let session = self.backend.session();
		if session.is_playing() || session.has_transaction() || session.is_dirty() {
			return Err(
				"Stop Play and save all project and scene changes before preparing a playtest"
					.into(),
			);
		}
		let entry = entry.unwrap_or_else(|| session.active_scene_id());
		if session
			.project()
			.world_regions
			.iter()
			.any(|region| &region.scene == entry)
		{
			return Err(
				"Playtests begin from a persistent or standalone scene, outside streamed cells"
					.into(),
			);
		}
		Ok(SavedPlaytestInputs {
			root: self.asset_root.clone(),
			manifest: self.project_path.clone(),
			saved: self.saved_files.clone(),
			entry: entry.clone(),
		})
	}

	pub(crate) fn arm_verified_playtest(
		&mut self,
		generation: u64,
		revision: u64,
		verified: VerifiedPlaytestInputs,
	) -> Result<(), String> {
		self.capture_playtest_inputs(
			generation,
			revision,
			Some(&verified.identity.entry_scene_id),
		)?;
		if self.playtest.export.is_some() {
			return Err(
				"Export or cancel the previous playtest before arming a new recording".into(),
			);
		}
		self.backend.arm_playtest_recording(verified.identity)?;
		self.playtest.armed = Some(verified.source);
		self.playtest.error = None;
		self.playtest.result = None;
		Ok(())
	}

	pub(crate) fn start_verified_playtest(
		&mut self,
		generation: u64,
		revision: u64,
		mut driver: PlaytestReplay,
		source: &PlaytestSourceFence,
	) -> Result<(), String> {
		let entry = driver.identity().entry_scene_id.clone();
		self.capture_playtest_inputs(generation, revision, Some(&entry))?;
		if !matches!(
			self.backend.playtest_recording_status(),
			PlaytestRecordingStatus::Idle
		) || self.playtest.export.is_some()
		{
			return Err("Export or cancel the current recording before replaying".into());
		}
		source.verify()?;
		let return_scene = self.backend.session().active_scene_id().clone();
		if entry != return_scene {
			self.run_playtest_command(Command::SwitchScene { scene_id: entry })?;
		}
		let started = (|| {
			self.run_playtest_command(Command::StartPlay)?;
			self.backend.set_playtest_replay_observing(true)?;
			let status = self
				.backend
				.play_status()
				.ok_or("Playtest did not enter Play mode")?;
			driver.begin(&status, self.backend.playtest_initial_position())?;
			Ok::<_, String>(status.scene_generation)
		})();
		match started {
			Ok(input_generation) => {
				self.playtest.replay = Some(ReplayRun {
					driver,
					return_scene,
					input_generation,
					held: Vec::new(),
					controller: Default::default(),
				});
				self.playtest.error = None;
				self.playtest.result = None;
				Ok(())
			}
			Err(error) => {
				self.close_replay_play(return_scene)?;
				Err(error)
			}
		}
	}

	pub(crate) fn playtest_status(&self) -> EditorPlaytestStatus {
		EditorPlaytestStatus {
			recording: if self.playtest.export.is_some() {
				PlaytestRecordingStatus::Ready
			} else {
				self.backend.playtest_recording_status()
			},
			replaying: self.playtest_replaying(),
			result: self.playtest.result.clone(),
			error: self.playtest.error.clone(),
		}
	}

	pub(crate) fn playtest_replaying(&self) -> bool {
		self.playtest.replay.is_some()
	}

	pub(crate) fn uses_portable_playtest_input(&self) -> bool {
		self.playtest_replaying()
			|| matches!(
				self.backend.playtest_recording_status(),
				PlaytestRecordingStatus::Armed | PlaytestRecordingStatus::Recording
			)
	}

	pub(crate) fn capture_playtest_export(&mut self) -> Result<Arc<PlaytestTrace>, String> {
		if let Some(trace) = &self.playtest.export {
			return Ok(Arc::clone(trace));
		}
		let trace = Arc::new(self.backend.finish_playtest_recording()?);
		self.playtest.export = Some(Arc::clone(&trace));
		Ok(trace)
	}

	pub(crate) fn finish_playtest_export(
		&mut self,
		trace: &Arc<PlaytestTrace>,
		summary: PlaytestRouteSummary,
	) {
		if self
			.playtest
			.export
			.as_ref()
			.is_some_and(|staged| Arc::ptr_eq(staged, trace))
		{
			self.playtest.export = None;
			self.playtest.result = Some(summary);
		}
	}

	pub(crate) fn cancel_playtest(&mut self) -> Result<(), String> {
		if let Some(run) = self.playtest.replay.take() {
			self.close_replay_play(run.return_scene)?;
		} else {
			self.backend.cancel_playtest_recording();
			self.playtest.armed = None;
			self.playtest.export = None;
		}
		self.playtest.error = None;
		Ok(())
	}

	pub(super) fn verify_armed_playtest_sources(&mut self) -> Result<(), String> {
		if self.backend.playtest_recording_status() != PlaytestRecordingStatus::Armed {
			self.playtest.armed = None;
			return Ok(());
		}
		let Some(source) = &self.playtest.armed else {
			return Ok(());
		};
		if let Err(error) = source.verify() {
			self.cancel_playtest()?;
			return Err(error);
		}
		Ok(())
	}

	pub(super) fn clear_playtest_receipts_if_started(&mut self) {
		if self.backend.playtest_recording_status() != PlaytestRecordingStatus::Armed {
			self.playtest.armed = None;
		}
	}

	pub(super) fn finish_external_replay_stop(
		&mut self,
		receipt: runtime::CommandReceipt,
	) -> Result<runtime::CommandReceipt, runtime::BackendError> {
		let Some(run) = self.playtest.replay.take() else {
			return Ok(receipt);
		};
		self.playtest.error = None;
		if self.backend.session().active_scene_id() == &run.return_scene {
			return Ok(receipt);
		}
		self.backend.execute(EditorCommandRequest {
			expected_revision: self.backend.session().revision(),
			command: Command::SwitchScene {
				scene_id: run.return_scene,
			},
		})
	}

	pub(crate) fn advance_replay_frame(&mut self) -> Result<ReplayFrame, String> {
		let Some(mut run) = self.playtest.replay.take() else {
			return Ok(ReplayFrame::Complete);
		};
		match run.advance(self) {
			Ok(ReplayFrame::Complete) => {
				self.playtest.result = Some(run.driver.summary()?);
				self.close_replay_play(run.return_scene)?;
				Ok(ReplayFrame::Complete)
			}
			Ok(frame) => {
				self.playtest.replay = Some(run);
				Ok(frame)
			}
			Err(error) => {
				self.playtest.error = Some(error);
				self.close_replay_play(run.return_scene)?;
				Ok(ReplayFrame::Complete)
			}
		}
	}

	pub(crate) fn accept_replay_tick(
		&mut self,
		elapsed: f64,
		outcome: &Result<TickOutcome, runtime::BackendError>,
	) -> Result<bool, String> {
		let Some(run) = self.playtest.replay.as_mut() else {
			return Ok(true);
		};
		let checked = match outcome {
			Ok(outcome) if elapsed > 0.0 => run.driver.accept_tick(outcome),
			Ok(_) => Ok(()),
			Err(error) => Err(run.driver.failure(&error.to_string())),
		};
		if let Err(error) = checked {
			let run = self
				.playtest
				.replay
				.take()
				.expect("current replay was just checked");
			self.playtest.error = Some(error);
			self.close_replay_play(run.return_scene)?;
			return Ok(false);
		}
		Ok(true)
	}

	fn close_replay_play(&mut self, return_scene: SceneId) -> Result<(), String> {
		if self.backend.session().is_playing() {
			self.run_playtest_command(Command::StopPlay)?;
		}
		if self.backend.session().active_scene_id() != &return_scene {
			self.run_playtest_command(Command::SwitchScene {
				scene_id: return_scene,
			})?;
		}
		Ok(())
	}

	fn run_playtest_command(&mut self, command: Command) -> Result<(), String> {
		self.execute_receipt(EditorCommandRequest {
			expected_revision: self.backend.session().revision(),
			command,
		})
		.map(|_| ())
		.map_err(|error| error.to_string())
	}
}

pub(crate) enum ReplayFrame {
	Tick(f64),
	Transition,
	Defer,
	Complete,
}

impl ReplayRun {
	fn advance(&mut self, workspace: &mut EditorWorkspace) -> Result<ReplayFrame, String> {
		for _ in 0..64 {
			let status = workspace
				.backend
				.play_status()
				.ok_or_else(|| self.driver.failure("Play run ended"))?;
			if self.input_generation != status.scene_generation {
				self.input_generation = status.scene_generation;
				self.held.clear();
				self.controller = Default::default();
			}
			let result = match self
				.driver
				.next(&status, workspace.backend.playtest_initial_position())?
			{
				ReplayAction::Tick { elapsed } => return Ok(ReplayFrame::Tick(elapsed)),
				ReplayAction::WaitForTransition => return Ok(ReplayFrame::Transition),
				ReplayAction::Complete => return Ok(ReplayFrame::Complete),
				ReplayAction::Continue => continue,
				ReplayAction::Buttons(held) => {
					self.held = held;
					replay_engine_input(&mut workspace.backend, &self.held, self.controller)
				}
				ReplayAction::Controller(controller) => {
					self.controller = controller;
					replay_engine_input(&mut workspace.backend, &self.held, self.controller)
				}
				ReplayAction::Pointer(sample) => workspace.backend.submit_play_pointer(sample),
				ReplayAction::Look(intent) => workspace.backend.submit_camera_input(
					&status.run_id,
					status.scene_generation,
					intent,
				),
				ReplayAction::Pause(paused) => {
					self.held.clear();
					self.controller = Default::default();
					workspace.run_playtest_command(Command::SetPaused { paused })?;
					if paused {
						Ok(())
					} else {
						replay_engine_input(&mut workspace.backend, &self.held, self.controller)
					}
				}
			};
			result.map_err(|error| self.driver.failure(&error))?;
		}
		Ok(ReplayFrame::Defer)
	}
}
