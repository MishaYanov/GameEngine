use super::{EnvironmentClock, InputFrame};
use crate::{
	EntityKey,
	collision::CollisionWorld,
	components::ComponentId,
	game_progress::{GameProgress, ProgressAction, ProgressState, ProgressView},
	material::MaterialFloat,
	project::{BehaviorSettings, BehaviorSpace, ProjectData, ResolvedBehavior},
	runtime_lifecycle::RuntimeEntityHandle,
	scene_catalog::SceneId,
	scene_data::{MaterialOverrideData, SceneData, TransformData},
	triggers::{TriggerEvent, TriggerView},
	world::{RuntimeReparentMode, RuntimeWorld},
};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub enum SimulationAction {
	EmitParticleBurst {
		position: [f32; 3],
		settings: crate::components::ParticleBurstSettings,
	},
	SetAnimatorBool {
		entity: EntityKey,
		parameter: String,
		value: bool,
	},
	Despawn {
		handle: RuntimeEntityHandle,
	},
	/// Change the parent of a live object without changing its handle.
	Reparent {
		target: RuntimeEntityHandle,
		parent: Option<RuntimeEntityHandle>,
		mode: RuntimeReparentMode,
	},
	/// Block particles from one live world-space emitter in a static scene box.
	ExcludeParticlesInBox {
		target: RuntimeEntityHandle,
		center: [f32; 3],
		half_extents: [f32; 3],
	},
	/// Turn one live emitter on or off, discarding existing particles when disabled.
	SetParticleEmitterEnabled {
		target: RuntimeEntityHandle,
		component_id: ComponentId,
		enabled: bool,
	},
	Progress(ProgressAction),
	ReloadScene,
	RequestScene {
		scene_id: SceneId,
	},
	/// Transfer or release local control at the end of this fixed step.
	SetLocalPossession {
		target: Option<RuntimeEntityHandle>,
	},
	/// Set motor intent for an actor without local control on the next step.
	DriveCharacter {
		target: RuntimeEntityHandle,
		movement_xz: [f32; 2],
		jump_held: bool,
	},
	ApplyRigidBodyImpulse {
		target: RuntimeEntityHandle,
		impulse: [f32; 3],
	},
	Move {
		entity: EntityKey,
		world_delta: [f32; 3],
	},
	Rotate {
		entity: EntityKey,
		radians: [f32; 3],
	},
	SetTransform {
		entity: EntityKey,
		transform: TransformData,
	},
	SetLocalPosition {
		entity: EntityKey,
		position: [f32; 3],
	},
	SetLocalYaw {
		entity: EntityKey,
		radians: f32,
	},
	SetVisible {
		entity: EntityKey,
		visible: bool,
	},
	SetLight {
		entity: EntityKey,
		enabled: bool,
		intensity: f32,
		color: [f32; 3],
	},
	SetCollisionEnabled {
		entity: EntityKey,
		enabled: bool,
	},
	SetMaterial {
		entity: EntityKey,
		material: Option<MaterialOverrideData>,
	},
	/// Override one exposed per-instance float. Zero ticks applies the value immediately.
	SetMaterialFloat {
		target: RuntimeEntityHandle,
		parameter: MaterialFloat,
		value: f32,
		duration_ticks: u32,
	},
	/// Change environmental motion from the next fixed step. Gameplay keeps its own clock.
	SetEnvironmentScale {
		scale_milli: u16,
	},
	/// Resize a root static mesh and its solid box, keeping the bottom fixed.
	SetSurfaceHeight {
		target: RuntimeEntityHandle,
		height: f32,
	},
	/// Acknowledge a routed semantic press after the gameplay rule admits it.
	AcceptAction {
		actor: EntityKey,
		action: String,
	},
	/// Select a clip on an enabled, prepared animation for this Play run.
	PlayAnimation {
		entity: EntityKey,
		clip_index: u32,
		looping: bool,
	},
	/// Select a live Camera object at the end of the fixed step. None restores the authored default.
	SelectCamera {
		entity: Option<EntityKey>,
	},
	/// Place a root visual at the final camera pose after movement and look input.
	AttachToView {
		entity: EntityKey,
	},
}
pub struct ActionWriter<'a> {
	pub(super) actions: &'a mut Vec<SimulationAction>,
}
impl ActionWriter<'_> {
	pub const MAX_ACTIONS: usize = 4096;
	pub fn push_progress<P: GameProgress>(&mut self, action: P::Action) -> Result<(), String> {
		self.push(SimulationAction::Progress(ProgressAction::new::<P>(
			action,
		)?))
	}
	pub fn accept_action(&mut self, actor: EntityKey, action: &str) -> Result<(), String> {
		if !crate::input::valid_game_action_id(action) {
			return Err("Action acknowledgement requires a valid semantic action ID".into());
		}
		self.push(SimulationAction::AcceptAction {
			actor,
			action: action.into(),
		})
	}

	pub fn reparent_runtime(
		&mut self,
		target: RuntimeEntityHandle,
		parent: Option<RuntimeEntityHandle>,
		mode: RuntimeReparentMode,
	) -> Result<(), String> {
		self.push(SimulationAction::Reparent {
			target,
			parent,
			mode,
		})
	}

	pub fn set_particle_emitter_enabled(
		&mut self,
		target: RuntimeEntityHandle,
		component_id: ComponentId,
		enabled: bool,
	) -> Result<(), String> {
		self.push(SimulationAction::SetParticleEmitterEnabled {
			target,
			component_id,
			enabled,
		})
	}

	/// Change an existing light's output in linear RGB, retaining its shape and pose.
	pub fn set_light(
		&mut self,
		entity: EntityKey,
		enabled: bool,
		intensity: f32,
		color: [f32; 3],
	) -> Result<(), String> {
		crate::components::LightSettings::validate_output(color, intensity)?;
		self.push(SimulationAction::SetLight { entity, enabled, intensity, color })
	}

	pub fn set_material_float(
		&mut self,
		target: RuntimeEntityHandle,
		parameter: MaterialFloat,
		value: f32,
		duration_ticks: u32,
	) -> Result<(), String> {
		parameter.validate_transition(value, duration_ticks)?;
		self.push(SimulationAction::SetMaterialFloat { target, parameter, value, duration_ticks })
	}

	/// Use 0 to hold the environment, 500 for half speed or 1000 for normal time.
	pub fn set_environment_scale(&mut self, scale_milli: u16) -> Result<(), String> {
		EnvironmentClock::validate_scale(scale_milli)?;
		self.push(SimulationAction::SetEnvironmentScale { scale_milli })
	}

	/// Set the total height in world units. The runtime checks target ownership
	/// and rebakes affected walkable floors before publishing the transform.
	pub fn set_surface_height(
		&mut self,
		target: RuntimeEntityHandle,
		height: f32,
	) -> Result<(), String> {
		crate::surface_deformation::validate_height(height)?;
		self.push(SimulationAction::SetSurfaceHeight { target, height })
	}

	pub fn set_local_possession(
		&mut self,
		target: Option<RuntimeEntityHandle>,
	) -> Result<(), String> {
		self.push(SimulationAction::SetLocalPossession { target })
	}

	pub fn drive_character(
		&mut self,
		target: RuntimeEntityHandle,
		movement_xz: [f32; 2],
		jump_held: bool,
	) -> Result<(), String> {
		self.push(SimulationAction::DriveCharacter {
			target,
			movement_xz,
			jump_held,
		})
	}

	pub fn push(&mut self, action: SimulationAction) -> Result<(), String> {
		if self.actions.len() >= Self::MAX_ACTIONS {
			return Err("Simulation action budget exceeded".into());
		}
		if matches!(&action, SimulationAction::Progress(_))
			&& self
				.actions
				.iter()
				.filter(|action| matches!(action, SimulationAction::Progress(_)))
				.count() >= crate::game_progress::MAX_PROGRESS_ACTIONS
		{
			return Err("Game progress action budget exceeded".into());
		}
		self.actions.push(action);
		Ok(())
	}
}

