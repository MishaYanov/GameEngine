use super::*;
use crate::input::GamepadSample;

impl EditorSession {
	pub(super) fn start_play(&mut self) -> Result<(), String> {
		self.require_edit()?;
		self.require_no_transaction()?;
		self.check_playtest_start()?;
		let run = self.prepare_play(self.active_scene_id.clone(), Arc::clone(&self.data))?;
		self.install_play(run);
		Ok(())
	}

	pub(super) fn prepare_play(
		&self,
		scene: SceneId,
		document: Arc<SceneData>,
	) -> Result<GameSession, String> {
		let factory = (self.module_resolver)(&self.project)?;
		let mut run = GameSession::with_factory_for_scene_and_terrain(
			Arc::clone(&self.project),
			scene,
			document,
			factory,
			self.terrain_collider_resolver.clone(),
		)?;
		if let Some(resolver) = &self.animation_resolver {
			run.set_animation_resolver(Arc::clone(resolver))?;
		}
		run.active().require_animation_ready()?;
		if let Some(resolver) = &self.animator_resolver {
			run.set_animator_resolver(Arc::clone(resolver))?;
		}
		run.active().require_animators_ready()?;
		if let Some(resolver) = &self.material_resolver {
			run.set_material_resolver(Arc::clone(resolver))?;
		}
		if let Some(resolver) = &self.input_actions_resolver {
			run.set_input_actions_resolver(Arc::clone(resolver))?;
		}
		run.active().require_input_actions_ready()?;
		if let Some(resolver) = &self.control_graph_resolver {
			run.set_control_graph_resolver(Arc::clone(resolver))?;
		}
		run.active().require_control_graph_ready()?;
		Ok(run)
	}

	pub(super) fn install_play(&mut self, mut run: GameSession) {
		self.playtest.begin(&mut run);
		self.play = Some(run);
		self.scene_revision += 1;
		self.bump();
		engine_logger::info!(target: "engine_core::play", "Play started: revision={}", self.revision);
	}

	pub(super) fn stop_play(&mut self) {
		self.note_playtest_stop();
		if self.play.take().is_some() {
			self.playtest.stop();
			self.scene_revision += 1;
			self.bump();
			engine_logger::info!(target: "engine_core::play", "Play stopped: revision={}", self.revision);
		}
	}

	pub(super) fn set_paused(&mut self, paused: bool) -> Result<(), String> {
		let play = self.play.as_mut().ok_or("Play mode is not active")?;
		if play.active().paused() != paused {
			play.active_mut().set_paused(paused);
			let scope = super::playtest::scope(play);
			self.playtest.record(scope, crate::playtest_trace::PlaytestRecord::Pause { paused });
			self.playtest.neutralize(scope);
			self.bump();
			engine_logger::debug!(target: "engine_core::play", "Play pause changed: paused={paused}, revision={}", self.revision);
		}
		Ok(())
	}

	/// Advance a paused run while preserving its clock owner and pause state.
	pub(crate) fn step_play(&mut self) -> Result<TickOutcome, String> {
		let play = self.play.as_ref().ok_or("Play mode is not active")?;
		if !play.active().paused() || play.pending_transition().is_some() {
			return Err("Pause Play and finish scene travel before stepping".into());
		}
		self.ensure_revision_capacity()?;
		self.revision.checked_add(2).ok_or("Stepping requires two available pause revisions")?;
		let required = play.active().presentation_clock_required();
		let elapsed = 1.0 / f64::from(self.project.fixed_hz);
		self.set_paused(false)?;
		self.require_presentation_clock(true);
		let outcome = self.tick(elapsed);
		self.require_presentation_clock(required);
		self.set_paused(true)?;
		outcome
	}

	/// Register a presentation clock requirement on the active Play scene.
	pub fn require_presentation_clock(&mut self, required: bool) {
		if let Some(play) = &mut self.play {
			play.active_mut().require_presentation_clock(required);
		}
	}

	pub(super) fn set_play_input(&mut self, movement: [f32; 3]) -> Result<(), String> {
		let play = self.play.as_mut().ok_or("Play mode is not active")?;
		if play
			.active_mut()
			.set_targeted_input(&MovementTarget::AllControlled, movement)?
		{
			self.bump();
		}
		Ok(())
	}

	pub(super) fn set_play_character_input(
		&mut self,
		key: String,
		movement_xz: [f32; 2],
		jump_held: bool,
	) -> Result<(), String> {
		let key = EntityKey::new(key)?;
		self.play
			.as_mut()
			.ok_or("Play mode is not active")?
			.active_mut()
			.set_character_input(&key, movement_xz, jump_held)?;
		self.bump();
		Ok(())
	}

