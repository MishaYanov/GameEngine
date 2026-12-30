use crate::camera_input::{CameraInputOwner, CameraIntent};
use crate::game_progress::{GameProgress, ProgressAction, ProgressState};
use crate::project::{
	ProjectData, SceneRoute, SceneRouteActivation, SceneRouteId, SceneRoutePreload,
};
use crate::scene_catalog::SceneId;
use crate::simulation_session::{
	GameModuleFactory, SimulationSession, TickOutcome, WorldRegionState,
};
use crate::world::{PreparedTerrainColliders, TerrainColliderResolver};
use crate::{SceneData, command::PlayStatusDto};
use std::{collections::HashMap, sync::Arc};

const MAX_ARCHIVED_REGION_BYTES: usize = 4 * 1024 * 1024;

struct ArchivedRegions {
	snapshot: WorldRegionState,
	bytes: usize,
}

pub struct GameSession {
	terrain_collider_resolver: Option<TerrainColliderResolver>,
	animation_resolver: Option<crate::animation::AnimationResolver>,
	animator_resolver: Option<crate::animation::AnimatorResolver>,
	material_resolver: Option<crate::simulation_session::MaterialResolver>,
	input_actions_resolver: Option<crate::simulation_session::InputActionsResolver>,
	control_graph_resolver: Option<crate::simulation_session::ControlGraphResolver>,
	project: Arc<ProjectData>,
	factory: Arc<dyn GameModuleFactory>,
	active: SimulationSession,
	play_session_id: String,
	identity: Arc<String>,
	progress: ProgressState,
	scene_generation: u64,
	next_attempt_id: u64,
	pending_transition: Option<PendingTransition>,
	failed_transition: Option<SceneTransitionAttempt>,
	region_archive: HashMap<SceneId, ArchivedRegions>,
}

/// Copyable work identity for one scene-transition attempt. Hosts retain a
/// token while preparing data and must submit the same token for adoption.
#[derive(Clone, Debug)]
pub struct SceneTransitionAttempt {
	id: u64,
	owner: Arc<String>,
	source_generation: u64,
	scene_id: SceneId,
	route_id: Option<SceneRouteId>,
}

impl SceneTransitionAttempt {
	pub fn id(&self) -> u64 {
		self.id
	}

	pub fn scene_id(&self) -> &SceneId {
		&self.scene_id
	}

	pub fn route_id(&self) -> Option<&SceneRouteId> {
		self.route_id.as_ref()
	}

	fn matches(&self, other: &Self) -> bool {
		Arc::ptr_eq(&self.owner, &other.owner)
			&& self.id == other.id
			&& self.source_generation == other.source_generation
	}
}

struct PendingTransition {
	attempt: SceneTransitionAttempt,
	previous_pause: Option<bool>,
}

pub struct PreparedScene {
	new_run: Option<(ProgressState, Arc<String>)>,
	owner: Arc<String>,
	expected_generation: u64,
	restore_guard: Option<(u64, u64)>,
	attempt: Option<SceneTransitionAttempt>,
	simulation: SimulationSession,
}

impl PreparedScene {
	pub fn scene_id(&self) -> &SceneId {
		self.simulation.scene_id()
	}

	/// The immutable document actually used by the candidate world.
	pub fn world_data(&self) -> Arc<SceneData> {
		self.simulation.document()
	}

	/// Use the progress-projected scene for native assembly when the module
	/// supplied an entry hook. Otherwise retain the host's ordinary document.
	pub fn entry_document(&self) -> Option<Arc<SceneData>> {
		self.simulation
			.entry_progress_revision
			.map(|_| self.world_data())
	}

	/// Apply a same-world checkpoint before a prepared run is installed.
	pub fn restore_region_state(&mut self, snapshot: WorldRegionState) -> Result<(), String> {
		if self.new_run.is_none() {
			return Err("Region checkpoints require a prepared run replacement".into());
		}
		self.simulation.restore_region_state(snapshot)
	}
}

impl GameSession {
	pub fn environment(&self) -> Option<&crate::environment_profile::RuntimeEnvironment> {
		self.active.environment()
	}