/// Bounded, game-owned text for the active runtime objective.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameplayStatus {
	pub objective: String,
	#[serde(default)]
	pub detail: Option<String>,
	#[serde(default)]
	pub score: Option<i32>,
	pub completed: bool,
}

impl GameplayStatus {
	pub const MAX_TEXT_BYTES: usize = 128;

	pub(crate) fn is_valid(&self) -> bool {
		let valid_text = |text: &str| {
			text.len() <= Self::MAX_TEXT_BYTES
				&& !text.trim().is_empty()
				&& !text.chars().any(char::is_control)
		};
		valid_text(&self.objective) && self.detail.as_deref().is_none_or(valid_text)
	}
}

/// Modules plan bounded actions from a read-only world. Mutation and collision
/// policy remain in the engine, so a game module cannot bypass world validation.
pub struct GameplayContext<'a> {
	pub world: &'a RuntimeWorld,
	pub collisions: &'a CollisionWorld,
	pub resident_regions: &'a [SceneId],
	pub input: &'a InputFrame,
	/// The camera committed by the previous fixed step.
	pub camera: &'a crate::Camera,
	pub step_seconds: f32,
	pub progress: ProgressView<'a>,
	/// Edges sampled before this fixed step's actions. Exit precedes Enter.
	pub triggers: &'a [TriggerEvent],
	pub trigger_overlaps: TriggerView<'a>,
	pub(super) lifecycle: &'a crate::runtime_lifecycle::RuntimeLifecycle,
	pub(super) characters: &'a crate::character_controller::CharacterRuntime,
	pub(super) rigid_bodies: Option<&'a crate::rigid_body_scene::BoundPhysics>,
	pub(super) primary_scene: &'a SceneId,
	pub(super) regions: &'a super::world_regions::WorldRegions,
}

