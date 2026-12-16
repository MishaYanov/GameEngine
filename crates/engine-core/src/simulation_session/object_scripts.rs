//! Prepared instances and the narrow API used by compiled project scripts.

use std::{
	collections::{BTreeMap, BTreeSet, HashSet},
	sync::{Arc, LazyLock},
};

use crate::{
	EntityKey,
	components::{
		ComponentId, ParticleBurstSettings, ScriptComponent, ScriptDescriptor, ScriptIssue,
		ScriptReferenceKind, ScriptSettings,
	},
	material::MaterialFloat,
	runtime_lifecycle::{RuntimeEntityHandle, RuntimeLifecycle},
	scene_data::{EntityData, SceneData, TransformData},
	triggers::{TriggerEvent, TriggerPhase},
	world::RuntimeWorld,
};

use super::{ActionWriter, InputFrame, ProjectileHit, ProjectileHookStep, SimulationAction};

const MAX_ACTIVE_SCRIPTS: usize = 4096;
const MAX_TRIGGER_DELIVERIES_PER_STEP: usize = 4096;

pub(super) struct ObjectScriptTick<'a> {
	pub(super) tick: u64,
	pub(super) step_seconds: f32,
	pub(super) input: &'a InputFrame,
	pub(super) local_owner: Option<&'a EntityKey>,
}

#[derive(Clone, Debug)]
pub struct ObjectScriptTrigger {
	pub sensor: RuntimeEntityHandle,
	pub other: RuntimeEntityHandle,
	pub phase: TriggerPhase,
}

#[derive(Clone, Copy, Debug)]
pub struct ObjectScriptAction<'a> {
	pub id: &'a str,
	pub pressed: bool,
}

pub trait ObjectScript: Send {
	/// Copy execution state for a candidate frame. The copy must own its mutable state.
	fn clone_instance(&self) -> Box<dyn ObjectScript>;

	fn needs_update(&self) -> bool {
		true
	}

	fn on_start(
		&mut self,
		_context: &ObjectScriptContext<'_>,
		_commands: &mut ObjectScriptCommands<'_, '_>,
	) -> Result<(), String> {
		Ok(())
	}

	fn on_fixed_update(
		&mut self,
		_context: &ObjectScriptContext<'_>,
		_commands: &mut ObjectScriptCommands<'_, '_>,
	) -> Result<(), String> {
		Ok(())
	}

	fn on_trigger(
		&mut self,
		_context: &ObjectScriptContext<'_>,
		_event: &ObjectScriptTrigger,
		_commands: &mut ObjectScriptCommands<'_, '_>,
	) -> Result<(), String> {
		Ok(())
	}

	fn on_action(
		&mut self,
		_context: &ObjectScriptContext<'_>,
		_event: ObjectScriptAction<'_>,
		_commands: &mut ObjectScriptCommands<'_, '_>,
	) -> Result<(), String> {
		Ok(())
	}
	fn on_hit(
		&mut self,
		_context: &ObjectScriptContext<'_>,
		_hit: &ProjectileHit,
		_commands: &mut ObjectScriptCommands<'_, '_>,
	) -> Result<(), String> {
		Ok(())
	}
	fn on_destroy(&mut self, _context: &ObjectScriptContext<'_>) -> Result<(), String> {
		Ok(())
	}

	/// Called when the accepted instance retires. No world mutation is available here.
	fn on_stop(&mut self) {}
}

impl Clone for Box<dyn ObjectScript> {
	fn clone(&self) -> Self {
		self.clone_instance()
	}
}

#[derive(Clone, Copy)]
pub struct ObjectScriptRegistration {
	pub descriptor: fn() -> ScriptDescriptor,
	pub instantiate: fn(&ScriptSettings) -> Result<Box<dyn ObjectScript>, String>,
}

type ScriptConstructor =
dyn Fn(&ScriptSettings) -> Result<Box<dyn ObjectScript>, String> + Send + Sync;