	pub fn set_animation_resolver(
		&mut self,
		resolver: crate::animation::AnimationResolver,
	) -> Result<(), String> {
		self.active.set_animation_resolver(Arc::clone(&resolver))?;
		self.animation_resolver = Some(resolver);
		Ok(())
	}
	pub fn set_animator_resolver(
		&mut self,
		resolver: crate::animation::AnimatorResolver,
	) -> Result<(), String> {
		self.active.set_animator_resolver(Arc::clone(&resolver))?;
		self.animator_resolver = Some(resolver);
		Ok(())
	}

	pub fn set_material_resolver(
		&mut self,
		resolver: crate::simulation_session::MaterialResolver,
	) -> Result<(), String> {
		self.active.set_material_resolver(&resolver)?;
		self.material_resolver = Some(resolver);
		Ok(())
	}
	pub fn set_input_actions_resolver(
		&mut self,
		resolver: crate::simulation_session::InputActionsResolver,
	) -> Result<(), String> {
		self.active.set_input_actions_resolver(&resolver)?;
		self.input_actions_resolver = Some(resolver);
		Ok(())
	}
	pub fn set_control_graph_resolver(
		&mut self,
		resolver: crate::simulation_session::ControlGraphResolver,
	) -> Result<(), String> {
		self.active.set_control_graph_resolver(&resolver)?;
		self.control_graph_resolver = Some(resolver);
		Ok(())
	}

	pub fn play_session_id(&self) -> &str {
		&self.play_session_id
	}

	pub fn run_id(&self) -> &str {
		&self.identity
	}

	pub fn status(&self) -> PlayStatusDto {
		self.status_with_input(None)
	}

	pub(crate) fn status_with_input(
		&self,
		profile_override: Option<&crate::input::InputProfile>,
	) -> PlayStatusDto {
		let failed = self.failed_transition();
		PlayStatusDto {
			play_session_id: self.play_session_id.clone(),
			run_id: self.run_id().to_owned(),
			scene_generation: self.scene_generation,
			scene_id: self.active.scene_id().clone(),
			paused: self.active.paused(),
			pending_scene_id: self.pending_scene().cloned(),
			failed_scene_id: failed.map(|attempt| attempt.scene_id().clone()),
			failed_scene_attempt_id: failed
				.filter(|attempt| attempt.route_id().is_some())
				.map(SceneTransitionAttempt::id),
			sequence: self.active.sequence_presentation(),
			resident_regions: self.active.resident_regions(),
			gameplay: self
				.active
				.gameplay_status(self.progress.view(), profile_override),
		}
	}

	pub fn progress<P: GameProgress>(&self) -> Option<&P> {
		self.progress.view().get::<P>()
	}
	pub(crate) fn presentation_camera(&self) -> crate::Camera {
		self.active.presentation_camera(self.progress.view())
	}
	pub fn progress_revision(&self) -> u64 {
		self.progress.view().revision()
	}
	pub fn apply_progress_actions(&mut self, actions: &[ProgressAction]) -> Result<bool, String> {
		self.progress.apply_batch(actions)
	}
	pub fn tick(&mut self, elapsed: f64) -> Result<TickOutcome, String> {
		if self.pending_route().is_some() {
			self.active.set_paused(true);
		}
		let outcome = self.active.tick_with_progress(
			elapsed,
			&mut self.progress,
			self.pending_transition.is_some(),
		)?;
		if let Some(scene_id) = &outcome.requested_scene {
			self.begin_transition(scene_id.clone(), outcome.requested_route.clone())?;
			engine_logger::debug!(target: "engine_core::play", "Runtime scene transition requested: tick={}, generation={}", outcome.tick, self.scene_generation);
		}
		Ok(outcome)
	}
	pub fn needs_tick(&self) -> bool {
		self.pending_route().is_none() && self.active.needs_tick_with_progress(self.progress.view())
	}
	/// Resolve only the typed value declared by a game UI binding.
	pub fn ui_value(&self, binding: &crate::ui_document::UiBinding) -> Option<crate::ui_document::UiValue> {
		use crate::ui_document::{UiField, UiSource, UiValue};
		let world = self.active();
		let player = world.local_player();
		let key = match binding.source {
			UiSource::Gameplay => {
				let key = binding.target.as_deref()?;
				if binding.field != UiField::Value || !crate::game_progress::valid_value_key(key) {
					return None;
				}
				return self.progress.ui_value(key).map(UiValue::Integer);
			}
			UiSource::LocalPlayer => player?.key.clone(),
			UiSource::Object => {
				let key = crate::EntityKey::new(binding.target.as_deref()?).ok()?;
				world.runtime_handle(&key)?.key
			}
			UiSource::SceneBinding => world.runtime_handle_by_binding(binding.target.as_deref()?)?.key,
		};
		if binding.field == UiField::Health {
			let local = player.is_some_and(|player| player.key == key);
			let (current, maximum) = self.progress.ui_health(&key, local)?;
			Some(UiValue::Health { current, maximum })
		} else {
			world.ui_motion(&key, binding.field)
		}
	}
	pub fn active(&self) -> &SimulationSession {
		&self.active
	}
	pub fn camera_replay_state(
		&self,
	) -> Result<crate::camera_replay::CameraReplayProjection, String> {
		self.active.camera_replay_state()
	}
	pub fn active_mut(&mut self) -> &mut SimulationSession {
		&mut self.active
	}
	pub fn scene_generation(&self) -> u64 {
		self.scene_generation
	}