impl GameplayContext<'_> {
	/// Movement accepted at the previous fixed step, before this step's inputs.
	pub fn character_state(
		&self,
		key: &EntityKey,
	) -> Option<&crate::character_controller::CharacterState> {
		self.characters.state(key)
	}

	/// Resolve an actor within the world this fixed step is planning against.
	pub fn runtime_handle(&self, key: &EntityKey) -> Option<RuntimeEntityHandle> {
		self.lifecycle.handle(key)
	}

	/// Resolve a gameplay reference whose scene must currently own the object.
	pub fn scene_entity_handle(&self, scene: &SceneId, key: &EntityKey) -> Option<RuntimeEntityHandle> {
		self.regions.owns(self.primary_scene, scene, key).then(|| self.lifecycle.handle(key)).flatten()
	}

	pub fn rigid_body_state(&self, key: &EntityKey) -> Option<crate::dynamic_physics::RigidBodyState> {
		self.rigid_bodies?.state(key)
	}

	/// Query the active scene's bake with gate state from the same fixed step.
	pub fn find_navigation_path(
		&self,
		start: [f32; 3],
		destination: [f32; 3],
		agent: crate::npc_navigation::NavigationAgent,
	) -> Result<Option<crate::npc_navigation::NavigationPath>, String> {
		super::navigation::find_path(self.world, start, destination, agent)
	}
}

pub trait GameModule: Send {
	/// Optional character and destination marker, resolved during private scene preparation only.
	fn arrival(&self, _progress: ProgressView<'_>) -> Result<Option<(EntityKey, EntityKey)>, String> {
		Ok(None)
	}

	/// Return a presentation lens derived from committed data, without accumulating changes on the rig.
	fn presentation_camera(&self, camera: &crate::Camera, _progress: ProgressView<'_>) -> crate::Camera {
		camera.clone()
	}
	fn owns_projection(&self) -> bool { false }

	/// Route local input exclusively to this module while a gameplay overlay owns it.
	fn captures_controls(&self, _progress: ProgressView<'_>) -> bool {
		false
	}

	/// Optional run-owned tools for an authoring host. Simulation and packaged
	/// hosts never poll these tools or look up project source files.
	fn authoring_tools(&self) -> Option<&dyn std::any::Any> {
		None
	}

	/// Project committed run data onto a new scene before camera, collision and render
	/// preparation. This hook must be side-effect free. Only SetMaterial, SetVisible,
	/// SetLight and SetLocalPosition are allowed. Return Some (even if empty) when
	/// the scene depends on progress, so stale candidates cannot be installed.
	fn prepare_entry(
		&self,
		_world: &RuntimeWorld,
		_progress: ProgressView<'_>,
	) -> Result<Option<Vec<SimulationAction>>, String> {
		Ok(None)
	}