#[derive(Clone)]
pub struct ProjectScriptRegistration {
	pub descriptor: ScriptDescriptor,
	pub instantiate: Arc<ScriptConstructor>,
}

type RegistrationResult = Result<ProjectScriptRegistration, String>;
type RegistrationLoader = Box<dyn FnOnce() -> RegistrationResult + Send + Sync>;

/// All scene and prefab admissions in a run share a registration or its diagnostic.
/// Each enabled attachment still receives its own instance after settings validation.
#[derive(Clone)]
pub struct ProjectScriptBinding {
	id: String,
	registration: Arc<LazyLock<RegistrationResult, RegistrationLoader>>,
}

impl ProjectScriptBinding {
	pub fn ready(registration: ProjectScriptRegistration) -> Self {
		Self::deferred(registration.descriptor.id.clone(), move || Ok(registration))
	}

	pub fn deferred(
		id: String,
		load: impl FnOnce() -> RegistrationResult + Send + Sync + 'static,
	) -> Self {
		Self {
			id,
			registration: Arc::new(LazyLock::new(Box::new(load))),
		}
	}

	pub fn resolve(&self) -> Result<&ProjectScriptRegistration, String> {
		let registration = LazyLock::force(&self.registration)
			.as_ref()
			.map_err(Clone::clone)?;
		if registration.descriptor.id != self.id {
			return Err(format!("Unexpected script registration for {}", self.id));
		}
		Ok(registration)
	}
}

pub struct ObjectScriptContext<'a> {
	world: &'a RuntimeWorld,
	lifecycle: &'a RuntimeLifecycle,
	owner: &'a RuntimeEntityHandle,
	references: &'a BTreeMap<String, RuntimeEntityHandle>,
	tick: u64,
	step_seconds: f32,
}

impl ObjectScriptContext<'_> {
	pub fn owner(&self) -> &RuntimeEntityHandle {
		self.owner
	}

	pub fn reference(&self, field: &str) -> Option<&RuntimeEntityHandle> {
		self.references
			.get(field)
			.filter(|handle| self.lifecycle.validate_handle(handle).is_ok())
	}

	pub fn reference_transforms(&self) -> impl Iterator<Item=(&str, &TransformData)> {
		self.references.iter().filter_map(|(name, handle)| {
			self.transform(handle)
				.ok()
				.map(|transform| (name.as_str(), transform))
		})
	}

	pub fn transform(&self, target: &RuntimeEntityHandle) -> Result<&TransformData, String> {
		if target != self.owner && !self.references.values().any(|handle| handle == target) {
			return Err("Script may only read its owner or declared references".into());
		}
		self.lifecycle.validate_handle(target)?;
		let index = self
			.world
			.entity_index(&target.key)
			.ok_or("Script target is missing")?;
		Ok(&self.world.data().entities[index].transform)
	}

	pub fn tick(&self) -> u64 {
		self.tick
	}

	pub fn step_seconds(&self) -> f32 {
		self.step_seconds
	}
	pub fn owner_yaw(&self) -> Result<f32, String> {
		Ok(self.transform(self.owner())?.rotation[1])
	}
}

pub struct ObjectScriptCommands<'a, 'actions> {
	context: &'a ObjectScriptContext<'a>,
	actions: &'a mut ActionWriter<'actions>,
	write_owner_transform: bool,
	impact_effect: Option<&'a mut Option<ParticleBurstSettings>>,
}

impl ObjectScriptCommands<'_, '_> {
	/// Set the attachment owner's local position, preserving rotation and scale.
	pub fn set_local_position(&mut self, position: [f32; 3]) -> Result<(), String> {
		if !self.write_owner_transform || !position.iter().all(|value| value.is_finite()) {
			return Err("Script cannot write this local position".into());
		}
		self.context.lifecycle.validate_handle(self.context.owner)?;
		self.actions.push(SimulationAction::SetLocalPosition {
			entity: self.context.owner.key.clone(),
			position,
		})
	}