	/// The outstanding destination stays available for synchronous hosts.
	pub fn pending_scene(&self) -> Option<&SceneId> {
		self.pending_transition()
			.map(SceneTransitionAttempt::scene_id)
	}

	pub fn pending_transition(&self) -> Option<&SceneTransitionAttempt> {
		self.pending_transition
			.as_ref()
			.map(|pending| &pending.attempt)
	}

	pub fn failed_transition(&self) -> Option<&SceneTransitionAttempt> {
		self.failed_transition.as_ref()
	}

	pub fn pending_route(&self) -> Option<&SceneRoute> {
		self.project
			.scene_route(self.pending_transition()?.route_id()?)
	}

	pub fn approach_route(&self) -> Option<&SceneRoute> {
		self.project
			.scene_routes
			.iter()
			.filter_map(|route| {
				let distance = self.preload_distance(route, false)?;
				Some((route, distance))
			})
			.min_by(|(a, a_distance), (b, b_distance)| {
				b.priority
					.cmp(&a.priority)
					.then_with(|| a_distance.total_cmp(b_distance))
					.then_with(|| a.id.as_str().cmp(b.id.as_str()))
			})
			.map(|(route, _)| route)
	}

	pub fn should_retain_preload(&self, route_id: &SceneRouteId) -> bool {
		self.project
			.scene_route(route_id)
			.is_some_and(|route| self.preload_distance(route, true).is_some())
	}

	/// Request a route through an explicit host action. Sensor routes require a
	/// currently committed overlap; sequence routes come from the fixed step.
	pub fn request_route(
		&mut self,
		route_id: &SceneRouteId,
	) -> Result<SceneTransitionAttempt, String> {
		let route = self
			.project
			.scene_route(route_id)
			.ok_or("Unknown scene route")?;
		self.validate_live_route(route)?;
		match &route.activate {
			SceneRouteActivation::Manual => {}
			SceneRouteActivation::SequenceCompleted { .. } => {
				return Err("This scene route waits for sequence completion".into());
			}
			_ if self.active.route_overlaps(&route.activate) => {}
			_ => return Err("The player is outside the scene route trigger".into()),
		}
		self.begin_transition(route.to.clone(), Some(route.id.clone()))
	}

	pub fn cancel_transition(&mut self, attempt: &SceneTransitionAttempt) -> Result<(), String> {
		if self
			.failed_transition
			.as_ref()
			.is_some_and(|failed| failed.matches(attempt))
		{
			self.failed_transition = None;
			return Ok(());
		}
		self.clear_transition(attempt)
	}

	pub fn fail_transition(&mut self, attempt: &SceneTransitionAttempt) -> Result<(), String> {
		self.clear_transition(attempt)?;
		self.failed_transition = Some(attempt.clone());
		Ok(())
	}