	/// Read a registered authorable scene-route flag from committed game progress.
	/// Return None for unknown keys and Some(false) for a known closed condition.
	fn route_flag(&self, _key: &str, _progress: ProgressView<'_>) -> Option<bool> {
		None
	}

	fn needs_tick_with_progress(
		&self,
		_world: &RuntimeWorld,
		input: &InputFrame,
		_progress: ProgressView<'_>,
	) -> bool {
		self.needs_tick(input)
	}
	fn plan_with_progress(
		&self,
		context: GameplayContext<'_>,
		output: &mut ActionWriter<'_>,
	) -> Result<(), String> {
		self.plan(context.world, context.input, context.step_seconds, output)
	}
	fn needs_tick(&self, input: &InputFrame) -> bool;
	fn plan(
		&self,
		world: &RuntimeWorld,
		input: &InputFrame,
		step: f32,
		output: &mut ActionWriter<'_>,
	) -> Result<(), String>;

	/// Projects optional status from committed run progress for a host to display.
	fn status(&self, _progress: ProgressView<'_>) -> Option<GameplayStatus> {
		None
	}

	/// Projects live affordances from committed state. Ordinary status has no spatial inputs.
	fn status_in_world(
		&self,
		_world: &RuntimeWorld,
		_collisions: &CollisionWorld,
		progress: ProgressView<'_>,
	) -> Option<GameplayStatus> {
		self.status(progress)
	}

	/// Read-only HUD projection. An effective action map takes precedence
	/// over a host's legacy keyboard override. Neither changes the project.
	fn status_with_input(
		&self,
		world: &RuntimeWorld,
		collisions: &CollisionWorld,
		progress: ProgressView<'_>,
		_map: Option<&crate::input::InputActionMap>,
		_profile_override: Option<&crate::input::InputProfile>,
	) -> Option<GameplayStatus> {
		self.status_in_world(world, collisions, progress)
	}
}

pub trait GameModuleFactory: Send + Sync {
	fn object_scripts(&self) -> &[super::ObjectScriptRegistration] {
		&[]
	}
	fn project_scripts(&self) -> Result<Vec<super::ProjectScriptRegistration>, String> {
		Ok(Vec::new())
	}

	/// Factories with source assets can defer preparation until an enabled attachment needs them.
	fn project_script_bindings(&self) -> Result<Vec<super::ProjectScriptBinding>, String> {
		Ok(self
			.project_scripts()?
			.into_iter()
			.map(super::ProjectScriptBinding::ready)
			.collect())
	}

	/// Explicit references for portable authored assemblies. Modules define these
	/// paths; core must never infer identities from arbitrary matching strings.
	fn prefab_references(
		&self,
		_scene_settings: &serde_json::Value,
	) -> Result<ModuleSettingReferences, String> {
		Err("This gameplay module does not declare portable prefab setting references".into())
	}
	/// Called once per game run, never while preparing an ordinary scene change.
	fn create_progress(&self) -> Result<ProgressState, String> {
		Ok(ProgressState::empty())
	}
	fn create(
		&self,
		project: &ProjectData,
		scene_id: &SceneId,
	) -> Result<Box<dyn GameModule>, String>;

	/// Called after the engine validates the project, scene and behavior targets.
	/// Existing factories retain their original checked creation path by default.
	fn create_prepared(
		&self,
		config: PreparedModuleConfig<'_>,
	) -> Result<Box<dyn GameModule>, String> {
		self.create(config.project, config.scene_id)
	}
}

#[derive(Default)]
pub struct ModuleSettingReferences {
	pub entities: std::collections::BTreeMap<String, EntityKey>,
	pub scenes: std::collections::BTreeMap<String, SceneId>,
}

/// Resolves the project configuration once, before a new game run is created.
pub type GameModuleResolver =
	Arc<dyn Fn(&ProjectData) -> Result<Arc<dyn GameModuleFactory>, String> + Send + Sync>;

/// The engine's built-in fallback. Applications can resolve additional native modules.
pub fn resolve_default_gameplay(
	project: &ProjectData,
) -> Result<Arc<dyn GameModuleFactory>, String> {
	match project.gameplay_module.as_deref() {
		None => Ok(Arc::new(ConfiguredBehaviorFactory)),
		Some(id) => Err(format!("Unsupported gameplay module {id:?}")),
	}
}