	/// Allocate a validated transform action for this attachment's owner.
	pub fn set_local_yaw(&mut self, radians: f32) -> Result<(), String> {
		if !self.write_owner_transform || !radians.is_finite() {
			return Err("Script cannot write this local rotation".into());
		}
		self.context.lifecycle.validate_handle(self.context.owner)?;
		self.actions.push(SimulationAction::SetLocalYaw {
			entity: self.context.owner.key.clone(),
			radians,
		})
	}

	/// Set saturation only on this script's live owner.
	pub fn set_saturation(&mut self, value: f32, duration_ticks: u32) -> Result<(), String> {
		self.context.lifecycle.validate_handle(self.context.owner)?;
		self.actions.set_material_float(
			self.context.owner.clone(),
			MaterialFloat::Saturation,
			value,
			duration_ticks,
		)
	}

	/// Add a scene-space exclusion to the attachment owner's enabled emitter.
	pub fn exclude_particles_in_box(
		&mut self,
		center: [f32; 3],
		half_extents: [f32; 3],
	) -> Result<(), String> {
		self.context.lifecycle.validate_handle(self.context.owner)?;
		self.actions.push(SimulationAction::ExcludeParticlesInBox {
			target: self.context.owner.clone(),
			center,
			half_extents,
		})
	}

	pub fn set_animator_bool(&mut self, parameter: String, value: bool) -> Result<(), String> {
		if !crate::input::valid_game_action_id(&parameter) {
			return Err("Script Animator parameter requires a valid ID".into());
		}
		self.actions.push(SimulationAction::SetAnimatorBool {
			entity: self.context.owner.key.clone(),
			parameter,
			value,
		})
	}

	pub fn emit_particle_burst(
		&mut self,
		position: [f32; 3],
		settings: ParticleBurstSettings,
	) -> Result<(), String> {
		settings.validate()?;
		if !position.iter().all(|coordinate| coordinate.is_finite()) {
			return Err("Particle burst requires a finite position".into());
		}
		if let Some(effect) = &mut self.impact_effect {
			if effect.is_some() {
				return Err("A projectile hit can select one scripted impact burst".into());
			}
			**effect = Some(settings);
			return Ok(());
		}
		self.actions
			.push(SimulationAction::EmitParticleBurst { position, settings })
	}

	pub fn destroy_owner(&mut self) -> Result<(), String> {
		self.context.lifecycle.validate_handle(self.context.owner)?;
		if self.impact_effect.is_some() {
			return Ok(());
		}
		self.actions.push(SimulationAction::Despawn {
			handle: self.context.owner.clone(),
		})
	}
}

#[derive(Clone)]
struct Instance {
	owner: RuntimeEntityHandle,
	instance: Box<dyn ObjectScript>,
	started: bool,
	references: Arc<BTreeMap<String, RuntimeEntityHandle>>,
	write_owner_transform: bool,
	receive_local_actions: bool,
	sensors: BTreeSet<EntityKey>,
}

impl Instance {
	fn prepare(
		world: &RuntimeWorld,
		lifecycle: &RuntimeLifecycle,
		entity: &EntityData,
		attachment: &ScriptComponent,
		descriptor: &ScriptDescriptor,
		instantiate: &ScriptConstructor,
	) -> Result<Self, ScriptIssue> {
		descriptor.validate_attachment(
			entity,
			&attachment.settings,
			|key| {
				world
					.entity_index(key)
					.map(|index| &world.data().entities[index])
			},
			&world.data().bindings,
			|_| false,
		)?;
		let invalid = |message: &str| ScriptIssue::InvalidConfiguration(message.into());
		let mut references = BTreeMap::new();
		let mut sensors = BTreeSet::new();
		for field in &descriptor.references {
			let Some(target) = attachment
				.settings
				.references
				.get(&field.key)
				.and_then(|reference| reference.target_key(&world.data().bindings))
			else {
				// Required unresolved references were rejected by the attachment validator.
				continue;
			};
			let handle = lifecycle
				.handle(target)
				.ok_or_else(|| invalid("Script reference runtime handle is missing"))?;
			references.insert(field.key.clone(), handle);
			if field.requires == ScriptReferenceKind::TriggerCollider {
				sensors.insert(target.clone());
			}
		}
		Ok(Self {
			owner: lifecycle
				.handle(&entity.key)
				.ok_or_else(|| invalid("Script owner runtime handle is missing"))?,
			instance: instantiate(&attachment.settings)
				.map_err(ScriptIssue::InvalidConfiguration)?,
			started: false,
			references: Arc::new(references),
			write_owner_transform: descriptor.write_owner_transform,
			receive_local_actions: descriptor.receive_local_actions,
			sensors,
		})
	}