	pub fn retry_transition(
		&mut self,
		attempt: &SceneTransitionAttempt,
	) -> Result<SceneTransitionAttempt, String> {
		if self
			.failed_transition
			.as_ref()
			.is_none_or(|failed| !failed.matches(attempt))
		{
			return Err("Scene transition is no longer available to retry".into());
		}
		if let Some(route_id) = attempt.route_id()
			&& let Some(route) = self.project.scene_route(route_id)
		{
			self.validate_live_route(route)?;
		}
		self.begin_transition(attempt.scene_id.clone(), attempt.route_id.clone())
	}

	pub fn prepare_pending_scene(&self, document: Arc<SceneData>) -> Result<PreparedScene, String> {
		let attempt = self
			.pending_transition()
			.ok_or("No runtime scene request is pending")?;
		self.prepare_transition(attempt, document)
	}

	pub fn prepare_transition(
		&self,
		attempt: &SceneTransitionAttempt,
		document: Arc<SceneData>,
	) -> Result<PreparedScene, String> {
		self.current_transition(attempt)?;
		let mut prepared = self.prepare_scene_candidate(attempt.scene_id.clone(), document)?;
		prepared.attempt = Some(attempt.clone());
		Ok(prepared)
	}

	pub fn prepare_scene(
		&self,
		scene_id: SceneId,
		document: Arc<SceneData>,
	) -> Result<PreparedScene, String> {
		if let Some(attempt) = self.pending_transition()
			&& attempt.scene_id() == &scene_id
		{
			return self.prepare_transition(attempt, document);
		}
		self.prepare_scene_candidate(scene_id, document)
	}

	fn prepare_scene_candidate(
		&self,
		scene_id: SceneId,
		mut document: Arc<SceneData>,
	) -> Result<PreparedScene, String> {
		if self.active.scene_id() == &scene_id
			&& !self.pending_transition().is_some_and(|attempt| attempt.scene_id() == &scene_id)
		{
			return Err("Cannot prepare active scene".into());
		}

		self.scene_generation
			.checked_add(1)
			.ok_or_else(|| "Scene generation counter is exhausted".to_string())?;

		self.project
			.validate_scene_routes_for(&scene_id, &document)?;
		let route = self.pending_route().filter(|route| route.to == scene_id);
		if let Some(route) = route {
			document = route.prepare_arrival(document)?;
		}
		let terrain = PreparedTerrainColliders::resolve(
			self.terrain_collider_resolver.as_ref(),
			&scene_id,
			&document,
		)?;
		let mut simulation = SimulationSession::with_shared_project_for_scene_and_terrain(
			Arc::clone(&self.project),
			scene_id,
			document,
			self.factory.as_ref(),
			terrain,
			Some(self.progress.view()),
		)?;

		if let Some(archived) = self.region_archive.get(simulation.scene_id()) {
			simulation.restore_region_state(archived.snapshot.clone())?;
		}
		simulation.set_paused(self.active.paused());
		if let Some(resolver) = &self.animation_resolver {
			simulation.set_animation_resolver(Arc::clone(resolver))?;
		}
		simulation.require_animation_ready()?;
		if let Some(resolver) = &self.animator_resolver {
			simulation.set_animator_resolver(Arc::clone(resolver))?;
		}
		simulation.require_animators_ready()?;
		if let Some(resolver) = &self.material_resolver {
			simulation.set_material_resolver(resolver)?;
		}
		if let Some(resolver) = &self.input_actions_resolver {
			simulation.set_input_actions_resolver(resolver)?;
		}
		simulation.require_input_actions_ready()?;
		if let Some(resolver) = &self.control_graph_resolver {
			simulation.set_control_graph_resolver(resolver)?;
		}
		simulation.require_control_graph_ready()?;

		self.validate_route_conditions(&simulation, self.progress.view())?;
		if let Some(instance) = route.and_then(|route| route.start_sequence.as_ref()) {
			simulation.queue_sequence(instance)?;
		}

		Ok(PreparedScene {
			new_run: None,
			owner: Arc::clone(&self.identity),
			expected_generation: self.scene_generation,
			restore_guard: None,
			attempt: None,
			simulation,
		})
	}

