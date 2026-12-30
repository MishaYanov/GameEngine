use super::*;
use crate::editor::playtest::ReplayFrame;
#[cfg(feature = "native-examples")]
use native_game_examples::castle_offense::VisorProgress;

impl Worker {
	pub(super) fn sync_scene_audio(&mut self) {
		use runtime::scene_audio::{SceneAudioOwner, SceneAudioPresentation, VoiceObservation};

		let snapshot = self.shared.lock().ok().and_then(|guard| {
			let workspace = guard.as_ref()?;
			let session = workspace.backend.session();
			let (run_id, scene_generation) = session.scene_audio_scope()?;
			let owner = SceneAudioOwner {
				run_id: run_id.to_owned(),
				scene_generation,
			};
			Some((
				owner,
				session.render_document(),
				workspace.asset_root.clone(),
				session.render_camera(),
				session.is_paused(),
			))
		});
		let audible = self.active()
			&& !self.failed
			&& self.interaction.settings.view == bridge::viewport::ViewportView::Game
			&& snapshot
				.as_ref()
				.is_some_and(|(_, _, _, _, paused)| !paused);
		let next = snapshot
			.as_ref()
			.map(|(owner, scene, path, _, _)| (owner.clone(), scene.as_ref(), path.as_path()));
		let shared = &self.shared;
		self.scene_audio.set_acoustics_bypass(
			snapshot
				.as_ref()
				.is_some_and(|(owner, _, _, _, _)| self.interaction.acoustics_bypass(&owner.run_id)),
		);
		self.scene_audio.synchronize_at(
			next,
			SceneAudioPresentation {
				audible,
				listener_position: snapshot
					.as_ref()
					.map(|(_, _, _, camera, _)| camera.position),
				..SceneAudioPresentation::default()
			},
			|owner| {
				shared.lock().ok().is_some_and(|guard| {
					guard
						.as_ref()
						.and_then(|workspace| workspace.backend.session().scene_audio_scope())
						.is_some_and(|(run, generation)| {
							run == owner.run_id && generation == owner.scene_generation
						})
				})
			},
			|voice, position, check_occlusion| {
				shared
					.lock()
					.ok()
					.and_then(|guard| {
						let session = guard.as_ref()?.backend.session();
						let (owner, _, _, camera, _) = snapshot.as_ref()?;
						if session.scene_audio_scope()? != (owner.run_id.as_str(), owner.scene_generation) {
							return None;
						}
						Some(VoiceObservation {
							stereo_gain: runtime::scene_audio::scene_stereo_gains_at(
								session.render_world()?,
								camera,
								&voice.entity,
								voice.spatial,
								position,
							),
							obstructed: if check_occlusion {
								match position {
									Some(point) => session.event_occlusion(point, camera.position),
									None => session.audio_occlusion(&voice.entity, camera.position),
								}
							} else {
								None
							},
						})
					})
					.unwrap_or_default()
			},
		);
	}

	pub(super) fn poll_gamepad(&mut self, now: Instant) -> Option<Instant> {
		let ui_scope = self.ui_gamepad_scope();
		let pause_ui = ui_scope.is_some();
		let context = if self.active() && !self.failed && self.native_keyboard_focused() {
			self.shared
				.lock()
				.ok()
				.and_then(|guard| self.interaction.gamepad_context(guard.as_ref()?, pause_ui))
		} else {
			None
		};
		let Some(context) = context else {
			self.interaction.reset_gamepad();
			return None;
		};
		// XInput can query multiple slots on discovery. Never do that while
		// holding the workspace lock used by document and simulation work.
		let changed = self.interaction.poll_gamepad(now);
		if let Some(scope) = ui_scope {
			let sample = self.interaction.ui_gamepad_sample();
			let result = self
				.gpu
				.as_mut()
				.filter(|gpu| gpu.generation == scope.workspace_generation)
				.map(|gpu| {
					gpu.authored_ui.fence_input(&scope.run);
					gpu.authored_ui.gamepad(sample, pause_ui)
				});
			if result.is_some_and(|result| self.consume_ui_input(result, &scope)) {
				return self.interaction.gamepad_deadline().or(Some(now + FRAME));
			}
		}
		if changed {
			let result = self.shared.lock().ok().and_then(|mut guard| {
				let workspace = guard.as_mut()?;
				let current = self.interaction.gamepad_context(workspace, pause_ui)?;
				if current != context {
					self.interaction.reset_gamepad();
				}
				let result = self.interaction.route_game_input(workspace);
				if result.is_err() {
					self.interaction.clear_play_input(workspace);
				}
				Some(result)
			});
			match result {
				Some(Ok(())) => {}
				Some(Err(error)) => self
					.interaction
					.report(format!("Controller input was rejected: {error}")),
				None => self.interaction.reset_gamepad(),
			}
		}
		self.interaction.gamepad_deadline().or(Some(now + FRAME))
	}