	fn stop(mut self) {
		if self.started {
			self.instance.on_stop();
		}
	}
}

type ScriptBindings = Arc<BTreeMap<String, ProjectScriptBinding>>;

/// A validated candidate can load first-use scripts without borrowing the live session.
pub struct RuntimeSpawnResources {
	document: SceneData,
	first_spawned: usize,
	bindings: ScriptBindings,
}

impl RuntimeSpawnResources {
	pub fn prepare(self) -> Result<SceneData, String> {
		for entity in &self.document.entities[self.first_spawned..] {
			for attachment in entity.scripts.iter().filter(|script| script.enabled) {
				registration_for(&self.bindings, attachment)
					.map_err(|error| error.at_attachment(&entity.key, &attachment.id))?;
			}
		}
		Ok(self.document)
	}
}

impl super::SimulationSession {
	pub fn runtime_spawn_resources(
		&self,
		prepared: &crate::runtime_lifecycle::PreparedRuntimeSpawn,
	) -> Result<RuntimeSpawnResources, String> {
		let document = self.runtime_spawn_document(prepared)?;
		Ok(RuntimeSpawnResources {
			first_spawned: self.world.data().entities.len(),
			document,
			bindings: self.object_scripts.registrations.clone(),
		})
	}
}

fn registration_for<'a>(
	bindings: &'a ScriptBindings,
	attachment: &ScriptComponent,
) -> Result<&'a ProjectScriptRegistration, ScriptIssue> {
	let id = &attachment.settings.script_id;
	bindings
		.get(id)
		.ok_or_else(|| ScriptIssue::MissingRegistration(id.clone()))?
		.resolve()
		.map_err(ScriptIssue::InvalidConfiguration)
}

#[derive(Clone, Default)]
pub(super) struct ObjectScripts {
	registrations: ScriptBindings,
	active: BTreeMap<(EntityKey, ComponentId), Instance>,
	subscribers: Arc<BTreeMap<EntityKey, BTreeSet<(EntityKey, ComponentId)>>>,
	pending: BTreeMap<(EntityKey, ComponentId), Vec<ObjectScriptTrigger>>,
	local_owner: Option<RuntimeEntityHandle>,
	held_local_actions: BTreeSet<String>,
}

impl ObjectScripts {
	pub fn prepare(
		world: &RuntimeWorld,
		lifecycle: &RuntimeLifecycle,
		registrations: &[ObjectScriptRegistration],
		project: &[ProjectScriptBinding],
	) -> Result<Self, String> {
		let mut scripts = Self::default();
		for registration in registrations
			.iter()
			.map(|registration| ProjectScriptRegistration {
				descriptor: (registration.descriptor)(),
				instantiate: Arc::new(registration.instantiate),
			})
			.map(ProjectScriptBinding::ready)
			.chain(project.iter().cloned())
		{
			if Arc::make_mut(&mut scripts.registrations)
				.insert(registration.id.clone(), registration)
				.is_some()
			{
				return Err("Duplicate object script registration".into());
			}
		}
		scripts.admit(world, lifecycle, &world.data().entities)?;
		Ok(scripts)
	}