	pub fn with_factory_for_scene(
		project: Arc<ProjectData>,
		scene_id: SceneId,
		document: Arc<SceneData>,
		factory: Arc<dyn GameModuleFactory>,
	) -> Result<Self, String> {
		Self::with_factory_for_scene_and_terrain(project, scene_id, document, factory, None)
	}

	/// Start a session with terrain resolution for its first scene, transitions,
	/// and replacement runs.
	pub fn with_factory_for_scene_and_terrain(
		project: Arc<ProjectData>,
		scene_id: SceneId,
		document: Arc<SceneData>,
		factory: Arc<dyn GameModuleFactory>,
		terrain_collider_resolver: Option<TerrainColliderResolver>,
	) -> Result<Self, String> {
		Self::start_run(
			project,
			scene_id,
			document,
			factory,
			terrain_collider_resolver,
			None,
		)
	}

	fn start_run(
		project: Arc<ProjectData>,
		scene_id: SceneId,
		document: Arc<SceneData>,
		factory: Arc<dyn GameModuleFactory>,
		terrain_collider_resolver: Option<TerrainColliderResolver>,
		restored_progress: Option<ProgressState>,
	) -> Result<Self, String> {
		project.validate_scene_routes_for(&scene_id, &document)?;
		let terrain = PreparedTerrainColliders::resolve(
			terrain_collider_resolver.as_ref(),
			&scene_id,
			&document,
		)?;
		let progress = match restored_progress {
			Some(progress) => progress,
			None => factory.create_progress()?,
		};
		let active = SimulationSession::with_shared_project_for_scene_and_terrain(
			Arc::clone(&project),
			scene_id,
			document,
			factory.as_ref(),
			terrain,
			Some(progress.view()),
		)?;

		let session = Self {
			terrain_collider_resolver,
			animation_resolver: None,
			animator_resolver: None,
			material_resolver: None,
			input_actions_resolver: None,
			control_graph_resolver: None,
			project,
			factory,
			active,
			play_session_id: uuid::Uuid::new_v4().to_string(),
			identity: Arc::new(uuid::Uuid::new_v4().to_string()),
			progress,
			scene_generation: 0,
			next_attempt_id: 0,
			pending_transition: None,
			failed_transition: None,
			region_archive: HashMap::new(),
		};
		session.validate_route_conditions(&session.active, session.progress.view())?;
		Ok(session)
	}

	pub fn prepare_new_game(
		&self,
		scene_id: SceneId,
		document: Arc<SceneData>,
	) -> Result<PreparedScene, String> {
		self.prepare_replacement_run(scene_id, document, None)
	}

	/// Rebuild transient state around module-validated durable progress. The
	/// returned candidate belongs to this exact run, generation, and tick.
	pub fn prepare_restored_game<P: GameProgress>(
		&self,
		scene_id: SceneId,
		document: Arc<SceneData>,
		progress: P,
	) -> Result<PreparedScene, String> {
		if self.progress::<P>().is_none() {
			return Err("Restored progress does not match the active game module".into());
		}
		self.prepare_replacement_run(scene_id, document, Some(ProgressState::new(progress)?))
	}

	fn prepare_replacement_run(
		&self,
		scene_id: SceneId,
		document: Arc<SceneData>,
		restored_progress: Option<ProgressState>,
	) -> Result<PreparedScene, String> {
		let restore_guard = restored_progress
			.as_ref()
			.map(|_| (self.active.tick_index(), self.progress_revision()));
		let mut next = Self::start_run(
			Arc::clone(&self.project),
			scene_id,
			document,
			Arc::clone(&self.factory),
			self.terrain_collider_resolver.clone(),
			restored_progress,
		)?;
		if let Some(resolver) = &self.animation_resolver {
			next.set_animation_resolver(Arc::clone(resolver))?;
		}
		next.active.require_animation_ready()?;
		if let Some(resolver) = &self.animator_resolver {
			next.set_animator_resolver(Arc::clone(resolver))?;
		}
		next.active.require_animators_ready()?;
		if let Some(resolver) = &self.material_resolver {
			next.set_material_resolver(Arc::clone(resolver))?;
		}
		if let Some(resolver) = &self.input_actions_resolver {
			next.set_input_actions_resolver(Arc::clone(resolver))?;
		}
		next.active.require_input_actions_ready()?;
		if let Some(resolver) = &self.control_graph_resolver {
			next.set_control_graph_resolver(Arc::clone(resolver))?;
		}
		next.active.require_control_graph_ready()?;
		Ok(PreparedScene {
			owner: Arc::clone(&self.identity),
			expected_generation: self.scene_generation,
			restore_guard,
			attempt: None,
			simulation: next.active,
			new_run: Some((next.progress, next.identity)),
		})
	}

