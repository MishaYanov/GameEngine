//! One simulation pipeline for editor Play, the derived player and headless runs.
use crate::camera_input::{CameraInputLatch, CameraIntent};
use crate::game_progress::{ProgressState, ProgressView};
use crate::scene_catalog::SceneId;
use crate::{
	EntityKey,
	collision::{CameraExclusions, CollisionStats, CollisionWorld, InteractionMatrix},
	environment_profile::{EnvironmentCueDelivery, RuntimeEnvironment},
	game_camera::{CameraStep, GameCameraController, OrbitRuntimeState, obstruction_query},
	particles::{ParticleBank, ParticleSample},
	project::{BehaviorSettings, ProjectData},
	rigid_body_scene::{self, BoundPhysics},
	scene_data::{EntityData, SceneData},
	simulation::FixedStepper,
	triggers::{TriggerEvent, TriggerTracker},
	world::{ChangeAccumulator, PreparedTerrainColliders, RuntimeWorld, WorldChange},
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::{collections::HashMap, sync::Arc};

mod animator_graphs;
mod camera_objects;
pub use camera_objects::HeldGripPreview;
mod conditional_input;
mod control_graph;
mod entry;
mod environment;
mod environment_clock;
pub use environment_clock::EnvironmentClock;
mod gameplay;
mod input;
mod materials;
mod navigation;
mod object_scripts;
mod playtest;
mod player_control;
mod possession;
mod scene_flow;
mod sequence;
mod world_regions;
pub use crate::projectile::{ProjectileHit, ProjectileHookStep};
pub use crate::world::RuntimeReparentMode;
pub use control_graph::ControlGraphResolver;
pub use materials::MaterialResolver;
pub use player_control::InputActionsResolver;
pub use possession::LocalInputScope;
pub(crate) use world_regions::RegionMovementGuard;
pub use world_regions::{PreparedRegionChange, WorldRegionState};

pub use gameplay::{
	ActionWriter, ConfiguredBehaviorFactory, GameModule, GameModuleFactory, GameModuleResolver,
	GameplayContext, GameplayStatus, ModuleSettingReferences, PreparedModuleConfig,
	SimulationAction, resolve_default_gameplay,
};
pub use input::{InputFrame, MovementTarget};
pub use object_scripts::{
	ObjectScript, ObjectScriptAction, ObjectScriptCommands, ObjectScriptContext,
	ObjectScriptRegistration, ObjectScriptTrigger, ProjectScriptBinding, ProjectScriptRegistration,
	RuntimeSpawnResources,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommittedInputAction {
	pub id: String,
	pub tick: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TickOutcome {
	pub tick: u64,
	pub steps: u32,
	/// Accepted fixed steps retained across a runtime asset-preparation boundary.
	/// Fulfill/reject pending spawns, then call tick(0.0) before new elapsed time.
	#[serde(default)]
	pub pending_steps: u32,
	/// A committed particle frame needs presentation without a scene document change.
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	pub particles_changed: bool,
	/// Instance values changed without modifying the authored document or transforms.
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	pub materials_changed: bool,
	/// Presentation values changed on a committed fixed step.
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	pub environment_changed: bool,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub environment_cues: Vec<EnvironmentCueDelivery>,
	/// Subtitle presentation also changes when a subtitle expires mid-sequence.
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	pub sequence_subtitle_changed: bool,
	#[serde(skip)]
	pub playtest_observations: Vec<crate::playtest_trace::PlaytestObservation>,
	pub dropped_seconds: f64,
	pub changes: WorldChange,
	#[serde(default)]
	pub progress_changed: bool,
	/// Committed orbit diagnostics or pending input changed independently of the rendered pose.
	#[serde(default)]
	pub camera_status_changed: bool,
	#[serde(default)]
	pub progress_revision: u64,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub requested_scene: Option<SceneId>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub requested_route: Option<crate::project::SceneRouteId>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub sequence_events: Vec<crate::sequence::SequenceEvent>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub trigger_events: Vec<TriggerEvent>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub accepted_action_presses: Vec<CommittedInputAction>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub audio_onsets: Vec<crate::scene_audio::CommittedAudioOnset>,
	/// Local input ownership changed during an accepted fixed step.
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	pub possession_changed: bool,
}
pub struct SimulationSession {
	animations: crate::animation::AnimationBank,
	animation_bindings: crate::animation::PreparedAnimationBindings,
	animation_resolver: Option<crate::animation::AnimationResolver>,
	animator_resolver: Option<crate::animation::AnimatorResolver>,
	characters: crate::character_controller::CharacterRuntime,
	footsteps: crate::scene_audio::Footsteps,
	navigation_followers: Option<navigation::NavigationFollowers>,
	lifecycle: crate::runtime_lifecycle::RuntimeLifecycle,
	object_scripts: object_scripts::ObjectScripts,
	particles: ParticleBank,
	materials: materials::MaterialState,
	environment: Option<RuntimeEnvironment>,
	// Retain the authored selection while its light is switched off during Play.
	local_shadow_light: Option<EntityKey>,
	environment_clock: EnvironmentClock,
	environment_cues: environment::EnvironmentCueHistory,
	playtest_sampler: Option<playtest::PlaytestSampler>,
	project: Arc<ProjectData>,
	world: RuntimeWorld,
	regions: world_regions::WorldRegions,
	collisions: CollisionWorld,
	rigid_bodies: Option<BoundPhysics>,
	clock: FixedStepper,
	module: Box<dyn GameModule>,
	pub(crate) entry_progress_revision: Option<u64>,
	inputs: InputFrame,
	possession: possession::LocalPossession,
	pending_possession: Option<possession::PossessionChange>,
	paused: bool,
	presentation_clock_required: bool,
	tick: u64,
	actions: Vec<SimulationAction>,
	scene_id: SceneId,
	controlled_targets: Vec<EntityKey>,
	controlled_target_set: HashSet<EntityKey>,
	triggers: TriggerTracker,
	sequences: sequence::SequenceDirector,
	camera: GameCameraController,
	camera_objects: camera_objects::CameraObjects,
	input_action_map: Option<crate::input::InputActionMap>,
	conditional_input: Option<conditional_input::ConditionalInputs>,
	control_graph: Option<crate::input::CompiledControlGraph>,
	control_graph_ready: bool,
	control_graph_step: Option<control_graph::CommittedControlStep>,
	visibility_capabilities: Option<HashSet<EntityKey>>,
	camera_input: CameraInputLatch,
	camera_exclusions: Option<CameraExclusions>,
}
impl Drop for SimulationSession {
	fn drop(&mut self) {
		self.object_scripts.stop();
	}
}

impl SimulationSession {
	pub const MAX_ACTIONS_PER_TICK: usize = ActionWriter::MAX_ACTIONS;
	pub const MAX_MATRIX_UPDATES_PER_TICK: u64 = 1_000_000;
	const MAX_STRUCTURAL_WORK_PER_TICK: usize = 1_000_000;
	pub const MAX_COLLISION_CANDIDATES_PER_TICK: usize = 1_000_000;

	pub fn new(project: ProjectData, document: Arc<SceneData>) -> Result<Self, String> {
		let factory = resolve_default_gameplay(&project)?;
		Self::with_factory(project, document, factory.as_ref())
	}

	pub fn with_factory(
		project: ProjectData,
		document: Arc<SceneData>,
		factory: &dyn GameModuleFactory,
	) -> Result<Self, String> {
		let scene_id = project.startup_scene_id.clone();
		Self::with_factory_for_scene(project, scene_id, document, factory)
	}

	pub fn with_factory_for_scene(
		project: ProjectData,
		scene_id: SceneId,
		document: Arc<SceneData>,
		factory: &dyn GameModuleFactory,
	) -> Result<Self, String> {
		Self::with_shared_project_for_scene(Arc::new(project), scene_id, document, factory)
	}

	pub(crate) fn with_shared_project_for_scene(
		project: Arc<ProjectData>,
		scene_id: SceneId,
		document: Arc<SceneData>,
		factory: &dyn GameModuleFactory,
	) -> Result<Self, String> {
		Self::with_shared_project_for_scene_and_terrain(
			project,
			scene_id,
			document,
			factory,
			PreparedTerrainColliders::default(),
			None,
		)
	}

	pub fn with_factory_for_scene_and_terrain(
		project: ProjectData,
		scene_id: SceneId,
		document: Arc<SceneData>,
		factory: &dyn GameModuleFactory,
		terrain: PreparedTerrainColliders,
	) -> Result<Self, String> {
		Self::with_shared_project_for_scene_and_terrain(
			Arc::new(project),
			scene_id,
			document,
			factory,
			terrain,
			None,
		)
	}

	pub(crate) fn with_shared_project_for_scene_and_terrain(
		project: Arc<ProjectData>,
		scene_id: SceneId,
		document: Arc<SceneData>,
		factory: &dyn GameModuleFactory,
		terrain: PreparedTerrainColliders,
		progress: Option<ProgressView<'_>>,
	) -> Result<Self, String> {
		let mut behaviors = project.resolved_behaviors_for(&scene_id)?;
		document.validate()?;
		if let Some(navigation) = &document.navigation {
			navigation.validate_follower_objects(&document)?;
		}
		let mut runtime_document = if crate::linked_prefab::needs_runtime_projection(&document) {
			Arc::new(crate::linked_prefab::resolve_scene(&document))
		} else {
			document
		};
		if runtime_document
			.entities
			.iter()
			.any(|entity| !entity.active)
		{
			Arc::make_mut(&mut runtime_document).project_runtime_activation();
		}
		let matrix = InteractionMatrix::compile(project.physics_layers.as_ref())?;
		player_control::validate_machine_actions(&runtime_document, &project, &scene_id, None, None, None)?;
		if project.physics_layers.is_some() {
			crate::project::validate_required_physics_contacts(&runtime_document, &matrix)?;
		}
		project
			.sequences
			.validate_scene(&scene_id, &runtime_document)?;
		project
			.environment
			.validate_scene(&scene_id, &runtime_document)?;
		let environment = project
			.environment_profile_for(&scene_id)
			.map(|profile| {
				RuntimeEnvironment::evaluate(&project, &scene_id, profile.start_phase_ticks)
					.ok_or("Invalid active environment profile")
			})
			.transpose()?;
		let mut world = RuntimeWorld::with_prepared_terrain(runtime_document, terrain)?;
		behaviors.retain(|behavior| {
			world
				.entity_index(&behavior.entity)
				.is_none_or(|index| world.data().entities[index].active)
		});
		let characters = crate::character_controller::CharacterRuntime::new(&world, &project)?;
		let lifecycle = crate::runtime_lifecycle::RuntimeLifecycle::new(&world);
		let possession = possession::LocalPossession::new(&world, &lifecycle);
		let mut controlled_targets = Vec::new();
		let mut seen = HashSet::new();

		for (index, behavior) in behaviors.iter().enumerate() {
			if matches!(&behavior.settings, BehaviorSettings::AcceptAction { .. }) {
				if !possession
					.owner
					.as_ref()
					.is_some_and(|owner| owner.key == behavior.entity)
				{
					return Err(
						"Accept Action behavior must target the local Player Controller".into(),
					);
				}
			} else if characters.contains(&behavior.entity) {
				return Err(
					"Character controller owns its body's motion; remove configured movement/spin"
						.into(),
				);
			}
			if world.entity_index(&behavior.entity).is_none() {
				return Err(format!(
					"Behavior {index} targets missing entity {:?}",
					behavior.entity.as_str()
				));
			}
			if matches!(&behavior.settings, BehaviorSettings::ControlledMove { .. })
				&& seen.insert(behavior.entity.clone())
			{
				controlled_targets.push(behavior.entity.clone());
			}
		}
		let module = factory.create_prepared(PreparedModuleConfig {
			project: &project,
			scene_id: &scene_id,
			document: world.data(),
			behaviors,
		})?;
		let local_shadow_light = world
			.data()
			.environment
			.lighting
			.as_ref()
			.and_then(|lighting| lighting.local_shadow_light.clone());
		let mut entry_progress_revision = None;
		if let Some(progress) = progress
			&& let Some((actor, marker)) = module.arrival(progress)?
		{
			entry::place_character(&mut world, &characters, &actor, &marker)?;
			entry_progress_revision = Some(progress.revision());
		}
		if let Some(progress) = progress
			&& let Some(actions) = module.prepare_entry(&world, progress)?
		{
			entry::apply(
				&mut world,
				actions,
				&characters,
				local_shadow_light.as_ref(),
				environment
					.as_ref()
					.and_then(|profile| profile.sun.as_ref()),
			)?;
			entry_progress_revision = Some(progress.revision());
		}
		let rigid_bodies = rigid_body_scene::find_scene(&project, &scene_id)
			.map(|settings| rigid_body_scene::prepare(settings, world.data(), matrix))
			.transpose()?;
		let mut collisions = CollisionWorld::with_matrix(&world, matrix)?;
		let clock = FixedStepper::new(project.fixed_hz, project.max_catchup_steps)?;
		let triggers = TriggerTracker::new(&world);
		let object_scripts = object_scripts::ObjectScripts::prepare(
			&world,
			&lifecycle,
			factory.object_scripts(),
			&factory.project_script_bindings()?,
		)?;
		let mut camera_exclusions = None;
		let mut preparation_budget = Self::MAX_COLLISION_CANDIDATES_PER_TICK;
		let camera = GameCameraController::new_with_lifecycle(
			&world,
			&lifecycle,
			obstruction_query(
				&world,
				&lifecycle,
				&collisions,
				&mut camera_exclusions,
				&mut preparation_budget,
			),
		)?;
		let camera_input = CameraInputLatch::default();
		let camera_objects = camera_objects::CameraObjects::new(&world, &lifecycle);
		camera_objects.place_first_person_children(&camera, &mut world, &mut collisions, None)?;
		let control_graph_ready = control_graph::first_configured_actor(world.data()).is_none();
		let particles = ParticleBank::new(&world);
		let navigation_followers = navigation::NavigationFollowers::new(world.data().navigation.as_ref());

		Ok(Self {
			animations: Default::default(),
			animation_bindings: Default::default(),
			animation_resolver: None,
			animator_resolver: None,
			characters,
			footsteps: crate::scene_audio::Footsteps::new(&world)?,
			navigation_followers,
			lifecycle,
			object_scripts,
			particles,
			materials: Default::default(),
			environment,
			local_shadow_light,
			environment_clock: EnvironmentClock::default(),
			environment_cues: Default::default(),
			playtest_sampler: None,
			project,
			world,
			regions: Default::default(),
			collisions,
			rigid_bodies,
			clock,
			module,
			entry_progress_revision,
			inputs: InputFrame {
				local_player: possession.owner.clone(),
				possession_managed: possession.managed,
				..InputFrame::default()
			},
			possession,
			pending_possession: None,
			paused: false,
			presentation_clock_required: false,
			tick: 0,
			actions: Vec::new(),
			scene_id,
			controlled_targets,
			controlled_target_set: seen,
			triggers,
			sequences: sequence::SequenceDirector::default(),
			camera,
			camera_objects,
			input_action_map: None,
			conditional_input: None,
			control_graph: None,
			control_graph_ready,
			control_graph_step: None,
			visibility_capabilities: None,
			camera_input,
			camera_exclusions,
		})
	}
	pub fn project(&self) -> &ProjectData {
		&self.project
	}
	pub fn scene_id(&self) -> &SceneId {
		&self.scene_id
	}
	pub fn controlled_targets(&self) -> &[EntityKey] {
		&self.controlled_targets
	}
	pub fn world(&self) -> &RuntimeWorld {
		&self.world
	}
	/// Sparse, immutable per-instance values from the last committed fixed step.
	pub fn materials(&self) -> &Arc<crate::material::MaterialSnapshot> {
		self.materials.snapshot()
	}
	pub fn rigid_body_state(&self, entity: &EntityKey) -> Option<crate::dynamic_physics::RigidBodyState> {
		self.rigid_bodies.as_ref()?.state(entity)
	}

	pub fn find_navigation_path(
		&self,
		start: [f32; 3],
		destination: [f32; 3],
		agent: crate::npc_navigation::NavigationAgent,
	) -> Result<Option<crate::npc_navigation::NavigationPath>, String> {
		navigation::find_path(&self.world, start, destination, agent)
	}

	pub fn navigation_debug(
		&self,
		agent: crate::npc_navigation::NavigationAgent,
	) -> Result<crate::npc_navigation::NavigationDebug, String> {
		navigation::debug(&self.world, agent)
	}

	pub fn navigation_follower_status(&self, actor: &EntityKey) -> Option<crate::npc_navigation::NavigationFollowerStatus> {
		self.navigation_followers.as_ref()?.status(self.world.data().navigation.as_ref()?, actor)
	}

	pub(crate) fn audio_occlusion(&self, emitter: &EntityKey, listener: [f32; 3]) -> Option<bool> {
		self.collisions.audio_occluded(
			&self.world,
			emitter,
			[
				self.local_player().map(|handle| &handle.key),
				self.active_camera_object().map(|handle| &handle.key),
			],
			listener,
		)
	}
	pub(crate) fn event_occlusion(&self, position: [f32; 3], listener: [f32; 3]) -> Option<bool> {
		self.collisions.solid_segment_occluded(
			position,
			listener,
			[
				self.local_player().map(|handle| &handle.key),
				self.active_camera_object().map(|handle| &handle.key),
				None,
			],
		)
	}
	/// Samples only particles from the committed runtime step.
	pub fn particles(&self) -> impl Iterator<Item = ParticleSample> + '_ {
		self.particles.samples(self.project.fixed_hz)
	}

	pub(crate) fn presentation_camera(&self, progress: crate::game_progress::ProgressView<'_>) -> crate::Camera {
		self.module.presentation_camera(self.camera(), progress)
	}
	pub fn camera(&self) -> &crate::Camera {
		self.camera.camera()
	}
	pub fn first_person_state(&self) -> Option<&crate::game_camera::FirstPersonRuntimeState> { self.camera.first_person_state() }
	pub fn accepts_camera_look(&self) -> bool {
		self.first_person_state().is_some_and(|rig| !rig.target_lost) || self.orbit_state().is_some_and(|rig| !rig.target_lost)
	}
	pub fn orbit_state(&self) -> Option<&OrbitRuntimeState> {
		self.camera.orbit_state()
	}

	pub fn camera_replay_state(
		&self,
	) -> Result<crate::camera_replay::CameraReplayProjection, String> {
		crate::camera_replay::CameraReplayProjection::from_committed(
			self.camera(),
			self.orbit_state(),
			self.first_person_state(),
			self.camera.is_following(),
			self.pending_camera_input(),
			self.lifecycle.world_id(),
		)
	}

	pub fn set_visibility_capabilities(
		&mut self,
		available: HashSet<EntityKey>,
	) -> Result<(), String> {
		if available
			.iter()
			.any(|key| self.world.entity_index(key).is_none())
		{
			return Err("Visibility capability references a missing runtime entity".into());
		}
		self.visibility_capabilities = Some(available);
		Ok(())
	}
	pub fn has_visibility_capabilities(&self) -> bool {
		self.visibility_capabilities.is_some()
	}
	pub fn document(&self) -> Arc<SceneData> {
		self.world.document()
	}
	pub fn paused(&self) -> bool {
		self.paused
	}
	pub(crate) fn presentation_clock_required(&self) -> bool {
		self.presentation_clock_required
	}

	/// Keep advancing fixed time while a native presentation needs it.
	pub fn require_presentation_clock(&mut self, required: bool) {
		self.presentation_clock_required = required;
	}
	pub fn environment_clock(&self) -> EnvironmentClock {
		self.environment_clock
	}
	pub(crate) fn module_tools<T: 'static>(&self) -> Option<&T> {
		self.module.authoring_tools()?.downcast_ref()
	}

	pub fn tick_index(&self) -> u64 {
		self.tick
	}
	/// Native replay evidence excludes random world IDs and opaque module-owned
	/// state. The visible world and project remain separate host hash inputs.
	pub fn native_replay_state(&self) -> serde_json::Value {
		let mut state = serde_json::json!({"schema_version":1,"lifecycle":self.lifecycle.replay_state(),"characters":self.characters.replay_state(),"animations":self.animations.replay_state()});
		if self.environment_clock.scale_milli() != 1000 || self.environment_clock.ticks() != self.tick {
			state["environment_clock"] = serde_json::json!(self.environment_clock);
		}
		if let Some(materials) = self.materials.replay_state() {
			state["materials"] = materials;
		}
		if let Some(distance) = self.footsteps.replay_state() {
			state["footstep_distance"] = serde_json::json!(distance);
		}
		if self.possession.generation > 0 {
			state["local_possession"] = self.possession.replay_state(self.inputs.awaiting_neutral);
		}
		if self.animations.has_animators() {
			state["animators"] = serde_json::Value::Array(self.animations.animator_inspection().into_iter().map(|entry| {
				serde_json::json!({"key":entry.entity.key,"component":entry.component_id,"state":entry.state_id,"ticks":entry.state_ticks,
					"transition":entry.transition,"blend_age":entry.blend_age,"blend_ticks":entry.blend_ticks})
			}).collect());
		}
		if !self.project.sequences.is_empty() {
			state["sequences"] = self.sequences.replay_state();
		}
		if !self.project.environment.is_empty() {
			state["environment"] = self.environment_cues.replay_state(self.environment());
		}
		if let Some(followers) = &self.navigation_followers {
			state["navigation_followers"] = followers.replay_state();
		}
		state
	}
	pub fn needs_tick(&self) -> bool {
		!self.paused
			&& (self.presentation_clock_required
				|| self.playtest_sampler.is_some()
				|| self.environment.is_some()
				|| self.particles.needs_tick()
				|| self.materials.needs_tick()
				|| self.animations.needs_tick()
				|| self.characters.needs_tick()
				|| self.rigid_bodies.as_ref().is_some_and(BoundPhysics::needs_tick)
				|| self.lifecycle.needs_tick()
				|| self.object_scripts.needs_tick(&self.inputs)
				|| crate::native_behavior_runtime::needs_tick(&self.world)
				|| self.triggers.sample_needed
			|| self.sequences.needs_tick()
				|| !self.inputs.action_presses.is_empty()
				|| self
					.conditional_input
					.as_ref()
					.is_some_and(|input| input.has_pending())
				|| self.inputs.controller_movement != [0.0; 2]
				|| self.inputs.controller_look != [0.0; 2]
				|| self.inputs.control_sample.needs_tick()
				|| self.camera_input.has_pending()
				|| self.camera_objects.needs_tick()
				|| self.camera.needs_tick(&self.world)
				|| self.pending_possession.is_some()
				|| self.module.needs_tick(&self.inputs))
	}
	pub(crate) fn gameplay_status(
		&self,
		progress: ProgressView<'_>,
		profile_override: Option<&crate::input::InputProfile>,
	) -> Option<GameplayStatus> {
		self.module
			.status_with_input(
				&self.world,
				&self.collisions,
				progress,
				self.effective_input_map(),
				profile_override,
			)
			.filter(GameplayStatus::is_valid)
	}

	pub(crate) fn needs_tick_with_progress(&self, progress: ProgressView<'_>) -> bool {
		!self.paused
			&& (self.presentation_clock_required
				|| self.playtest_sampler.is_some()
				|| self.environment.is_some()
				|| self.particles.needs_tick()
				|| self.materials.needs_tick()
				|| self.animations.needs_tick()
				|| self.characters.needs_tick()
				|| self.rigid_bodies.as_ref().is_some_and(BoundPhysics::needs_tick)
				|| self.lifecycle.needs_tick()
				|| self.object_scripts.needs_tick(&self.inputs)
				|| crate::native_behavior_runtime::needs_tick(&self.world)
				|| self.triggers.sample_needed
			|| self.sequences.needs_tick()
				|| !self.inputs.action_presses.is_empty()
				|| self
					.conditional_input
					.as_ref()
					.is_some_and(|input| input.has_pending())
				|| self.inputs.controller_movement != [0.0; 2]
				|| self.inputs.controller_look != [0.0; 2]
				|| self.inputs.control_sample.needs_tick()
				|| self.camera_input.has_pending()
				|| self.camera_objects.needs_tick()
				|| self.camera.needs_tick(&self.world)
				|| self.pending_possession.is_some()
				|| self
					.module
					.needs_tick_with_progress(&self.world, &self.inputs, progress))
	}
	pub fn collision_stats(&self) -> CollisionStats {
		self.collisions.stats()
	}
	pub fn animations(&self) -> &crate::animation::AnimationBank {
		&self.animations
	}
	pub fn install_animation_bindings(
		&mut self,
		bindings: crate::animation::PreparedAnimationBindings,
	) -> Result<(), String> {
		if self.animations.has_region_loops() {
			return Err(
				"Retire streamed animation loops before replacing the world animation bindings".into(),
			);
		}
		let handles = self
			.world
			.data()
			.entities
			.iter()
			.filter_map(|e| self.lifecycle.handle(&e.key).map(|h| (e.key.clone(), h)))
			.collect();
		let bank = crate::animation::AnimationBank::new(&self.world, &bindings, &handles)?;
		self.animations = bank;
		self.animation_bindings = bindings;
		Ok(())
	}
	pub fn set_animation_resolver(
		&mut self,
		resolver: crate::animation::AnimationResolver,
	) -> Result<(), String> {
		let bindings = resolver(self.world.data())?;
		self.install_animation_bindings(bindings)?;
		self.animation_resolver = Some(resolver);
		Ok(())
	}
	pub fn require_animation_ready(&self) -> Result<(), String> {
		if self
			.world
			.data()
			.entities
			.iter()
			.any(|e| e.animation.is_some() && !self.animation_bindings.contains_key(&e.key))
		{
			return Err("Prepare animation assets before starting this scene".into());
		}
		Ok(())
	}
	pub fn has_runtime_instances(&self) -> bool {
		self.lifecycle.has_instances()
	}
	pub fn runtime_handle(
		&self,
		key: &EntityKey,
	) -> Option<crate::runtime_lifecycle::RuntimeEntityHandle> {
		self.lifecycle.handle(key)
	}
	/// Resolve a scene binding to a handle for its current live object.
	pub fn runtime_handle_by_binding(
		&self,
		name: &str,
	) -> Option<crate::runtime_lifecycle::RuntimeEntityHandle> {
		self.runtime_handle(self.world.binding_key(name)?)
	}
	pub fn pending_runtime_spawns(&self) -> Vec<crate::runtime_lifecycle::RuntimeSpawnRequest> {
		self.lifecycle.requests()
	}
	pub(crate) fn ui_motion(
		&self,
		key: &EntityKey,
		field: crate::ui_document::UiField,
	) -> Option<crate::ui_document::UiValue> {
		use crate::ui_document::{UiField, UiValue};
		let state = self.characters.state(key)?;
		let grounded = state.committed_grounded()?;
		match field {
			UiField::Grounded => Some(UiValue::Boolean(grounded)),
			UiField::Speed => Some(UiValue::Number(
				state.motion(self.lifecycle.handle(key)?).planar_speed,
			)),
			UiField::Health | UiField::Value => None,
		}
	}
	pub(crate) fn local_player_grounded(&self) -> Option<bool> {
		let local = self.local_player()?;
		self.characters.state(&local.key)?.committed_grounded()
	}

	pub fn character_motion(&self) -> Vec<crate::character_controller::CommittedMotion> {
		self.committed_motion().collect()
	}

	pub(crate) fn collider_bounds(&self, key: &EntityKey) -> Option<crate::bounds::Bounds3> {
		self.collisions.cached_bounds(key)
	}

	pub(crate) fn committed_motion(&self) -> impl Iterator<Item = crate::character_controller::CommittedMotion> + '_ {
		self.characters
			.keys()
			.filter_map(|key| {
				Some(
					self.characters
						.state(key)?
						.motion(self.lifecycle.handle(key)?),
				)
			})
	}
	pub fn set_character_input(
		&mut self,
		key: &EntityKey,
		movement_xz: [f32; 2],
		jump_held: bool,
	) -> Result<(), String> {
		if self.paused {
			return Ok(());
		}
		self.characters.set_input(key, movement_xz, jump_held)
	}
	/// Hold or release the stance request. Releasing under a ceiling waits for clearance.
	pub fn set_character_crouch(&mut self, key: &EntityKey, held: bool) -> Result<(), String> {
		if self.paused {
			return Ok(());
		}
		self.world
			.entity_index(key)
			.and_then(|index| self.world.data().entities[index].character_controller.as_ref())
			.and_then(|controller| controller.settings.crouch.as_ref())
			.ok_or("Character has no crouch configuration")?;
		self.characters.set_crouch(key, held)
	}
	pub fn reject_runtime_spawn(&mut self, id: u64, error: &str) {
		self.lifecycle.reject_request(id, error);
	}
	pub fn prepare_runtime_spawn(
		&self,
		prefab: &crate::editor::PrefabData,
		fingerprint: &str,
		position: [f32; 3],
		request: Option<u64>,
	) -> Result<crate::runtime_lifecycle::PreparedRuntimeSpawn, String> {
		self.lifecycle
			.prepare(&self.world, prefab, fingerprint, position, request)
	}
	pub fn runtime_spawn_document(
		&self,
		prepared: &crate::runtime_lifecycle::PreparedRuntimeSpawn,
	) -> Result<SceneData, String> {
		let mut document = self.lifecycle.candidate(&self.world, prepared)?;
		if prepared.entities.iter().any(|entity| !entity.active) {
			document.project_runtime_activation();
		}
		player_control::validate_machine_actions(
			&document, &self.project, &self.scene_id,
			self.input_action_map.as_ref(), self.conditional_input.as_ref(),
			self.control_graph.as_ref(),
		)?;
		Ok(document)
	}
	pub fn commit_runtime_spawn(
		&mut self,
		mut prepared: crate::runtime_lifecycle::PreparedRuntimeSpawn,
	) -> Result<WorldChange, String> {
		if self.paused {
			return Err("Resume Play before admitting runtime entities".into());
		}
		let data = self.runtime_spawn_document(&prepared)?;
		if prepared.entities.iter().any(|entity| !entity.active) {
			let first = data.entities.len() - prepared.entities.len();
			prepared.entities.clone_from_slice(&data.entities[first..]);
		}
		if self.project.physics_layers.is_some() {
			crate::project::validate_required_physics_contacts(&data, &self.collisions.matrix())?;
		}
		if self.visibility_capabilities.is_some()
			&& prepared.entities.iter().any(|entity| {
				entity.renderable
					&& prepared
						.visible
						.as_ref()
						.is_none_or(|available| !available.contains(&entity.key))
			}) {
			return Err("Prepare native render resources before admitting runtime entities".into());
		}
		let world = RuntimeWorld::with_prepared_terrain(
			Arc::new(data),
			self.world.prepared_terrain_colliders().clone(),
		)?;
		let collisions = CollisionWorld::with_matrix(&world, self.collisions.matrix())?;
		let mut characters = self.characters.clone();
		characters.reconcile(&world, &self.project)?;
		let footsteps = if prepared.entities.iter().any(|entity| entity.audio_source.is_some()) {
			Some(self.footsteps.refreshed(&world)?)
		} else {
			None
		};
		let mut lifecycle = self.lifecycle.clone();
		lifecycle.admit(&prepared, self.tick)?;
		let mut object_scripts = self.object_scripts.clone();
		object_scripts.admit(&world, &lifecycle, &prepared.entities)?;
		// A new collider can occupy the existing arm even while the target rests.
		// Prepare the pose with the spawn. Keep elapsed time and pending input untouched.
		let mut camera = self.camera.clone();
		let mut camera_exclusions = None;
		if camera.orbit_state().is_some() {
			let mut preparation_budget = Self::MAX_COLLISION_CANDIDATES_PER_TICK;
			camera.step(
				&world,
				&lifecycle,
				CameraStep {
					elapsed: 0.0,
					intent: CameraIntent::default(),
					tick: self.tick,
					grounded: false,
				},
				obstruction_query(
					&world,
					&lifecycle,
					&collisions,
					&mut camera_exclusions,
					&mut preparation_budget,
				),
			)?;
		}
		let mut animation_bindings = self.animation_bindings.clone();
		let mut missing = world.data().clone();
		missing
			.entities
			.retain(|e| e.animation.is_some() && !animation_bindings.contains_key(&e.key));
		if !missing.entities.is_empty() {
			let resolver = self
				.animation_resolver
				.as_ref()
				.ok_or("Runtime animation assets have no resolver")?;
			animation_bindings.extend(resolver(&missing)?);
		}
		animation_bindings.retain(|k, _| world.entity_index(k).is_some());
		let handles = world
			.data()
			.entities
			.iter()
			.filter_map(|e| lifecycle.handle(&e.key).map(|h| (e.key.clone(), h)))
			.collect();
		let mut animations =
			crate::animation::AnimationBank::new(&world, &animation_bindings, &handles)?;
		if let Some(resolver) = &self.animator_resolver {
			let bindings = resolver(&self.project, &self.scene_id, world.data())?;
			animations.install_animators(&world, &bindings, &handles, self.project.fixed_hz)?;
		} else if prepared.entities.iter().any(|entity| {
			entity
				.animator
				.as_ref()
				.is_some_and(|component| component.enabled)
		}) {
			return Err("Runtime spawned Animator requires a prepared graph".into());
		}
		animations.preserve_existing(&self.animations);
		// A prefab can introduce a material absent from the scene at startup.
		// Resolve against the candidate world before publishing any spawn state.
		let mut bindings = prepared.entities.iter()
			.filter_map(|entity| entity.material.as_ref()?.binding.as_ref())
			.peekable();
		let materials = if bindings.peek().is_some() {
			let resolve = self.materials.resolver.as_ref()
				.ok_or("Runtime material assets have no resolver")?;
			let library = resolve(world.data())?;
			for binding in bindings {
				library.get(&binding.asset_id)
					.ok_or("Spawned material definition is not prepared")?
					.resolve(binding)?;
			}
			Some(library)
		} else {
			None
		};
		let keys = prepared
			.entities
			.iter()
			.map(|entity| entity.key.clone())
			.collect();
		if let Some(available) = &mut self.visibility_capabilities {
			available.extend(prepared.visible.into_iter().flatten());
		}
		let camera_changed = camera_pose_changed(self.camera.camera(), camera.camera());
		self.camera = camera;
		self.camera_exclusions = camera_exclusions;
		self.world = world;
		if let Some(library) = materials {
			self.materials.library = library;
		}
		self.animations = animations;
		self.animation_bindings = animation_bindings;
		self.collisions = collisions;
		self.characters = characters;
		if let Some(footsteps) = footsteps {
			self.footsteps = footsteps;
		}
		self.lifecycle = lifecycle;
		self.object_scripts = object_scripts;
		self.particles.admit(&prepared.entities);
		self.triggers.structural_change(&self.world);
		Ok(WorldChange {
			changed_entities: keys,
			camera_changed,
			topology_changed: true,
			full_resync: true,
			..WorldChange::default()
		})
	}
	pub fn runtime_inspection(
		&self,
		play_session_id: &str,
		run_id: &str,
		offset: usize,
		limit: usize,
	) -> Result<crate::runtime_lifecycle::RuntimeInspectionDto, String> {
		if !(1..=128).contains(&limit) {
			return Err("Runtime inspection page size must be 1..=128".into());
		}
		Ok(crate::runtime_lifecycle::RuntimeInspectionDto {
			character_motion: self.character_motion(),
			animations: self.animations.inspection(self.paused),
			animators: self.animations.animator_inspection(),
			control_graph: self.control_graph_inspection(),
			play_session_id: play_session_id.into(),
			run_id: run_id.into(),
			scene_id: self.scene_id.clone(),
			tick: self.tick,
			topology_revision: self.lifecycle.topology_revision,
			local_player: self.local_player().cloned(),
			possession_generation: self.local_possession_generation(),
			total_entities: self.world.data().entities.len(),
			entities: self.lifecycle.entities(&self.world, offset, limit),
			timer_count: self.lifecycle.timer_count(),
			pending_spawns: self.lifecycle.request_count(),
			pending_events: self.lifecycle.events.len(),
			event_sequence: self.lifecycle.events.sequence(),
			machine_deadlines: self.lifecycle.machine_deadlines(),
			stale_events_discarded: self.lifecycle.stale_events_discarded,
			last_error: self
				.lifecycle
				.last_error
				.clone()
				.or_else(|| self.camera_object_diagnostic().map(str::to_owned)),
		})
	}
	pub fn tick(&mut self, elapsed: f64) -> Result<TickOutcome, String> {
		self.tick_with_progress(elapsed, &mut ProgressState::empty(), false)
	}

	pub(crate) fn tick_with_progress(
		&mut self,
		elapsed: f64,
		progress: &mut ProgressState,
		scene_request_pending: bool,
	) -> Result<TickOutcome, String> {
		if !elapsed.is_finite() || elapsed < 0.0 {
			return Err("Elapsed time must be finite and nonnegative".into());
		}
		self.require_animation_ready()?;
		self.require_animators_ready()?;
		self.require_control_graph_ready()?;
		let mut outcome = TickOutcome {
			tick: self.tick,
			progress_revision: progress.view().revision(),
			..TickOutcome::default()
		};
		if !self.needs_tick_with_progress(progress.view()) {
			self.clock.reset();
			return Ok(outcome);
		}
		let mut clock = self.clock.clone();
		let report = clock.advance(elapsed)?;
		if report.steps == 0 {
			self.clock = clock;
			outcome.dropped_seconds = report.dropped_seconds;
			return Ok(outcome);
		}
		if self.tick.checked_add(report.steps as u64).is_none() {
			return Err("Simulation tick counter is exhausted".into());
		}
		let mut before = HashMap::<EntityKey, EntityData>::new();
		let shadow_was_enabled = self.world.data().environment.lighting.as_ref()
			.is_some_and(|lighting| lighting.local_shadow_light.is_some());
		let mut structural_before: Option<Arc<SceneData>> = None;
		let mut structural_work = 0usize;
		let mut lifecycle = self.lifecycle.clone();
		let mut possession = self.possession.clone();
		let mut host_possession = self.pending_possession.take();
		let mut characters = self.characters.clone();
		let mut footsteps = self.footsteps.clone();
		let mut navigation_followers = self.navigation_followers.clone();
		let mut rigid_bodies = self.rigid_bodies.clone();
		let mut animations = self.animations.clone();
		let mut triggers = self.triggers.clone();
		let mut sequences = self.sequences.clone();
		let mut object_scripts = self.object_scripts.clone();
		// One step can update committed particles after validation. A catch-up
		// batch still stages each intermediate world pose for atomic rollback.
		let mut staged_particles = (report.steps > 1).then(|| self.particles.clone());
		let mut particles_changed = false;
		let mut material_instances = self.materials.stage();
		let mut retired_scripts = object_scripts::ObjectScripts::default();
		let input_layout = self
			.conditional_input
			.as_ref()
			.map(conditional_input::ConditionalInputs::selection);
		let mut camera = self.camera.clone();
		let mut camera_objects = self.camera_objects.clone();
		let mut camera_input = self.camera_input.clone();
		let mut camera_exclusions = self.camera_exclusions.clone();
		let mut trigger_events = Vec::new();
		let mut audio_onsets = Vec::new();
		let mut sequence_events = Vec::new();
		let mut playtest_observations = Vec::new();
		let mut environment_cues = Vec::new();
		let mut environment_clock = self.environment_clock;
		let mut environment_step = false;
		let mut environment_values = self
			.environment
			.as_ref()
			.map(|environment| (environment.phase_ticks, environment.values));
		let environment_source = self.environment.as_ref().map(|_| Arc::clone(&self.project));
		let environment_profile = environment_source
			.as_ref()
			.and_then(|project| project.environment_profile_for(&self.scene_id));
		let precipitation = environment_profile
			.and_then(|profile| profile.member(&self.scene_id))
			.and_then(|member| member.precipitation.as_ref());
		let mut accepted_action_presses = Vec::new();
		let mut control_graph_step = None;
		let mut trigger_event_bytes = 0usize;
		let mut changes = ChangeAccumulator::default();
		changes.merge(std::mem::take(&mut camera_objects.pending_changes));
		let mut actions_applied = 0;
		let mut gameplay_deliveries = 0usize;
		let mut steps = 0;
		let mut pending_steps = 0;
		let mut requested_scene = None;
		let mut requested_route = None;
		let mut requested_regions = None;
		let initial_matrix_updates = self.world.matrix_updates();
		let mut collision_candidates_remaining = Self::MAX_COLLISION_CANDIDATES_PER_TICK;
		let mut progress_transaction = progress.transaction();
		let mut view_attachments = Vec::new();
		let region_movement =
			RegionMovementGuard::new(&self.project, &self.scene_id, &self.regions);
		let result = (|| -> Result<(), String> {
			for _ in 0..report.steps {
				let mut requested_possession = host_possession.take();
				let event_start = trigger_events.len();
				if triggers.sample_needed {
					let contacts = self
						.collisions
						.query_sensor_overlaps_with_budget(&mut collision_candidates_remaining)?;
					triggers.sample(
						&self.world,
						&contacts,
						&self.scene_id,
						self.tick + u64::from(steps) + 1,
						&mut trigger_events,
						&mut trigger_event_bytes,
					)?;
				}
				let tick = self.tick + u64::from(steps) + 1;
				if let Some(sampler) = &self.playtest_sampler
					&& let Some(actor) = self.playtest_actor(&possession)
				{
					sampler.checkpoints(&trigger_events[event_start..], actor, &mut playtest_observations);
				}
				let sequence_was_active = sequences.needs_tick();
				let sequence_event_start = sequence_events.len();
				environment_step = environment_clock.advance()?;
				let pending_environment_cue = if environment_step && let Some(((phase, values), profile)) =
					environment_values.as_mut().zip(environment_profile)
				{
					*phase = profile.advance_from(*phase)?;
					*values = profile
						.evaluate(*phase)
						.ok_or("Invalid active environment profile")?;
					profile.cue_at(&self.scene_id, *phase).map(|cue| {
						environment::PendingCue::queue(
							cue, &mut sequences, &self.project.sequences, &self.scene_id,
						)
					})
				} else {
					None
				};
				self.actions.clear();
				sequences.step(
					sequence::SequenceStep {
						library: &self.project.sequences,
						scene: &self.scene_id,
						world: &self.world,
						lifecycle: &lifecycle,
						triggers: &trigger_events[event_start..],
						tick,
						fixed_hz: self.project.fixed_hz,
						skip_pressed: self.inputs.action_pressed(sequence::SKIP_ACTION),
					},
					&animations,
					&mut sequence_events,
					&mut audio_onsets,
					&mut ActionWriter {
						actions: &mut self.actions,
					},
				)?;
				if let Some(cue) = pending_environment_cue {
					environment_cues.push(cue.finish(tick, &sequence_events[sequence_event_start..]));
				}
				let sequence_gates_input = sequence_was_active
					|| sequences.needs_tick()
					|| sequence_events.len() != sequence_event_start;
				let mut camera_delta = camera_input.take_for_step();
				if self.begin_input_layout_step(&characters, &lifecycle)? {
					camera_delta.yaw_delta = 0.0;
					camera_delta.pitch_delta = 0.0;
				}
				let overlay = !sequence_gates_input && self.module.captures_controls(progress_transaction.view());
				let gate_controls = sequence_gates_input || overlay;
				let controls = if gate_controls
					|| self.inputs.possession_managed && self.inputs.local_player().is_none()
				{
					None
				} else {
					self.evaluate_control_graph(camera_delta)
				};
				let routed = if gate_controls {
					camera_delta = CameraIntent::default();
					Some(sequence::neutral_gameplay_input(&self.inputs))
				} else {
					controls
						.as_ref()
						.map(|(graph, _)| self.inputs.with_control_output(graph.intent))
				};
				let step_input = routed.as_ref().unwrap_or(&self.inputs);
				let mut gameplay_emissions = crate::state_machine_runtime::plan(
					&self.world,
					&mut lifecycle,
					tick,
					crate::state_machine_runtime::SensorSample {
						events: &trigger_events[event_start..],
						overlaps: triggers.view(),
						controls: (!gate_controls && !scene_request_pending).then_some(step_input),
					},
					&mut gameplay_deliveries,
					&mut audio_onsets,
					&mut ActionWriter {
						actions: &mut self.actions,
					},
				)?;
				crate::native_behavior_runtime::plan(
					&self.world,
					triggers.view(),
					&mut lifecycle,
					&mut ActionWriter {
						actions: &mut self.actions,
					},
				)?;
				for handle in lifecycle.due(self.tick + u64::from(steps) + 1) {
					if !self.actions.iter().any(|action| matches!(action, SimulationAction::Despawn { handle: existing } if existing == &handle)) {
						ActionWriter { actions: &mut self.actions }.push(SimulationAction::Despawn { handle })?;
					}
				}
				if let Some((route, _)) = &controls {
					camera_delta.yaw_delta = f64::from(route.intent.look.delta[0]);
					camera_delta.pitch_delta = f64::from(route.intent.look.delta[1]);
				}
				object_scripts.plan_tick(
					&self.world,
					&lifecycle,
					object_scripts::ObjectScriptTick {
						tick: self.tick + u64::from(steps) + 1,
						step_seconds: report.step_seconds,
						input: step_input,
						local_owner: step_input.local_player().map(|target| &target.key),
					},
					&mut ActionWriter {
						actions: &mut self.actions,
					},
				)?;
				let projectile_step = ProjectileHookStep {
					tick: self.tick + u64::from(steps) + 1,
					step_seconds: report.step_seconds,
				};
				crate::projectile::plan_launches(&self.world, &mut lifecycle, step_input)?;
				let projectile_hits = crate::projectile::plan_motion(
					&self.world,
					&self.collisions,
					&lifecycle,
					projectile_step,
					&mut collision_candidates_remaining,
					&mut ActionWriter {
						actions: &mut self.actions,
					},
				)?;
				for hit in projectile_hits {
					let mut output = ActionWriter {
						actions: &mut self.actions,
					};
					let impact = object_scripts.plan_hit(
						&self.world,
						&lifecycle,
						projectile_step,
						&hit.event,
						&mut output,
					)?;
					if let Some(settings) = impact.or_else(|| hit.impact.cloned()) {
						output.push(SimulationAction::EmitParticleBurst {
							position: hit.event.position,
							settings,
						})?;
					}
				}
				object_scripts.stage_triggers(&lifecycle, &trigger_events[event_start..])?;
				let look_rate = step_input.controller_look;
				let resident_regions = self.resident_regions();
				self.module.plan_with_progress(
					GameplayContext {
						world: &self.world,
						characters: &characters,
						collisions: &self.collisions,
						input: if overlay { &self.inputs } else { step_input },
						camera: &self.module.presentation_camera(camera.camera(), progress_transaction.view()),
						step_seconds: report.step_seconds,
						progress: progress_transaction.view(),
						triggers: &trigger_events[event_start..],
						resident_regions: &resident_regions,
						trigger_overlaps: triggers.view(),
						lifecycle: &lifecycle,
						rigid_bodies: rigid_bodies.as_ref(),
						primary_scene: &self.scene_id,
						regions: &self.regions,
					},
					&mut ActionWriter {
						actions: &mut self.actions,
					},
				)?;
				if overlay && !self.inputs.possession_managed {
					characters.clear_input();
				}
				player_control::apply_local_player(
					&self.world,
					&mut characters,
					step_input,
					camera.camera(),
					controls.as_ref().map(|(graph, _)| graph.intent.jump),
				)?;
				let route_input = (!scene_request_pending && !self.project.scene_routes.is_empty())
					.then(|| step_input.action_presses.clone());
				if !sequence_gates_input && !scene_request_pending && !step_input.action_presses.is_empty() {
					self.stage_region_controls(step_input, &mut requested_regions);
				}
				let owner = step_input.local_player().map(|target| &target.key);
				let mut acknowledged = HashSet::new();
				for action in &self.actions {
					if let SimulationAction::AcceptAction { actor, action } = action {
						if owner != Some(actor) || !step_input.action_pressed(action) {
							return Err("Gameplay action acknowledgement must match a pressed action of the local player".into());
						}
						acknowledged.insert(action.clone());
					}
				}
				// Later catch-up steps see held state only. A rejected tick
				// rolls back its actions and clears all input on pause.
				let mut step_actions = std::mem::take(&mut self.inputs.action_presses);
				self.inputs.control_sample.finish_step();
				self.inputs.pointer_delta = [0.; 2];
				if gate_controls {
					step_actions.clear();
				} else if controls.is_some() {
					step_actions = acknowledged;
				}
				let count = characters.keys().count();
				actions_applied += count;
				if actions_applied > Self::MAX_ACTIONS_PER_TICK {
					return Err("Character action budget exceeded".into());
				}
				let no_cosmetics = std::collections::BTreeMap::new();
				let cosmetics = controls
					.as_ref()
					.map_or(&no_cosmetics, |(graph, _)| &graph.presentation);
				let root_motion = if animations.has_root_motion() {
					let previous_motion = animation_motion(&characters, &lifecycle);
					let previous_jumps: HashSet<_> = characters
						.keys()
						.filter(|key| {
							characters
								.state(key)
								.is_some_and(|state| state.jumped_at_tick == Some(tick - 1))
						})
						.cloned()
						.collect();
					let local_player = self.inputs.local_player().map(|target| &target.key);
					let mut actions = step_actions.clone();
					if self.inputs.controller_owned {
						actions.remove("jump");
						if local_player.is_some_and(|key| previous_jumps.contains(key)) {
							actions.insert("jump".into());
						}
					}
					animations.prepare_root_motion(
						&crate::animation::AnimatorTick {
							motions: &previous_motion,
							jumped: &previous_jumps,
							local_player,
							accepted_actions: &actions,
							cosmetic: cosmetics,
							fixed_hz: self.project.fixed_hz,
							tick,
						},
						|key| sequences.owns_actor(key),
					)?
				} else {
					std::collections::BTreeMap::new()
				};
				if let Some(followers) = &mut navigation_followers {
					followers.step(navigation::NavigationFollowerStep {
						world: &self.world,
						tick,
						fixed_hz: self.project.fixed_hz,
						local_owner: possession.owner.as_ref().map(|handle| &handle.key),
						sequence_owns_actor: &|key| sequences.owns_actor(key),
					}, &mut characters)?;
				}
				let character_change = characters.step(
					&mut self.world,
					&mut self.collisions,
					crate::character_controller::CharacterStep {
						tick,
						seconds: report.step_seconds,
						root_motion: &root_motion,
						region_movement: &region_movement,
					},
					&mut collision_candidates_remaining,
					&mut before,
				)?;
				if controls.is_some()
					&& self
						.inputs
						.local_player()
						.and_then(|target| characters.state(&target.key))
						.is_some_and(|state| state.jumped_at_tick == Some(tick))
				{
					step_actions.insert("jump".into());
				}
				if self.inputs.controller_owned && !step_actions.is_empty() {
					let mut edges = step_actions.iter().cloned().collect::<Vec<_>>();
					edges.sort_unstable();
					accepted_action_presses.extend(
						edges
							.into_iter()
							.map(|id| CommittedInputAction { id, tick }),
					);
				}
				if !character_change.is_empty() {
					triggers.invalidate();
				}
				changes.merge(character_change);
				if self
					.world
					.matrix_updates()
					.saturating_sub(initial_matrix_updates)
					> Self::MAX_MATRIX_UPDATES_PER_TICK
				{
					return Err("Character matrix update budget exceeded".into());
				}
				// Execute structural actions in submitted order after ordinary actions; despawn last.
				self.actions.sort_by_key(|action| match action {
					SimulationAction::Despawn { .. } => 2,
					SimulationAction::Reparent { .. }
					| SimulationAction::SetParticleEmitterEnabled { .. } => 1,
					_ => 0,
				});
				let mut removed_handles = HashSet::new();
				let mut particle_bursts = Vec::new();
				for action in self.actions.drain(..) {
					let forbidden = match &action {
						SimulationAction::Move { entity, .. }
						| SimulationAction::Rotate { entity, .. }
						| SimulationAction::SetLocalPosition { entity, .. }
						| SimulationAction::SetLocalYaw { entity, .. }
						| SimulationAction::SetTransform { entity, .. } => characters.contains(entity),
						SimulationAction::SetCollisionEnabled { entity, enabled } => {
							characters.forbids_collider_change(&self.world, entity, *enabled)
						}
						_ => false,
					};
					if forbidden {
						return Err(
							"Character controller owns its body transform and collider".into()
						);
					}
					if actions_applied == Self::MAX_ACTIONS_PER_TICK {
						return Err("Simulation tick action budget exceeded".into());
					}
					if self
						.world
						.matrix_updates()
						.saturating_sub(initial_matrix_updates)
						>= Self::MAX_MATRIX_UPDATES_PER_TICK
					{
						return Err("Simulation tick matrix update budget exceeded".into());
					}
					// Count attempted actions too: blocked moves still perform
					// collision work and must not reset their allowance per step.
					actions_applied += 1;
					let action = match action {
						SimulationAction::Despawn { handle } => {
							if removed_handles.contains(&handle) {
								continue;
							}
							let keys = lifecycle.removal(&handle)?;
							object_scripts.plan_destroy(
								&self.world,
								&lifecycle,
								projectile_step,
								&keys,
							)?;
							structural_work =
								structural_work.saturating_add(self.world.data().entities.len());
							if structural_work > Self::MAX_STRUCTURAL_WORK_PER_TICK {
								return Err("Runtime structural work budget exceeded".into());
							}
							for key in &keys {
								if let Some(handle) = lifecycle.handle(key) {
									removed_handles.insert(handle);
								}
							}
							structural_before
								.get_or_insert_with(|| restore_entities(&self.world, &mut before));
							let change = self.world.remove_runtime_entities(&keys)?;
							if self
								.world
								.matrix_updates()
								.saturating_sub(initial_matrix_updates)
								> Self::MAX_MATRIX_UPDATES_PER_TICK
							{
								return Err("Runtime despawn matrix update budget exceeded".into());
							}
							self.collisions =
								CollisionWorld::with_matrix(&self.world, self.collisions.matrix())?;
							lifecycle.removed(&keys)?;
							material_instances.remove(&keys);
							object_scripts.prune(&lifecycle, &mut retired_scripts);
							characters.prune(&self.world);
							lifecycle.prune_states(&self.world);
							triggers.invalidate();
							changes.merge(change);
							continue;
						}
						SimulationAction::Reparent {
							target,
							parent,
							mode,
						} => {
							lifecycle.validate_reparent(&target, parent.as_ref())?;
							structural_work =
								structural_work.saturating_add(self.world.data().entities.len());
							if structural_work > Self::MAX_STRUCTURAL_WORK_PER_TICK {
								return Err("Runtime structural work budget exceeded".into());
							}
							let Some(next) = self.world.reparent_candidate(
								&target.key,
								parent.as_ref().map(|parent| &parent.key),
								mode,
							)?
							else {
								continue;
							};
							if next.matrix_updates().saturating_sub(initial_matrix_updates)
								> Self::MAX_MATRIX_UPDATES_PER_TICK
							{
								return Err("Runtime reparent matrix update budget exceeded".into());
							}
							characters.reconcile(&next, &self.project)?;
							let collisions =
								CollisionWorld::with_matrix(&next, self.collisions.matrix())?;
							lifecycle.advance_topology()?;
							structural_before
								.get_or_insert_with(|| restore_entities(&self.world, &mut before));
							let camera_changed = next.data().camera != self.world.data().camera;
							self.world = next;
							self.collisions = collisions;
							triggers.invalidate();
							changes.merge(WorldChange {
								topology_changed: true,
								full_resync: true,
								camera_changed,
								..WorldChange::default()
							});
							continue;
						}
						SimulationAction::SetEnvironmentScale { scale_milli } => {
							environment_clock.set_scale(scale_milli)?;
							continue;
						}
						SimulationAction::SetSurfaceHeight { target, height } => {
							lifecycle.validate_handle(&target)?;
							if rigid_bodies.as_ref().is_some_and(|physics| physics.state(&target.key).is_some()) {
								return Err("A bound rigid body cannot change its surface height".into());
							}
							let data = self.world.data();
							let nav_work = data.navigation.as_ref()
								.map_or(0, crate::surface_deformation::navigation_work);
							structural_work = structural_work
								.saturating_add(data.entities.len())
								.saturating_add(nav_work);
							if structural_work > Self::MAX_STRUCTURAL_WORK_PER_TICK {
								return Err("Runtime structural work budget exceeded".into());
							}
							structural_before
								.get_or_insert_with(|| restore_entities(&self.world, &mut before));
							let change = self.world.set_surface_height(&target.key, height)?;
							if self.world.matrix_updates().saturating_sub(initial_matrix_updates)
								> Self::MAX_MATRIX_UPDATES_PER_TICK
							{
								return Err("Surface height matrix update budget exceeded".into());
							}
							if !change.is_empty() {
								self.collisions.synchronize(&self.world, &change)?;
								if change.navigation_changed && let Some(followers) = &mut navigation_followers {
									followers.invalidate_routes(tick);
								}
								triggers.invalidate();
								changes.merge(change);
							}
							continue;
						}
						SimulationAction::SetMaterialFloat { target, parameter, value, duration_ticks } => {
							lifecycle.validate_handle(&target)?;
							let index = self.world.entity_index(&target.key)
								.ok_or("Runtime material target is missing")?;
							material_instances.set(
								&self.world.data().entities[index], &self.materials.library, target, parameter, value, duration_ticks, tick,
							)?;
							continue;
						}
						SimulationAction::ExcludeParticlesInBox {
							target,
							center,
							half_extents,
						} => {
							lifecycle.validate_handle(&target)?;
							let particles =
								staged_particles.get_or_insert_with(|| self.particles.clone());
							particles.exclude_in_box(&target.key, center, half_extents)?;
							continue;
						}
						SimulationAction::ApplyRigidBodyImpulse { target, impulse } => {
							lifecycle.validate_handle(&target)?;
							rigid_bodies.as_mut().ok_or("The active scene has no rigid bodies")?
								.apply_impulse(&target.key, impulse)?;
							continue;
						}
						SimulationAction::SetParticleEmitterEnabled {
							target,
							component_id,
							enabled,
						} => {
							lifecycle.validate_handle(&target)?;
							structural_work =
								structural_work.saturating_add(self.world.data().entities.len());
							if structural_work > Self::MAX_STRUCTURAL_WORK_PER_TICK {
								return Err("Runtime structural work budget exceeded".into());
							}
							let index = self
								.world
								.entity_index(&target.key)
								.ok_or("Runtime particle emitter object is missing")?;
							before
								.entry(target.key.clone())
								.or_insert_with(|| self.world.data().entities[index].clone());
							let Some(entity) = self.world.set_runtime_emitter_enabled(
								index,
								&component_id,
								enabled,
							)?
							else {
								continue;
							};
							let particles =
								staged_particles.get_or_insert_with(|| self.particles.clone());
							particles_changed |= particles.sync_runtime_emitter(entity)?;
							lifecycle.advance_topology()?;
							changes.merge(WorldChange {
								changed_entities: vec![target.key],
								..WorldChange::default()
							});
							continue;
						}
						SimulationAction::EmitParticleBurst { position, settings } => {
							particle_bursts.push((position, settings));
							continue;
						}
						SimulationAction::SetAnimatorBool {
							entity,
							parameter,
							value,
						} => {
							animations.set_script_bool(&entity, parameter, value)?;
							continue;
						}
						SimulationAction::SetLocalPossession { target } => {
							let change = possession::PossessionChange { target };
							possession.validate(&change, &self.world, &lifecycle, &characters)?;
							possession::LocalPossession::stage(&mut requested_possession, change)?;
							continue;
						}
						SimulationAction::DriveCharacter {
							target,
							movement_xz,
							jump_held,
						} => {
							lifecycle.validate_handle(&target)?;
							if possession.owner.as_ref() == Some(&target) {
								return Err(
									"Local input already owns the requested character motor".into(),
								);
							}
							characters.set_input(&target.key, movement_xz, jump_held)?;
							continue;
						}
						SimulationAction::Progress(action) => {
							let events = progress_transaction.apply(&action)?;
							crate::scene_audio::record_project_events(
								&self.world,
								events,
								tick,
								&mut audio_onsets,
							)?;
							continue;
						}
						SimulationAction::AcceptAction { .. } => continue,
						SimulationAction::PlayAnimation {
							entity,
							clip_index,
							looping,
						} => {
							if !sequences.owns_actor(&entity) {
								animations.play_clip(&entity, clip_index, looping)?;
							}
							continue;
						}
						SimulationAction::SelectCamera { entity } => {
							let target = entity
								.as_ref()
								.map(|key| {
									lifecycle
										.handle(key)
										.ok_or("Runtime camera object does not exist")
								})
								.transpose()?;
							camera_objects.stage_override(target, &self.world, &lifecycle)?;
							continue;
						}
						SimulationAction::AttachToView { entity } => {
							view_attachments.push(entity);
							continue;
						}
						SimulationAction::ReloadScene => {
							if !scene_request_pending {
								if requested_scene.as_ref().is_some_and(|other| other != &self.scene_id) {
									return Err("Conflicting runtime scene requests in one step".into());
								}
								requested_scene = Some(self.scene_id.clone());
							}
							continue;
						}
						SimulationAction::RequestScene { scene_id } => {
							if scene_id == self.scene_id {
								return Err("Cannot request the current runtime scene".into());
							}
							self.project.scenes.get(&scene_id).map_err(|error| {
								format!("Cannot request scene {:?}: {error}", scene_id.as_str())
							})?;
							if scene_request_pending {
								continue;
							}
							if let Some(previous) = &requested_scene {
								if previous != &scene_id {
									return Err(
										"Conflicting runtime scene requests in one step".into()
									);
								}
							} else {
								requested_scene = Some(scene_id);
							}
							continue;
						}
						action => action,
					};
					let entity = match &action {
						SimulationAction::Progress(_)
						| SimulationAction::ReloadScene
						| SimulationAction::RequestScene { .. }
						| SimulationAction::AcceptAction { .. }
						| SimulationAction::PlayAnimation { .. }
						| SimulationAction::AttachToView { .. }
						| SimulationAction::SelectCamera { .. }
						| SimulationAction::SetLocalPossession { .. }
						| SimulationAction::DriveCharacter { .. }
						| SimulationAction::ApplyRigidBodyImpulse { .. }
						| SimulationAction::Reparent { .. }
						| SimulationAction::SetParticleEmitterEnabled { .. }
						| SimulationAction::SetEnvironmentScale { .. }
						| SimulationAction::SetSurfaceHeight { .. }
						| SimulationAction::SetMaterialFloat { .. }
						| SimulationAction::ExcludeParticlesInBox { .. }
						| SimulationAction::EmitParticleBurst { .. }
						| SimulationAction::SetAnimatorBool { .. }
						| SimulationAction::Despawn { .. } => {
							unreachable!("Non-world actions were handled above");
						}
						SimulationAction::Move { entity, .. }
						| SimulationAction::Rotate { entity, .. }
						| SimulationAction::SetVisible { entity, .. }
						| SimulationAction::SetLight { entity, .. }
						| SimulationAction::SetCollisionEnabled { entity, .. }
						| SimulationAction::SetMaterial { entity, .. }
						| SimulationAction::SetLocalPosition { entity, .. }
						| SimulationAction::SetLocalYaw { entity, .. }
						| SimulationAction::SetTransform { entity, .. } => entity,
					};
					let index = self
						.world
						.entity_index(entity)
						.ok_or("Simulation action target is missing")?;
					before
						.entry(entity.clone())
						.or_insert_with(|| self.world.data().entities[index].clone());
					let affects_collision = !matches!(
						&action,
						SimulationAction::SetVisible { .. }
							| SimulationAction::SetMaterial { .. }
							| SimulationAction::SetLight { .. }
					);
					let change = match action {
						SimulationAction::Progress(_)
						| SimulationAction::ReloadScene
						| SimulationAction::RequestScene { .. }
						| SimulationAction::AcceptAction { .. }
						| SimulationAction::PlayAnimation { .. }
						| SimulationAction::AttachToView { .. }
						| SimulationAction::SelectCamera { .. }
						| SimulationAction::SetLocalPossession { .. }
						| SimulationAction::DriveCharacter { .. }
						| SimulationAction::ApplyRigidBodyImpulse { .. }
						| SimulationAction::Reparent { .. }
						| SimulationAction::SetParticleEmitterEnabled { .. }
						| SimulationAction::SetEnvironmentScale { .. }
						| SimulationAction::SetSurfaceHeight { .. }
						| SimulationAction::SetMaterialFloat { .. }
						| SimulationAction::ExcludeParticlesInBox { .. }
						| SimulationAction::EmitParticleBurst { .. }
						| SimulationAction::SetAnimatorBool { .. }
						| SimulationAction::Despawn { .. } => {
							unreachable!("Non-world actions were handled above");
						}
						SimulationAction::Move {
							entity,
							world_delta,
						} => {
							let body = region_movement.legacy_body(
								&self.world,
								&self.collisions,
								index,
								&mut collision_candidates_remaining,
							)?;
							self.collisions
								.move_entity_with_limit(
									&mut self.world,
									&entity,
									world_delta,
									&mut collision_candidates_remaining,
									|delta| {
										body.map_or(delta, |body| {
											region_movement.clamp(body, delta).delta
										})
									},
								)?
								.changes
						}
						SimulationAction::Rotate { entity, radians } => {
							let mut transform = self.world.data().entities[index].transform.clone();
							for (angle, delta) in transform.rotation.iter_mut().zip(radians) {
								*angle = (*angle + delta).rem_euclid(std::f32::consts::TAU);
							}
							let changes = self.world.set_transform(&entity, transform)?;
							self.collisions.synchronize(&self.world, &changes)?;
							changes
						}
						SimulationAction::SetTransform { entity, transform } => {
							let changes = self.world.set_transform(&entity, transform)?;
							self.collisions.synchronize(&self.world, &changes)?;
							changes
						}
						SimulationAction::SetLocalPosition { entity, position } => {
							let mut transform = self.world.data().entities[index].transform.clone();
							transform.position = position;
							let changes = self.world.set_transform(&entity, transform)?;
							self.collisions.synchronize(&self.world, &changes)?;
							changes
						}
						SimulationAction::SetLocalYaw { entity, radians } => {
							let mut transform = self.world.data().entities[index].transform.clone();
							transform.rotation[1] = radians;
							let changes = self.world.set_transform(&entity, transform)?;
							self.collisions.synchronize(&self.world, &changes)?;
							changes
						}
						SimulationAction::SetVisible { entity, visible } => {
							if visible
								&& self
									.world
									.entity_index(&entity)
									.is_none_or(|index| self.world.data().entities[index].active)
								&& self
									.visibility_capabilities
									.as_ref()
									.is_some_and(|available| !available.contains(&entity))
							{
								return Err(format!(
									"Cannot show entity {:?}: its render model was not prepared",
									entity.as_str()
								));
							}
							self.world.set_visible(&entity, visible)?
						}
						SimulationAction::SetCollisionEnabled { entity, enabled } => {
							let change = self.world.set_collision_enabled(&entity, enabled)?;
							self.collisions.synchronize(&self.world, &change)?;
							change
						}
						SimulationAction::SetMaterial { entity, material } => {
							self.world.set_material(&entity, material)?
						}
						SimulationAction::SetLight { entity, enabled, intensity, color } => {
							if self.environment.as_ref().and_then(|profile| profile.sun.as_ref()) == Some(&entity) {
								return Err("The environment profile controls this sun".into());
							}
							let casts_shadows = self.local_shadow_light.as_ref() == Some(&entity);
							self.world.set_light(&entity, enabled, intensity, color, casts_shadows)?
						}
					};
					if affects_collision && !change.is_empty() {
						triggers.invalidate();
					}
					// A single validated action touches at most the scene's
					// 100k entities. Detect that final bounded overshoot before
					// applying another action, then restore the whole tick.
					if self
						.world
						.matrix_updates()
						.saturating_sub(initial_matrix_updates)
						> Self::MAX_MATRIX_UPDATES_PER_TICK
					{
						return Err("Simulation tick matrix update budget exceeded".into());
					}
					changes.merge(change);
				}
				if let Some(physics) = &mut rigid_bodies {
					let change = physics.step(
						report.step_seconds, &mut self.world, &mut self.collisions, &mut before, initial_matrix_updates,
					)?;
					if !change.is_empty() {
						triggers.invalidate();
						changes.merge(change);
					}
				}
				// Removal or disabling of a support must be visible to later staged systems.
				characters.prune(&self.world);
				footsteps.step(&self.world, &characters, tick, &mut audio_onsets);
				crate::state_machine_runtime::route_motion(
					&self.world,
					&mut lifecycle,
					&characters,
					self.tick + u64::from(steps) + 1,
					&mut gameplay_emissions,
				)?;
				sequences.abort_stale(
					&self.world,
					&lifecycle,
					tick,
					&mut sequence_events,
					&mut audio_onsets,
				);
				camera_objects.sequence_camera = sequences.camera().cloned();
				let before_camera = camera.camera().clone();
				let previous_stride = camera.first_person_state().map(|rig| rig.stride_phase);
				let camera_tick = self.tick + u64::from(steps) + 1;
				let switched = camera_objects.advance(
					&self.world,
					&lifecycle,
					&mut camera,
					camera_tick,
					camera_objects::CameraObstructionStep {
						exclusions: &mut camera_exclusions,
						collisions: &self.collisions,
						budget: &mut collision_candidates_remaining,
					},
				)?;
				let clear_camera_input = if switched {
					true
				} else {
					let grounded = camera.first_person_state().and_then(|rig| characters.state(&rig.target.key)).is_some_and(|state| state.grounded);
					camera.step(
						&self.world,
						&lifecycle,
						CameraStep {
							elapsed: report.step_seconds,
							intent: player_control::step_camera_intent(
								camera_delta,
								look_rate,
								report.step_seconds,
							),
							tick: camera_tick,
							grounded,
						},
						obstruction_query(
							&self.world,
							&lifecycle,
							&self.collisions,
							&mut camera_exclusions,
							&mut collision_candidates_remaining,
						),
					)?
				};
				camera.apply_character_stance(&self.world, &characters)?;
				if clear_camera_input {
					camera_input.clear();
					camera_exclusions = None;
				}
				if camera_pose_changed(&before_camera, camera.camera()) {
					changes.merge(WorldChange {
						camera_changed: true,
						..WorldChange::default()
					});
				}
				changes.merge(camera_objects.place_first_person_children(
					&camera,
					&mut self.world,
					&mut self.collisions,
					Some(&mut before),
				)?);
				changes.merge(camera_objects.step_held(
					&camera,
					previous_stride,
					report.step_seconds,
					&mut self.world,
					&mut self.collisions,
					&mut before,
				)?);
				if self.world.matrix_updates().saturating_sub(initial_matrix_updates)
					> Self::MAX_MATRIX_UPDATES_PER_TICK
				{
					return Err("Simulation tick matrix update budget exceeded".into());
				}
				for entity in view_attachments.drain(..) {
					let index = self
						.world
						.entity_index(&entity)
						.ok_or("View attachment target is missing")?;
					let visual = &self.world.data().entities[index];
					if !self.world.is_root_leaf(index)
						|| visual.collider.is_some()
						|| visual.terrain_tile.is_some()
						|| visual.water_surface.is_some()
						|| visual.camera.is_some()
						|| camera.tracks_entity(&entity)
					{
						return Err(
							"View attachment requires an independent root visual with no collider"
								.into(),
						);
					}
					let pose = self.module.presentation_camera(camera.camera(), progress_transaction.view());
					let rotation = glam::Quat::from_rotation_y(-pose.yaw)
						* glam::Quat::from_rotation_x(pose.pitch);
					let (x, y, z) = rotation.to_euler(glam::EulerRot::XYZ);
					let transform = crate::scene_data::TransformData {
						position: pose.position,
						rotation: [x, y, z],
						scale: visual.transform.scale,
					};
					if transform != visual.transform {
						if self
							.world
							.matrix_updates()
							.saturating_sub(initial_matrix_updates)
							>= Self::MAX_MATRIX_UPDATES_PER_TICK
						{
							return Err("Simulation tick matrix update budget exceeded".into());
						}
						before
							.entry(entity.clone())
							.or_insert_with(|| visual.clone());
						changes.merge(self.world.set_transform(&entity, transform)?);
					}
				}
				let motions = animation_motion(&characters, &lifecycle);
				if animations.step_with_environment(
					&self.world,
					&motions,
					self.tick + u64::from(steps) + 1,
					self.project.fixed_hz,
					environment_step,
				)? {
					// A gameplay clip can advance while environmental poses are held.
					// Moved held clips receive this revision when their bounds change.
					let revision = animations.revision();
					changes.merge(WorldChange {
						changed_entities: animations
							.poses()
							.filter(|(_, pose)| environment_step || pose.revision == revision)
							.map(|(key, _)| key.clone())
							.collect(),
						..WorldChange::default()
					});
				}
				if animations.has_animators() {
					let tick = self.tick + u64::from(steps) + 1;
					let jumped = characters
						.keys()
						.filter(|key| {
							characters
								.state(key)
								.is_some_and(|state| state.jumped_at_tick == Some(tick))
						})
						.cloned()
						.collect();
					let local_player = self
						.inputs
						.local_player()
						.map(|target| &target.key)
						.filter(|key| characters.contains(key));
					let animated = animations.step_animators(
						&self.world,
						crate::animation::AnimatorTick {
							motions: &motions,
							jumped: &jumped,
							local_player,
							accepted_actions: &step_actions,
							cosmetic: cosmetics,
							fixed_hz: self.project.fixed_hz,
							tick,
						},
						&mut audio_onsets,
						|key| sequences.owns_actor(key),
						|key, sole, reach| {
							self.collisions.foot_support(
								&self.world,
								key,
								sole,
								reach,
								&mut collision_candidates_remaining,
							)
						},
					)?;
					changes.merge(WorldChange {
						changed_entities: animated,
						..WorldChange::default()
					});
				}
				changes.merge(WorldChange {
					changed_entities: animations
						.set_sequence_poses(&self.world, sequences.sampled_clips())?,
					..WorldChange::default()
				});
				if sequence_gates_input && !sequences.needs_tick() {
					if let Some(input) = &mut self.conditional_input {
						input.retarget(possession.owner.clone());
					}
					self.inputs.reset_local_controls(
						possession.owner.clone(),
						possession.managed,
						true,
						self.control_graph.is_some(),
					);
					camera_input.clear();
				}
				control_graph_step = controls.and_then(|sample| {
					let owner = &self.inputs.local_player()?.key;
					let previous = control_graph_step
						.as_ref()
						.or(self.control_graph_step.as_ref());
					control_graph::CommittedControlStep::capture(
						&self.world,
						&lifecycle,
						owner,
						camera_tick,
						sample,
						previous,
					)
				});
				if (requested_possession.is_some() || !removed_handles.is_empty())
					&& let Some(previous) =
						possession.finish_step(requested_possession, &lifecycle)?
				{
					self.commit_possession_input(
						previous.target.as_ref().map(|target| &target.key),
						&possession,
						&mut characters,
					);
					camera_input.clear();
					control_graph_step = None;
				}
				if !particle_bursts.is_empty() && staged_particles.is_none() {
					staged_particles = Some(self.particles.clone());
				}
				if let Some(particles) = &mut staged_particles {
					let mut queries = crate::collision::ParticleQueries::new(&self.collisions);
					let scale = precipitation
						.zip(environment_values.as_ref())
						.map(|(key, (_, values))| (key, values.precipitation_scale));
					particles_changed |= particles.step_with_environment(
						&self.world, self.project.fixed_hz, &mut queries, scale, environment_step,
					);
					for (position, settings) in particle_bursts {
						if environment_step || !settings.settings.environment_time {
							particles_changed |= particles.burst(position, &settings, &mut queries)?;
						}
					}
				}
				if self.playtest_sampler.is_some() && let Some(actor) = self.playtest_actor(&possession) {
					playtest::PlaytestSampler::sample_position(&self.world, actor, tick, &mut playtest_observations);
				}
				steps += 1;
				if !scene_request_pending
					&& requested_scene.is_none()
					&& let Some(route) = scene_flow::select_route(scene_flow::RouteStep {
					project: &self.project,
					scene_id: &self.scene_id,
					tick,
					player: possession.owner.as_ref().map(|actor| &actor.key),
					triggers: &trigger_events[event_start..],
					overlaps: triggers.view(),
					presses: route_input.as_ref(),
					sequence_events: &sequence_events,
					module: self.module.as_ref(),
					progress: progress_transaction.view(),
				}) {
					requested_scene = Some(route.to.clone());
					requested_route = Some(route.id.clone());
				}
				if requested_scene.is_some() {
					// A new scene starts at the next step, after the host commits it.
					break;
				}
				if lifecycle.request_count() > 0 {
					// Publish this completed step so every host can prepare/admit the
					// same request before planning the following fixed step. Retain
					// accepted catch-up work rather than discarding it as frame time.
					pending_steps = report.steps - steps;
					clock.retain_steps(pending_steps)?;
					break;
				}
			}
			Ok(())
		})();
		if let Err(error) = result {
			// Cold failure path restores only entities touched by planned
			// actions. A full document copy is never retained per steady tick.
			let mut restored =
				structural_before.unwrap_or_else(|| restore_entities(&self.world, &mut before));
			if let Some(key) = &self.local_shadow_light
				&& let Some(lighting) = &mut Arc::make_mut(&mut restored).environment.lighting
			{
				lighting.local_shadow_light = shadow_was_enabled.then(|| key.clone());
			}
			self.world
				.restore_runtime_document(restored, initial_matrix_updates)?;
			self.collisions = CollisionWorld::with_matrix(&self.world, self.collisions.matrix())?;
			if let Some((input, layout)) = self.conditional_input.as_mut().zip(input_layout) {
				input.restore_selection(layout);
			}
			self.paused = true;
			self.clear_input();
			self.actions.clear();
			// The application reports the returned failure. Record the recovery here.
			engine_logger::debug!(target: "engine_core::simulation", "Simulation rolled back and paused: tick={}", self.tick);
			return Err(format!("Simulation paused after rejected actions: {error}"));
		}
		outcome.progress_changed = progress_transaction.commit();
		outcome.progress_revision = progress.view().revision();
		self.clock = clock;
		self.tick += u64::from(steps);
		if let Some(requested) = requested_regions {
			self.regions.requested = requested;
		}
		outcome.tick = self.tick;
		self.environment_clock = environment_clock;
		outcome.materials_changed = self.materials.commit(material_instances, self.tick);
		outcome.steps = steps;
		outcome.pending_steps = pending_steps;
		if let Some((effective, (phase, values))) = self.environment.as_mut().zip(environment_values) {
			outcome.environment_changed = effective.values != values;
			effective.phase_ticks = phase;
			effective.values = values;
		}
		self.environment_cues.record(&self.scene_id, &environment_cues);
		outcome.environment_cues = environment_cues;
		outcome.playtest_observations = playtest_observations;
		outcome.particles_changed = if let Some(particles) = staged_particles {
			self.particles = particles;
			particles_changed
		} else {
			let scale = self.environment.as_ref().and_then(|environment| {
				environment
					.precipitation
					.as_ref()
					.map(|key| (key, environment.values.precipitation_scale))
			});
			steps > 0 && self.particles.step_with_environment(
				&self.world,
				self.project.fixed_hz,
				&mut crate::collision::ParticleQueries::new(&self.collisions),
				scale,
				environment_step,
			)
		};
		outcome.dropped_seconds = report.dropped_seconds
			+ f64::from(report.steps - steps - pending_steps) / f64::from(self.project.fixed_hz);
		outcome.changes = changes.finish();
		if steps > 0 {
			self.control_graph_step = control_graph_step;
		}
		outcome.requested_scene = requested_scene;
		outcome.requested_route = requested_route;
		outcome.sequence_events = sequence_events;
		outcome.sequence_subtitle_changed = self.sequences.visible_subtitle() != sequences.visible_subtitle();
		self.sequences = sequences;
		self.triggers = triggers;
		self.inputs
			.movement
			.retain(|key, _| self.world.entity_index(key).is_some());
		if let Some(available) = &mut self.visibility_capabilities {
			available.retain(|key| self.world.entity_index(key).is_some());
		}
		self.lifecycle = lifecycle;
		outcome.possession_changed = self.possession.generation != possession.generation;
		self.possession = possession;
		self.object_scripts = object_scripts;
		retired_scripts.stop();
		self.characters = characters;
		self.footsteps = footsteps;
		self.rigid_bodies = rigid_bodies;
		self.navigation_followers = navigation_followers;
		self.animations = animations;
		self.animation_bindings
			.retain(|key, _| self.world.entity_index(key).is_some());
		outcome.camera_status_changed = self.camera_objects.active != camera_objects.active
			|| self.camera.first_person_state().map(|s| s.target_lost) != camera.first_person_state().map(|s| s.target_lost)
			|| self.camera_input != camera_input
			|| self
				.camera
				.orbit_state()
				.zip(camera.orbit_state())
				.is_some_and(|(previous, next)| !previous.same_status(next));
		self.camera = camera;
		self.camera_objects = camera_objects;
		self.camera_input = camera_input;
		self.camera_exclusions = camera_exclusions;
		outcome.trigger_events = trigger_events;
		outcome.audio_onsets = audio_onsets;
		outcome.accepted_action_presses = accepted_action_presses;
		Ok(outcome)
	}
}
fn animation_motion(
	characters: &crate::character_controller::CharacterRuntime,
	lifecycle: &crate::runtime_lifecycle::RuntimeLifecycle,
) -> std::collections::BTreeMap<EntityKey, crate::animation::AnimationMotion> {
	characters
		.keys()
		.filter_map(|key| {
			let state = characters.state(key)?;
			Some((
				key.clone(),
				crate::animation::AnimationMotion {
					entity: lifecycle.handle(key)?,
					tick: state.tick,
					grounded: state.grounded,
					planar_speed: state.planar_speed,
					vertical_speed: state.velocity[1],
				},
			))
		})
		.collect()
}

fn restore_entities(
	world: &RuntimeWorld,
	before: &mut HashMap<EntityKey, EntityData>,
) -> Arc<SceneData> {
	let mut restored = world.data().clone();
	for entity in &mut restored.entities {
		if let Some(original) = before.remove(&entity.key) {
			*entity = original;
		}
	}
	Arc::new(restored)
}

fn camera_pose_changed(before: &crate::Camera, after: &crate::Camera) -> bool {
	before.position != after.position
		|| before.yaw != after.yaw
		|| before.pitch != after.pitch
		|| before.vertical_fov != after.vertical_fov
		|| before.projection != after.projection
		|| before.near != after.near
		|| before.far != after.far
}