	pub(super) fn clear_play_input(&mut self) {
		if let Ok(mut workspace) = self.shared.lock() {
			if let Some(workspace) = workspace.as_mut() {
				self.interaction.clear_play_input(workspace);
			}
		}
		self.last_tick = None;
	}

	pub(super) fn tick_play(&mut self, elapsed: f64) -> Result<(), String> {
		self.update_world_streaming()?;
		let (transition, pending_steps, audio, sequence_events) = {
			let mut guard = self
				.shared
				.lock()
				.map_err(|_| "Editor document lock is poisoned")?;
			let workspace = guard.as_mut().ok_or("No editor document is open")?;
			if !self.gpu_matches(workspace) {
				self.last_tick = None;
				self.dirty = true;
				return Ok(());
			}
			if !workspace.backend.has_play_visibility_capabilities() {
				let gpu = self.gpu.as_ref().expect("matching GPU scene checked above");
				if gpu.revision != workspace.backend.session().scene_revision()
					|| gpu.assets_invalidated
				{
					self.last_tick = None;
					self.dirty = true;
					return Ok(());
				}
				workspace
					.backend
					.set_play_visibility_capabilities(gpu.scene.visibility_capabilities())?;
			}
			#[cfg(feature = "native-examples")]
			let before = workspace
				.backend
				.session()
				.play_progress::<VisorProgress>()
				.copied();
			let surface_clock = self.gpu.as_ref().is_some_and(|gpu| gpu.scene.needs_surface_clock());
			workspace.backend.require_presentation_clock(surface_clock);
			let replaying = workspace.playtest_replaying();
			let (elapsed, replay_transition) = if replaying {
				match workspace.advance_replay_frame()? {
					ReplayFrame::Tick(elapsed) => (elapsed, false),
					ReplayFrame::Transition => (0.0, true),
					ReplayFrame::Defer => return Ok(()),
					ReplayFrame::Complete => {
						self.interaction.sync_game_status(workspace);
						let cursor = workspace.backend.change_cursor();
						drop(guard);
						let _ = self.parent.emit("editor://changes-ready", cursor);
						self.last_tick = None;
						self.dirty = true;
						return Ok(());
					}
				}
			} else {
				let scale = workspace.backend.session()
					.play_progress::<gameplay_catalog::project_gameplay::Progress>()
					.map_or(1.0, |progress| progress.time_scale());
				(elapsed * f64::from(scale), false)
			};
			// Water also moves on fractional environment steps, but stays idle at scale zero.
			let surface_before = surface_clock.then(|| workspace.backend.session().surface_weather().elapsed_seconds);
			let outcome = if workspace.uses_portable_playtest_input() {
				workspace.backend.tick(elapsed)
			} else {
				gameplay_catalog::project_gameplay::tick_editor(&mut workspace.backend, elapsed)
			};
			#[cfg(feature = "native-examples")]
			{
				let after = workspace
					.backend
					.session()
					.play_progress::<VisorProgress>()
					.copied();
				self.dirty |= before != after;
			}
			self.interaction
				.sync_game_status_after_tick(workspace, &outcome);
			if replaying && !workspace.accept_replay_tick(elapsed, &outcome)? {
				self.interaction.sync_game_status(workspace);
				let cursor = workspace.backend.change_cursor();
				drop(guard);
				let _ = self.parent.emit("editor://changes-ready", cursor);
				self.last_tick = None;
				self.dirty = true;
				return Ok(());
			}
			let outcome = outcome.map_err(|error| error.to_string())?;
			if !outcome.environment_cues.is_empty() {
				if let Some(status) = workspace.backend.play_status() {
					for cue in &outcome.environment_cues {
						cue.log_committed(&status.scene_id, &status.run_id, status.scene_generation);
					}
				}
			}
			self.dirty |= !outcome.changes.is_empty()
				|| outcome.materials_changed
				|| outcome.particles_changed
				|| outcome.environment_changed
				|| surface_before.is_some_and(|before| {
					outcome.steps > 0
						&& workspace.backend.session().surface_weather().elapsed_seconds != before
				});
			let target = if replaying {
				// The driver verifies observations at the outgoing tick before
				// authorizing the matching scene change on its next frame.
				replay_transition
					.then(|| workspace.backend.pending_play_scene().cloned())
					.flatten()
			} else {
				outcome.requested_scene.or_else(|| {
					workspace
						.backend
						.pending_scene_transition()
						.filter(|attempt| attempt.route_id().is_some())
						.map(|attempt| attempt.scene_id().clone())
				})
			};
			let transition = target.and_then(|target| {
				let status = workspace.backend.play_status()?;
				let timing = SceneLoadTiming::new("editor", LoadScope::Play, Instant::now());
				Some((
					workspace.generation,
					target,
					status.run_id,
					status.scene_generation,
					workspace.backend.pending_scene_transition().cloned(),
					workspace.backend.prepare_pending_play_scene(),
					timing,
				))
			});
			let audio = (!outcome.audio_onsets.is_empty())
				.then(|| workspace.backend.play_status())
				.flatten()
				.map(|status| {
					(
						runtime::scene_audio::SceneAudioOwner::from_play(&status),
						outcome.audio_onsets,
					)
				});
			(
				transition,
				outcome.pending_steps,
				audio,
				outcome.sequence_events,
			)
		};
		if let Some((owner, onsets)) = audio {
			self.scene_audio.queue_onsets(owner, onsets);
		}

		self.scene_audio.settle_sequences(&sequence_events);

		if let Some((generation, target, run_id, scene_generation, attempt, prepared, timing)) =
			transition
		{
			self.last_tick = None;
			let guard = PlayInstall::Transition {
				generation,
				target: &target,
				attempt_id: attempt.as_ref().map(|attempt| attempt.id()),
				run_id: &run_id,
				scene_generation,
			};
			let result = self.install_timed_play_scene(
				guard,
				prepared.map_err(|error| error.to_string()),
				timing,
			);
			if let Err(error) = result {
				let mut shared = self
					.shared
					.lock()
					.map_err(|_| "Editor document lock is poisoned")?;
				if let Some(workspace) = shared
					.as_mut()
					.filter(|workspace| guard.validate(workspace, Instant::now()) == Ok(true))
				{
					if let Some(attempt) = attempt.as_ref().filter(|attempt| {
						workspace.playtest_replaying() || attempt.route_id().is_some()
					}) {
						let _ = workspace
							.backend
							.finish_unsuccessful_scene_transition(attempt, true);
						self.interaction.sync_game_status(workspace);
					}
					engine_logger::error!(target: "editor_viewport", "Play scene transition failed: operation=install_play_scene");
					self.interaction.report(format!(
						"Could not switch to game scene {:?}: {error}",
						target.as_str()
					));
				}
			}
		}
		self.fulfill_runtime_spawns()?;
		if pending_steps > 0 {
			self.tick_play(0.0)?;
		}
		Ok(())
	}