	/// Capture an owner once when a native viewport grabs the pointer.
	pub fn camera_input_owner(&self) -> Option<CameraInputOwner> {
		self.camera_input_active().then(|| CameraInputOwner {
			run_id: self.run_id().to_owned(),
			scene_generation: self.scene_generation,
		})
	}

	pub fn owns_camera_input(&self, owner: &CameraInputOwner) -> bool {
		self.camera_input_active()
			&& self.scene_generation == owner.scene_generation
			&& self.run_id() == owner.run_id
	}

	fn camera_input_active(&self) -> bool {
		!self.active.paused() && self.active.accepts_camera_look()
	}

	/// Switch a running presentation camera without modifying its authored scene.
	pub fn set_runtime_camera(
		&mut self,
		run_id: &str,
		scene_generation: u64,
		target: Option<crate::runtime_lifecycle::RuntimeEntityHandle>,
	) -> Result<(), String> {
		if self.run_id() != run_id || self.scene_generation() != scene_generation {
			return Err("Camera switch belongs to an inactive run or scene".into());
		}
		self.active_mut().set_runtime_camera(target)
	}

	pub fn submit_camera_input(
		&mut self,
		run_id: &str,
		scene_generation: u64,
		intent: CameraIntent,
	) -> Result<(), String> {
		if self.run_id() != run_id || self.scene_generation() != scene_generation {
			return Err("Camera input belongs to an inactive run or scene".into());
		}
		self.active_mut().submit_camera_input(intent)
	}

	pub fn commit_scene(&mut self, mut prepared: PreparedScene) -> Result<(), String> {
		if !Arc::ptr_eq(&self.identity, &prepared.owner) {
			return Err("Prepared scene belongs to another game session".into());
		}
		if prepared.expected_generation != self.scene_generation {
			return Err("Scene generation counter is out of sync".into());
		}
		if prepared
			.restore_guard
			.is_some_and(|guard| guard != (self.active.tick_index(), self.progress_revision()))
		{
			return Err("Progress advanced while Continue was being prepared".into());
		}

		let restarted = prepared.new_run.is_some();
		if !restarted
			&& prepared
				.simulation
				.entry_progress_revision
				.is_some_and(|revision| revision != self.progress_revision())
		{
			return Err("Progress advanced while scene entry was being prepared".into());
		}
		let next_generation = if restarted {
			0
		} else {
			self.scene_generation
				.checked_add(1)
				.ok_or_else(|| "Scene generation counter is exhausted".to_string())?
		};

		if let Some(attempt) = &prepared.attempt {
			self.current_transition(attempt)?;
			if let Some(route) = self.pending_route() {
				self.validate_live_route(route)?;
			}
		} else if !restarted && self.pending_route().is_some() {
			return Err("Prepared scene is missing the active transition attempt".into());
		}
		let from = self.active.scene_id().clone();
		let to = prepared.scene_id().clone();
		let archived = if restarted {
			None
		} else {
			self.prepare_region_archive(&from, &to)?
		};
		if !restarted {
			prepared.simulation.continue_environment_from(&self.active)?;
			let paused = self
				.pending_transition
				.as_ref()
				.and_then(|pending| pending.previous_pause)
				.unwrap_or_else(|| self.active.paused());
			prepared.simulation.set_paused(paused);
		}
		prepared.simulation.clear_input();
		if let Some((progress, identity)) = prepared.new_run {
			self.progress = progress;
			self.identity = identity;
			self.region_archive.clear();
		} else {
			// The new simulation already owns its restored copy. Release its
			// archived copy only when the replacement is accepted.
			self.region_archive.remove(&to);
			if let Some(archived) = archived {
				self.region_archive.insert(from, archived);
			}
		}

		self.active = prepared.simulation;
		self.scene_generation = next_generation;
		self.pending_transition = None;
		self.failed_transition = None;
		engine_logger::info!(target: "engine_core::play", "Runtime scene committed: restarted={restarted}, generation={next_generation}");

		Ok(())
	}