	pub(super) fn set_entity_input(
		&mut self,
		entity: String,
		movement: [f32; 3],
	) -> Result<(), String> {
		let entity = EntityKey::new(entity)?;
		let play = self.play.as_mut().ok_or("Play mode is not active")?;
		if play
			.active_mut()
			.set_targeted_input(&MovementTarget::Entity(entity), movement)?
		{
			self.bump();
		}
		Ok(())
	}

	pub fn tick(&mut self, elapsed: f64) -> Result<TickOutcome, String> {
		if !elapsed.is_finite() || elapsed < 0.0 {
			return Err("Elapsed time must be finite and nonnegative".into());
		}
		if self.scene_revision == u64::MAX {
			return Err("Render revision space exhausted".into());
		}
		let Some(play) = self.play.as_mut() else {
			return Ok(TickOutcome::default());
		};
		let outcome = play.tick(elapsed)?;
		self.playtest.committed(play, &outcome);
		if !outcome.changes.is_empty() {
			self.scene_revision += 1;
		}
		Ok(outcome)
	}

	/// Samples keyboard and controller input together for the current Play owner.
	pub fn set_game_controls_from_codes(
		&mut self,
		held_codes: &HashSet<String>,
		gamepad: GamepadSample,
	) -> Result<(), String> {
		let defaults = InputProfile::default();
		let profile = self.project.input_profile.as_ref().unwrap_or(&defaults);
		let input = profile.resolve_controls_from_codes(held_codes, gamepad);
		self.set_game_keyboard_input(&MovementTarget::AllControlled, input)
	}

	pub fn sample_action_codes(
		&mut self,
		held_codes: &HashSet<String>,
		physical: crate::input::PhysicalGamepadSample,
	) -> Result<bool, String> {
		self.play
			.as_mut()
			.ok_or("Play mode is not active")?
			.active_mut()
			.sample_action_codes(held_codes, physical)
	}

	pub fn sample_action_keys(
		&mut self,
		state: &crate::InputState,
		physical: crate::input::PhysicalGamepadSample,
	) -> Result<bool, String> {
		self.play
			.as_mut()
			.ok_or("Play mode is not active")?
			.active_mut()
			.sample_action_keys(state, physical)
	}

	pub fn has_authored_input_actions(&self) -> bool {
		self.play
			.as_ref()
			.is_some_and(|run| run.active().input_action_map().is_some())
	}

	pub fn play_input_action_map(&self) -> Option<&crate::input::InputActionMap> {
		self.play.as_ref()?.active().input_action_map()
	}

	/// Replace the runtime map after validating a local Player keyboard edit.
	pub fn replace_play_input_action_map(
		&mut self,
		map: crate::input::InputActionMap,
	) -> Result<(), String> {
		let active = self
			.play
			.as_mut()
			.ok_or("Play mode is not active")?
			.active_mut();
		active.install_input_action_map(Some(map))?;
		active.clear_input();
		Ok(())
	}

	pub fn action_map_binds_key(&self, key: crate::Key) -> Option<bool> {
		self.play.as_ref()?.active().authored_action_binds_key(key)
	}

	pub fn action_map_uses_pointer_look(&self) -> bool {
		self.play
			.as_ref()
			.is_none_or(|run| run.active().uses_pointer_look())
	}

	pub fn play_has_game_camera_owner(&self) -> bool {
		self.play
			.as_ref()
			.is_some_and(|game| game.active().owns_game_camera_view())
	}

	pub fn camera_input_owner(&self) -> Option<crate::camera_input::CameraInputOwner> {
		self.play.as_ref()?.camera_input_owner()
	}

	pub fn owns_camera_input(&self, owner: &crate::camera_input::CameraInputOwner) -> bool {
		self.play
			.as_ref()
			.is_some_and(|play| play.owns_camera_input(owner))
	}

	pub fn submit_play_pointer(&mut self, sample: Option<[f32; 3]>) -> Result<(), String> {
		if self.project().gameplay_settings.as_ref()
			.and_then(|settings| settings.get("targeting")).is_none()
		{
			return Ok(());
		}
		crate::playtest_trace::validate_pointer(sample)?;
		let Some(play) = self.play.as_mut() else { return Ok(()) };
		if play.active_mut().sample_pointer(sample) {
			self.playtest.record(
				super::playtest::scope(play),
				crate::playtest_trace::PlaytestRecord::Pointer { sample },
			);
		}
		Ok(())
	}

	pub fn submit_camera_input(
		&mut self,
		run_id: &str,
		scene_generation: u64,
		mut intent: CameraIntent,
	) -> Result<(), String> {
		let play = self.play
			.as_mut()
			.ok_or("Play mode is not active")?;
		play.submit_camera_input(run_id, scene_generation, intent)?;
		if play.active().first_person_state().is_some() {
			intent.log_distance_delta = 0.0;
		}
		if !intent.is_empty() {
			self.playtest.record(super::playtest::scope(play), crate::playtest_trace::PlaytestRecord::Look {
				yaw_delta: intent.yaw_delta,
				pitch_delta: intent.pitch_delta,
				log_distance_delta: intent.log_distance_delta,
			});
		}
		Ok(())
	}