	pub fn admit(
		&mut self,
		world: &RuntimeWorld,
		lifecycle: &RuntimeLifecycle,
		entities: &[EntityData],
	) -> Result<(), String> {
		for entity in entities {
			for attachment in entity
				.scripts
				.iter()
				.filter(|attachment| attachment.enabled)
			{
				if self.active.len() >= MAX_ACTIVE_SCRIPTS {
					return Err("Active object script count exceeds its limit".into());
				}
				let address = (entity.key.clone(), attachment.id.clone());
				let prepare = || {
					let registration = registration_for(&self.registrations, attachment)?;
					Instance::prepare(
						world,
						lifecycle,
						entity,
						attachment,
						&registration.descriptor,
						registration.instantiate.as_ref(),
					)
				};
				let instance =
					prepare().map_err(|error| error.at_attachment(&entity.key, &attachment.id))?;
				for sensor in &instance.sensors {
					Arc::make_mut(&mut self.subscribers)
						.entry(sensor.clone())
						.or_default()
						.insert(address.clone());
				}
				self.active.insert(address, instance);
			}
		}
		Ok(())
	}

	pub fn needs_tick(&self, input: &InputFrame) -> bool {
		!self.pending.is_empty()
			|| self
				.held_local_actions
				.iter()
				.any(|id| !input.action_held(id))
			|| self
				.active
				.values()
				.any(|instance| !instance.started || instance.instance.needs_update())
	}

	/// Stage directed edges for the following fixed step and the same candidate commit.
	pub fn stage_triggers(
		&mut self,
		lifecycle: &RuntimeLifecycle,
		events: &[TriggerEvent],
	) -> Result<(), String> {
		let mut deliveries = 0;
		for event in events {
			let Some(targets) = self.subscribers.get(&event.sensor) else {
				continue;
			};
			let (Some(sensor), Some(other)) = (
				lifecycle.handle(&event.sensor),
				lifecycle.handle(&event.other),
			) else {
				continue;
			};
			let edge = ObjectScriptTrigger {
				sensor,
				other,
				phase: event.phase,
			};
			for address in targets {
				if deliveries == MAX_TRIGGER_DELIVERIES_PER_STEP {
					return Err("Script trigger delivery budget exceeded".into());
				}
				self.pending
					.entry(address.clone())
					.or_default()
					.push(edge.clone());
				deliveries += 1;
			}
		}
		Ok(())
	}

	pub(super) fn plan_tick(
		&mut self,
		world: &RuntimeWorld,
		lifecycle: &RuntimeLifecycle,
		step: ObjectScriptTick<'_>,
		actions: &mut ActionWriter<'_>,
	) -> Result<(), String> {
		let ObjectScriptTick {
			tick,
			step_seconds,
			input,
			local_owner,
		} = step;
		let local_owner = local_owner
			.and_then(|key| lifecycle.handle(key))
			.filter(|owner| {
				self.active
					.values()
					.any(|state| state.receive_local_actions && state.owner == *owner)
			});
		if self.local_owner != local_owner {
			self.held_local_actions.clear();
			self.local_owner = local_owner;
		}
		let held: BTreeSet<String> = if self.local_owner.is_some() {
			input.game_actions.ids.iter().cloned().collect()
		} else {
			BTreeSet::new()
		};
		let mut presses: Vec<_> = if self.local_owner.is_some() {
			input.action_presses.iter().map(String::as_str).collect()
		} else {
			Vec::new()
		};
		presses.sort_unstable();
		let mut releases: BTreeSet<_> = self
			.held_local_actions
			.difference(&held)
			.map(String::as_str)
			.collect();
		releases.extend(presses.iter().copied().filter(|id| !held.contains(*id)));
		let pending = std::mem::take(&mut self.pending);
		for (address, state) in &mut self.active {
			let (key, attachment) = address;
			let context = ObjectScriptContext {
				world,
				lifecycle,
				owner: &state.owner,
				references: &state.references,
				tick,
				step_seconds,
			};
			let mut commands = ObjectScriptCommands {
				context: &context,
				actions,
				write_owner_transform: state.write_owner_transform,
				impact_effect: None,
			};
			let error = |hook: &str, cause| {
				format!(
					"Object {} Script {} {hook}: {cause}",
					key.as_str(),
					attachment.as_str()
				)
			};
			if !state.started {
				state
					.instance
					.on_start(&context, &mut commands)
					.map_err(|cause| error("on_start", cause))?;
				state.started = true;
			}
			if let Some(events) = pending.get(address) {
				for event in events {
					if lifecycle.validate_handle(&event.sensor).is_ok()
						&& lifecycle.validate_handle(&event.other).is_ok()
					{
						state
							.instance
							.on_trigger(&context, event, &mut commands)
							.map_err(|cause| error("on_trigger", cause))?;
					}
				}
			}
			if state.receive_local_actions && Some(&state.owner) == self.local_owner.as_ref() {
				for event in presses
					.iter()
					.map(|&id| ObjectScriptAction { id, pressed: true })
					.chain(
						releases
							.iter()
							.map(|&id| ObjectScriptAction { id, pressed: false }),
					) {
					state
						.instance
						.on_action(&context, event, &mut commands)
						.map_err(|cause| error("on_action", cause))?;
				}
			}
			if state.instance.needs_update() {
				state
					.instance
					.on_fixed_update(&context, &mut commands)
					.map_err(|cause| error("on_fixed_update", cause))?;
			}
		}
		self.held_local_actions = held;
		Ok(())
	}