/// Engine-prepared module input. Only the engine can construct this validated
/// context; custom factories can inspect it or keep implementing `create` only.
pub struct PreparedModuleConfig<'a> {
	pub(super) project: &'a ProjectData,
	pub(super) scene_id: &'a SceneId,
	pub(super) document: &'a SceneData,
	pub(super) behaviors: Vec<ResolvedBehavior>,
}
impl PreparedModuleConfig<'_> {
	pub fn project(&self) -> &ProjectData {
		self.project
	}
	pub fn scene_id(&self) -> &SceneId {
		self.scene_id
	}
	pub fn behaviors(&self) -> &[ResolvedBehavior] {
		&self.behaviors
	}
	pub fn document(&self) -> &SceneData {
		self.document
	}
}

#[derive(Default)]
pub struct ConfiguredBehaviorFactory;
impl GameModuleFactory for ConfiguredBehaviorFactory {
	fn create(
		&self,
		project: &ProjectData,
		scene_id: &SceneId,
	) -> Result<Box<dyn GameModule>, String> {
		Ok(Box::new(ProjectModule::new(
			project.resolved_behaviors_for(scene_id)?,
		)))
	}

	fn create_prepared(
		&self,
		config: PreparedModuleConfig<'_>,
	) -> Result<Box<dyn GameModule>, String> {
		Ok(Box::new(ProjectModule::new(config.behaviors)))
	}
}
struct ProjectModule {
	behaviors: Vec<ResolvedBehavior>,
	has_nonzero_spin: bool,
}
impl ProjectModule {
	fn new(behaviors: Vec<ResolvedBehavior>) -> Self {
		let has_nonzero_spin = behaviors.iter().any(|behavior| {
			matches!(&behavior.settings, BehaviorSettings::Spin { angular_velocity } if *angular_velocity != [0.0; 3])
		});
		Self {
			behaviors,
			has_nonzero_spin,
		}
	}
}
impl GameModule for ProjectModule {
	fn needs_tick(&self, input: &InputFrame) -> bool {
		if self.has_nonzero_spin {
			return true;
		}
		if input.is_idle() {
			return false;
		}
		self.behaviors
			.iter()
			.any(|behavior| match &behavior.settings {
				BehaviorSettings::Spin { .. } => false,
				BehaviorSettings::AcceptAction { action } => input.action_pressed(action),
				BehaviorSettings::ControlledMove { speed, .. } => {
					*speed > 0.0 && input.movement(&behavior.entity) != [0.0; 3]
				}
			})
	}
	fn plan(
		&self,
		world: &RuntimeWorld,
		input: &InputFrame,
		step: f32,
		output: &mut ActionWriter<'_>,
	) -> Result<(), String> {
		for behavior in &self.behaviors {
			let entity = &behavior.entity;
			let index = world
				.entity_index(entity)
				.ok_or("Configured behavior target is missing")?;
			match &behavior.settings {
				BehaviorSettings::ControlledMove { speed, space } => {
					let mut direction = Vec3::from_array(input.movement(entity));
					if direction == Vec3::ZERO || *speed == 0.0 {
						continue;
					}
					if *space == BehaviorSpace::Local {
						let length = direction.length();
						direction = world.world_matrices()[index]
							.transform_vector3(direction)
							.try_normalize()
							.ok_or("Local movement orientation is singular")?
							* length;
					}
					output.push(SimulationAction::Move {
						entity: entity.clone(),
						world_delta: (direction * *speed * step).to_array(),
					})?;
				}
				BehaviorSettings::AcceptAction { action } => {
					if input.action_pressed(action)
						&& input
							.local_player()
							.is_some_and(|actor| &actor.key == entity)
					{
						output.accept_action(entity.clone(), action)?;
					}
				}
				BehaviorSettings::Spin { angular_velocity } => {
					if *angular_velocity == [0.0; 3] {
						continue;
					}
					output.push(SimulationAction::Rotate {
						entity: entity.clone(),
						radians: angular_velocity.map(|velocity| velocity * step),
					})?;
				}
			}
		}
		Ok(())
	}
}