	fn fulfill_runtime_spawns(&mut self) -> Result<(), String> {
		let (generation, run_id, root, requests) = {
			let shared = self
				.shared
				.lock()
				.map_err(|_| "Editor document lock is poisoned")?;
			let workspace = shared.as_ref().ok_or("No editor document is open")?;
			if workspace.backend.session().is_paused() {
				return Ok(());
			}
			let Some(status) = workspace.backend.play_status() else {
				return Ok(());
			};
			(
				workspace.generation,
				status.run_id,
				workspace.asset_root.clone(),
				workspace.backend.pending_runtime_spawns(),
			)
		};
		for request in requests {
			let result = (|| {
				let (prefab, fingerprint) =
					bridge::runtime_prefab::load(&root, &request.prefab_path)?;
				let (mut prepared, resources) = {
					let shared = self
						.shared
						.lock()
						.map_err(|_| "Editor document lock is poisoned")?;
					let workspace = shared.as_ref().ok_or("Project closed during spawn")?;
					if workspace.generation != generation
						|| workspace
							.backend
							.play_status()
							.is_none_or(|status| status.run_id != run_id)
					{
						return Err("Run changed during spawn".into());
					}
					let prepared = workspace.backend.prepare_runtime_spawn(
						&prefab,
						&fingerprint,
						request.position,
						Some(request.id),
					)?;
					let resources = workspace
						.backend
						.session()
						.runtime_spawn_resources(&prepared)?;
					(prepared, resources)
				};
				// First use of a prefab script can invoke rustc. Keep it outside
				// the document lock, then revalidate the run and topology below.
				let data = resources.prepare()?;
				let gpu = self.gpu.as_mut().ok_or("Native viewport is unavailable")?;
				let candidate = scene_io::instantiate(&data, &mut gpu.assets, &gpu.renderer);
				gpu.renderer.wait_idle()?;
				let (mut scene, _) = candidate?;
				let mut shared = self
					.shared
					.lock()
					.map_err(|_| "Editor document lock is poisoned")?;
				let workspace = shared.as_mut().ok_or("Project closed during spawn")?;
				if workspace.generation != generation
					|| workspace
						.backend
						.play_status()
						.is_none_or(|status| status.run_id != run_id)
				{
					return Err("Run changed during spawn".into());
				}
				// Recheck the topology token and include transforms from any accepted tick.
				let current = workspace.backend.runtime_spawn_document(&prepared)?;
				if !scene.synchronize(&current)? {
					return Err("Spawn candidate topology changed".into());
				}
				let keys: std::collections::HashSet<_> = prepared
					.entities()
					.iter()
					.map(|entity| entity.key.clone())
					.collect();
				prepared.set_visibility_capabilities(
					scene
						.visibility_capabilities()
						.into_iter()
						.filter(|key| keys.contains(key))
						.collect(),
				)?;
				workspace
					.backend
					.commit_runtime_spawn(prepared)
					.map_err(|error| error.to_string())?;
				let retired = std::mem::replace(&mut gpu.scene, scene);
				gpu.revision = workspace.backend.session().scene_revision();
				gpu.change_cursor = workspace.backend.change_cursor();
				self.dirty = true;
				drop(shared);
				drop(retired);
				Ok::<(), String>(())
			})();
			if let Err(error) = result {
				let mut shared = self
					.shared
					.lock()
					.map_err(|_| "Editor document lock is poisoned")?;
				if let Some(workspace) = shared.as_mut() {
					if workspace.generation == generation
						&& workspace
							.backend
							.play_status()
							.is_some_and(|status| status.run_id == run_id)
					{
						workspace
							.backend
							.reject_runtime_spawn(request.id, &error)
							.map_err(|error| error.to_string())?;
						engine_logger::error!(target:"editor_viewport", "Runtime spawn rejected: operation=prepare_and_admit_runtime_spawn");
					}
				}
			}
			if let Some(gpu) = self.gpu.as_mut() {
				gpu.assets.prune_unused();
			}
		}
		Ok(())
	}