	pub(super) fn plan_hit(
		&mut self,
		world: &RuntimeWorld,
		lifecycle: &RuntimeLifecycle,
		step: ProjectileHookStep,
		hit: &ProjectileHit,
		actions: &mut ActionWriter<'_>,
	) -> Result<Option<ParticleBurstSettings>, String> {
		let mut effect = None;
		for ((key, attachment), state) in &mut self.active {
			if state.owner != hit.projectile || !state.started {
				continue;
			}
			let context = ObjectScriptContext {
				world,
				lifecycle,
				owner: &state.owner,
				references: &state.references,
				tick: step.tick,
				step_seconds: step.step_seconds,
			};
			let mut commands = ObjectScriptCommands {
				context: &context,
				actions,
				write_owner_transform: state.write_owner_transform,
				impact_effect: Some(&mut effect),
			};
			state
				.instance
				.on_hit(&context, hit, &mut commands)
				.map_err(|cause| {
					format!(
						"Object {} Script {} on_hit: {cause}",
						key.as_str(),
						attachment.as_str()
					)
				})?;
		}
		Ok(effect)
	}

	pub(super) fn plan_destroy(
		&mut self,
		world: &RuntimeWorld,
		lifecycle: &RuntimeLifecycle,
		step: ProjectileHookStep,
		keys: &HashSet<EntityKey>,
	) -> Result<(), String> {
		for ((key, attachment), state) in &mut self.active {
			if !keys.contains(key) || !state.started {
				continue;
			}
			let context = ObjectScriptContext {
				world,
				lifecycle,
				owner: &state.owner,
				references: &state.references,
				tick: step.tick,
				step_seconds: step.step_seconds,
			};
			state.instance.on_destroy(&context).map_err(|cause| {
				format!(
					"Object {} Script {} on_destroy: {cause}",
					key.as_str(),
					attachment.as_str()
				)
			})?;
		}
		Ok(())
	}

	pub fn prune(&mut self, lifecycle: &RuntimeLifecycle, retirement: &mut Self) {
		let removed = self
			.active
			.iter()
			.filter(|(_, state)| lifecycle.validate_handle(&state.owner).is_err())
			.map(|(address, _)| address.clone())
			.collect::<Vec<_>>();
		for address in removed {
			if let Some(instance) = self.active.remove(&address) {
				for sensor in &instance.sensors {
					let subscribers = Arc::make_mut(&mut self.subscribers);
					if let Some(listeners) = subscribers.get_mut(sensor) {
						listeners.remove(&address);
						if listeners.is_empty() {
							subscribers.remove(sensor);
						}
					}
				}
				self.pending.remove(&address);
				retirement.active.insert(address, instance);
			}
		}
	}

	pub fn stop(&mut self) {
		for (_, state) in std::mem::take(&mut self.active) {
			state.stop();
		}
	}
}