	/// Checks the owning run and scene generation without building a status DTO.
	pub fn owns_play_scene(&self, run_id: &str, scene_generation: u64) -> bool {
		self.play.as_ref().is_some_and(|play| {
			play.run_id() == run_id && play.scene_generation() == scene_generation
		})
	}

	pub fn play_status(&self) -> Option<PlayStatusDto> {
		self.play_status_with_input(None)
	}

	pub fn play_status_with_input(&self, profile: Option<&InputProfile>) -> Option<PlayStatusDto> {
		self.play
			.as_ref()
			.map(|play| play.status_with_input(profile))
	}

	pub fn play_environment(&self) -> Option<&crate::environment_profile::RuntimeEnvironment> {
		self.play.as_ref()?.environment()
	}

	pub fn play_materials(&self) -> Option<Arc<crate::material::MaterialSnapshot>> {
		self.play.as_ref().map(|play| Arc::clone(play.active().materials()))
	}

	/// The optional `surface_rain` scene binding names the emitter that drives ripples.
	pub fn surface_weather(&self) -> SurfaceWeather {
		let Some(play) = &self.play else {
			return SurfaceWeather::default();
		};
		let active = play.active();
		let elapsed_seconds = active.environment_clock().elapsed_seconds(active.project().fixed_hz);
		if let Some(environment) = play.environment() {
			return SurfaceWeather { elapsed_seconds, rain_intensity: environment.values.wet_intensity };
		}
		let world = active.world();
		let raining = world
			.binding_key("surface_rain")
			.and_then(|key| world.entity_index(key))
			.and_then(|index| world.data().entities[index].particle_emitter.as_ref())
			.is_some_and(|emitter| emitter.enabled && emitter.settings.rate_per_second > 0.0);
		SurfaceWeather {
			elapsed_seconds,
			rain_intensity: if raining { 1.0 } else { 0.0 },
		}
	}

	pub(crate) fn play_run_id(&self) -> Option<&str> {
		self.play.as_ref().map(GameSession::run_id)
	}