	pub(super) fn gpu_matches(&self, workspace: &EditorWorkspace) -> bool {
		self.gpu.as_ref().is_some_and(|gpu| {
			gpu.generation == workspace.generation && gpu.asset_root == workspace.asset_root
		})
	}

	fn install_timed_play_scene(
		&mut self,
		guard: PlayInstall<'_>,
		prepared: Result<(PreparedScene, Arc<runtime::SceneData>), String>,
		mut timing: SceneLoadTiming,
	) -> Result<(), String> {
		self.play_load = None;
		let result = prepared.and_then(|data| self.install_play_scene(guard, data, &mut timing));
		match result {
			Ok(Some((generation, run_id, scene_generation))) => {
				self.play_load = Some((generation, run_id, scene_generation, timing));
				Ok(())
			}
			Ok(None) => Ok(()),
			Err(error) => {
				timing.finish(LoadOutcome::Failed);
				Err(error)
			}
		}
	}

	fn install_play_scene(
		&mut self,
		guard: PlayInstall<'_>,
		(prepared, document): (PreparedScene, Arc<runtime::SceneData>),
		timing: &mut SceneLoadTiming,
	) -> Result<Option<(u64, String, u64)>, String> {
		let gpu = self
			.gpu
			.as_mut()
			.ok_or("Native viewport renderer is not initialized")?;
		timing.cpu_ready();
		timing.gpu_started();
		let candidate = scene_io::instantiate_cancellable(
			&document,
			&mut gpu.assets,
			&gpu.renderer,
			|_, _| {},
			|| {
				!self.shared.lock().ok().is_some_and(|slot| {
					slot.as_ref().is_some_and(|workspace| {
						guard.validate(workspace, Instant::now()) == Ok(true)
					})
				})
			},
		);
		drop(document);
		gpu.renderer.wait_idle()?;
		let installed = candidate.and_then(|candidate| {
			let mut shared = self
				.shared
				.lock()
				.map_err(|_| "Editor document lock is poisoned")?;
			let Some(workspace) = shared.as_mut() else {
				return match guard {
					PlayInstall::Transition { .. } => Ok(None),
					PlayInstall::Restart(_) => Err("The project was closed during restart".into()),
				};
			};
			if !guard.validate(workspace, Instant::now())? {
				return Ok(None);
			}
			let Some((scene, _)) = candidate else {
				return match guard {
					PlayInstall::Transition { .. } => Ok(None),
					PlayInstall::Restart(_) => {
						Err("Restart was cancelled during preparation".into())
					}
				};
			};

			// Prior frames are complete. If the authored transition is rejected,
			// restore the previous scene's lighting before drawing again.
			scene.apply_renderer_lights(&mut gpu.renderer)?;
			if let Err(error) = workspace.backend.commit_play_scene(prepared) {
				gpu.scene.apply_renderer_lights(&mut gpu.renderer)?;
				return Err(error.to_string());
			}
			let retired_scene = std::mem::replace(&mut gpu.scene, scene);
			gpu.revision = workspace.backend.session().scene_revision();
			gpu.change_cursor = workspace.backend.change_cursor();
			self.interaction.clear_play_input(workspace);
			self.interaction.clear_error();
			self.interaction.sync_game_status(workspace);
			self.last_tick = None;
			self.dirty = true;
			let presented_key = workspace
				.backend
				.play_status()
				.map(|status| (workspace.generation, status.run_id, status.scene_generation));
			timing.installed();
			drop(shared);
			drop(retired_scene);
			Ok(presented_key)
		});
		// Candidate-only resources are also pruned after a stale or failed commit.
		gpu.assets.prune_unused();
		installed
	}

	pub(super) fn restart_run(&mut self, request: &ActionRequest) -> Result<(), String> {
		let timing = SceneLoadTiming::new("editor", LoadScope::Play, Instant::now());
		let prepared = (|| {
			let shared = self
				.shared
				.lock()
				.map_err(|_| "Editor document lock is poisoned")?;
			let workspace = shared
				.as_ref()
				.ok_or("Open a project before restarting a run")?;
			if workspace.uses_portable_playtest_input() {
				return Err("Finish or cancel the active playtest before restarting the run".into());
			}
			PlayInstall::Restart(request).validate(workspace, Instant::now())?;
			if !self.gpu_matches(workspace) {
				return Err(
					"Wait for the current project to finish loading before restarting".into(),
				);
			}
			let ViewportActionDto::RestartRun {
				run_id,
				expected_revision,
			} = &request.action
			else {
				return Err("Expected a Restart Run request".into());
			};
			workspace
				.backend
				.prepare_restart_play(run_id, *expected_revision)
				.map_err(|error| error.to_string())
		})();
		self.install_timed_play_scene(PlayInstall::Restart(request), prepared, timing)
	}
}