	fn prepare_region_archive(
		&self,
		from: &SceneId,
		to: &SceneId,
	) -> Result<Option<ArchivedRegions>, String> {
		if self.project.regions_for(from).next().is_none() {
			return Ok(None);
		}
		let snapshot = self.active.capture_region_state()?;
		if snapshot.is_empty() {
			return Ok(None);
		}
		let bytes = snapshot.to_json()?.len();
		let other_worlds = self
			.region_archive
			.iter()
			.filter(|(scene, _)| *scene != to)
			.map(|(_, archived)| archived.bytes)
			.sum::<usize>();
		if other_worlds + bytes > MAX_ARCHIVED_REGION_BYTES {
			return Err("Scene change would exceed the run's region archive budget".into());
		}
		Ok(Some(ArchivedRegions { snapshot, bytes }))
	}

	fn preload_distance(&self, route: &SceneRoute, retain: bool) -> Option<f32> {
		if self.active.scene_id() != &route.from || self.validate_live_route(route).is_err() {
			return None;
		}
		match route.preload.as_ref()? {
			SceneRoutePreload::Approach {
				distance,
				release_distance,
			} => {
				let threshold = if retain { *release_distance } else { *distance };
				let measured = self.active.route_distance(&route.activate)?;
				(measured <= threshold).then_some(measured)
			}
			SceneRoutePreload::WhenSequenceStarts { instance } => {
				(self.active.active_sequence() == Some(instance)).then_some(0.0)
			}
		}
	}

	fn validate_live_route(&self, route: &SceneRoute) -> Result<(), String> {
		if self.active.scene_id() != &route.from {
			return Err("Scene route belongs to a different source scene".into());
		}
		if !self
			.active
			.route_condition_satisfied(route, self.progress.view())
		{
			return Err(format!(
				"Scene route {:?} is currently locked",
				route.id.as_str()
			));
		}
		Ok(())
	}

	fn validate_route_conditions(
		&self,
		simulation: &SimulationSession,
		progress: crate::game_progress::ProgressView<'_>,
	) -> Result<(), String> {
		for route in self
			.project
			.scene_routes
			.iter()
			.filter(|route| &route.from == simulation.scene_id())
		{
			simulation.validate_route_condition(route, progress)?;
		}
		Ok(())
	}

	fn begin_transition(
		&mut self,
		scene_id: SceneId,
		route_id: Option<SceneRouteId>,
	) -> Result<SceneTransitionAttempt, String> {
		if self.pending_transition.is_some() {
			return Err("Another scene transition is pending".into());
		}
		self.next_attempt_id = self
			.next_attempt_id
			.checked_add(1)
			.ok_or("Scene transition attempt counter exhausted")?;
		let previous_pause = route_id.as_ref().map(|_| self.active.paused());
		if previous_pause.is_some() {
			self.active.set_paused(true);
		}
		let attempt = SceneTransitionAttempt {
			id: self.next_attempt_id,
			owner: Arc::clone(&self.identity),
			source_generation: self.scene_generation,
			scene_id,
			route_id,
		};
		self.failed_transition = None;
		self.pending_transition = Some(PendingTransition {
			attempt: attempt.clone(),
			previous_pause,
		});
		Ok(attempt)
	}

	fn current_transition(
		&self,
		attempt: &SceneTransitionAttempt,
	) -> Result<&PendingTransition, String> {
		self.pending_transition
			.as_ref()
			.filter(|pending| pending.attempt.matches(attempt))
			.ok_or_else(|| "Scene transition attempt is no longer active".into())
	}

	fn clear_transition(&mut self, attempt: &SceneTransitionAttempt) -> Result<(), String> {
		if let Some(paused) = self.current_transition(attempt)?.previous_pause {
			self.active.set_paused(paused);
		}
		self.pending_transition = None;
		Ok(())
	}
}