	pub fn play_ui_value(
		&self,
		binding: &crate::ui_document::UiBinding,
	) -> Option<crate::ui_document::UiValue> {
		self.play.as_ref()?.ui_value(binding)
	}
	pub fn play_progress<P: GameProgress>(&self) -> Option<&P> {
		self.play.as_ref()?.progress::<P>()
	}
	/// Always resolve tools from the installed run, never a preview or pending scene.
	pub fn play_module_tools<T: 'static>(&self) -> Option<&T> {
		self.play_simulation()?.module_tools()
	}
	pub fn apply_play_progress(&mut self, actions: &[ProgressAction]) -> Result<(), String> {
		self.require_no_transaction()?;
		self.ensure_revision_capacity()?;
		if self
			.play
			.as_mut()
			.ok_or("Play mode is not active")?
			.apply_progress_actions(actions)?
		{
			self.bump();
		}
		Ok(())
	}
	pub fn prepare_new_game(
		&self,
		scene_id: SceneId,
		document: Arc<SceneData>,
	) -> Result<PreparedScene, String> {
		self.require_no_transaction()?;
		self.ensure_revision_capacity()?;
		self.play
			.as_ref()
			.ok_or("Play mode is not active")?
			.prepare_new_game(scene_id, document)
	}

	pub fn prepare_restored_game<P: GameProgress>(
		&self,
		scene_id: SceneId,
		document: Arc<SceneData>,
		progress: P,
	) -> Result<PreparedScene, String> {
		self.require_no_transaction()?;
		self.ensure_revision_capacity()?;
		self.play
			.as_ref()
			.ok_or("Play mode is not active")?
			.prepare_restored_game(scene_id, document, progress)
	}
	pub(crate) fn play_simulation(&self) -> Option<&crate::simulation_session::SimulationSession> {
		self.play.as_ref().map(GameSession::active)
	}

	/// Lazy projection so a viewport can cap work without assembling a full runtime inspection.
	pub fn play_character_motion(&self) -> impl Iterator<Item = crate::character_controller::CommittedMotion> + '_ {
		self.play_simulation().into_iter().flat_map(|s| s.committed_motion())
	}

	pub fn play_collider_bounds(&self, key: &EntityKey) -> Option<crate::bounds::Bounds3> {
		self.play_simulation()?.collider_bounds(key)
	}

	pub fn play_held_grip(&self) -> Option<crate::simulation_session::HeldGripPreview> {
		self.play_simulation()?.held_grip_preview()
	}

	pub fn play_scene_id(&self) -> Option<&SceneId> {
		self.play.as_ref().map(|play| play.active().scene_id())
	}

	pub fn pending_play_scene(&self) -> Option<&SceneId> {
		self.play.as_ref()?.pending_scene()
	}

	pub(super) fn test_manual_scene_route(
		&mut self,
		route: &crate::project::SceneRouteId,
	) -> Result<(), String> {
		self.require_no_transaction()?;
		if !self.project.scene_routes.iter().any(|candidate| {
			&candidate.id == route
				&& matches!(
					candidate.activate,
					crate::project::SceneRouteActivation::Manual
				)
		}) {
			return Err("Select a manual route to test in Play".into());
		}
		self.play
			.as_mut()
			.ok_or("Start Play before testing a scene route")?
			.request_route(route)?;
		self.bump();
		Ok(())
	}

	pub(super) fn retry_failed_scene_route(
		&mut self,
		run_id: &str,
		scene_generation: u64,
		attempt_id: u64,
	) -> Result<(), String> {
		let play = self.play.as_ref().ok_or("Play mode is not active")?;
		if play.run_id() != run_id || play.scene_generation() != scene_generation {
			return Err("Play changed. Select the failed transition again.".into());
		}
		let attempt = play
			.failed_transition()
			.filter(|attempt| attempt.id() == attempt_id && attempt.route_id().is_some())
			.cloned()
			.ok_or("That scene transition is no longer available to retry")?;
		self.retry_scene_transition(&attempt)
	}

	pub fn skip_play_sequence(&mut self) -> bool {
		self.play
			.as_mut()
			.is_some_and(|play| play.active_mut().skip_sequence())
	}

	pub fn pending_scene_transition(&self) -> Option<&crate::game_session::SceneTransitionAttempt> {
		self.play.as_ref()?.pending_transition()
	}

	pub fn prepare_scene_transition(
		&self,
		attempt: &crate::game_session::SceneTransitionAttempt,
		document: Arc<SceneData>,
	) -> Result<PreparedScene, String> {
		self.require_no_transaction()?;
		self.ensure_revision_capacity()?;
		self.play
			.as_ref()
			.ok_or("Play mode is not active")?
			.prepare_transition(attempt, document)
	}

	pub fn finish_unsuccessful_scene_transition(
		&mut self,
		attempt: &crate::game_session::SceneTransitionAttempt,
		failed: bool,
	) -> Result<(), String> {
		self.require_no_transaction()?;
		let play = self.play.as_mut().ok_or("Play mode is not active")?;
		if failed {
			play.fail_transition(attempt)?;
		} else {
			play.cancel_transition(attempt)?;
		}
		self.bump();
		Ok(())
	}

	pub fn retry_scene_transition(
		&mut self,
		attempt: &crate::game_session::SceneTransitionAttempt,
	) -> Result<(), String> {
		self.require_no_transaction()?;
		self.play
			.as_mut()
			.ok_or("Play mode is not active")?
			.retry_transition(attempt)?;
		self.bump();
		Ok(())
	}

	pub fn approach_scene_route(&self) -> Option<&crate::project::SceneRoute> {
		self.play.as_ref()?.approach_route()
	}

	pub fn should_retain_scene_preload(&self, route: &crate::project::SceneRouteId) -> bool {
		self.play
			.as_ref()
			.is_some_and(|play| play.should_retain_preload(route))
	}

	pub fn prepare_pending_play_scene(&self) -> Result<(PreparedScene, Arc<SceneData>), String> {
		self.require_no_transaction()?;
		self.ensure_revision_capacity()?;
		let play = self.play.as_ref().ok_or("Play mode is not active")?;
		let scene_id = play
			.pending_scene()
			.ok_or("No runtime scene request is pending")?;
		let document = self.scene_document(scene_id)?;
		let prepared = play.prepare_pending_scene(Arc::clone(&document))?;
		let document = if play
			.pending_transition()
			.is_some_and(|attempt| attempt.route_id().is_some())
		{
			prepared.world_data()
		} else {
			prepared.entry_document().unwrap_or(document)
		};
		Ok((prepared, document))
	}

	pub fn prepare_play_scene(
		&self,
		scene_id: SceneId,
		document: Arc<SceneData>,
	) -> Result<PreparedScene, String> {
		self.require_no_transaction()?;
		self.ensure_revision_capacity()?;

		self.play
			.as_ref()
			.ok_or("Play mode is not active")?
			.prepare_scene(scene_id, document)
	}

	pub fn commit_play_scene(&mut self, prepared: PreparedScene) -> Result<(), String> {
		self.require_no_transaction()?;
		self.ensure_revision_capacity()?;

		let play = self.play
			.as_mut()
			.ok_or("Play mode is not active")?;
		play.commit_scene(prepared)?;
		self.playtest.transition(play);

		self.scene_revision += 1;
		Ok(())
	}
}
