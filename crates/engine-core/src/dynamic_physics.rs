//! Fixed-step rigid bodies, collision shapes and hinge constraints.
mod geometry;

use crate::{EntityKey, Transform, collider::ColliderInteraction, collision::InteractionMatrix};
use rapier3d::prelude::{
	ImpulseJointHandle, PairFilterContext, PhysicsHooks, PhysicsWorld, Pose, RevoluteJointBuilder,
	RigidBody, RigidBodyBuilder, RigidBodyHandle, Rotation, SolverFlags, Vector,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, f32::consts::PI, fmt};

use geometry::ShapeBudget;
pub use geometry::{RigidGeometry, RigidShape};

const MAX_BODIES: usize = 2_048;
const MAX_HINGES: usize = 1_024;
const MAX_SUBSTEP: f32 = 1.0 / 60.0;
const MAX_POSITION: f32 = 1_000_000.0;
const MAX_SPEED: f32 = 10_000.0;
const MAX_GRAVITY: f32 = 1_000.0;

/// A world dedicated to one simulation instance. Keep it alive across ticks.
pub struct DynamicPhysics {
	world: PhysicsWorld,
	bodies: BTreeMap<EntityKey, BodyEntry>,
	hinges: BTreeMap<(EntityKey, EntityKey), ImpulseJointHandle>,
	interactions: InteractionMatrix,
	budget: ShapeBudget,
	dynamic_bodies: usize,
	kinematic_targets: usize,
	failed: bool,
}

#[derive(Clone)]
struct BodyEntry {
	handle: RigidBodyHandle,
	budget: ShapeBudget,
	kinematic_target: Option<Pose>,
}

struct InteractionHooks(InteractionMatrix);

/// Pose in world meters or body-local meters, with XYZW quaternion rotation.
/// Scale belongs in the geometry dimensions or the mesh vertices.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RigidBodyPose {
	pub translation: [f32; 3],
	pub rotation: [f32; 4],
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RigidBodyKind {
	Fixed,
	#[default]
	Dynamic,
	Kinematic,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RigidBodySettings {
	pub body_type: RigidBodyKind,
	pub mass: f32,
	pub gravity_scale: f32,
	pub friction: f32,
	pub restitution: f32,
	pub linear_damping: f32,
	pub angular_damping: f32,
	pub initial_linear_velocity: [f32; 3],
	pub initial_angular_velocity: [f32; 3],
	/// Extend automatic fixed-geometry sweeps to kinematic and ordinary dynamic targets.
	/// Two bodies with this mode enabled do not sweep against each other.
	pub continuous_collision: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RigidBodyDescriptor {
	pub entity: EntityKey,
	pub pose: RigidBodyPose,
	pub settings: RigidBodySettings,
	pub shapes: Vec<RigidShape>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RigidBodyState {
	pub pose: RigidBodyPose,
	pub linear_velocity: [f32; 3],
	pub angular_velocity: [f32; 3],
	pub sleeping: bool,
}

/// A hinge constrains two body-local anchor points to one pivot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HingeDescriptor {
	pub body1: EntityKey,
	pub body2: EntityKey,
	pub local_anchor1: [f32; 3],
	pub local_anchor2: [f32; 3],
	/// Direction expressed in each body's local frame. Both axes must align in world space.
	pub local_axis: [f32; 3],
	pub limits: Option<[f32; 2]>,
	pub motor: Option<HingeMotor>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HingeMotor {
	pub target_angle: f32,
	pub stiffness: f32,
	pub damping: f32,
	pub max_force: f32,
}

impl DynamicPhysics {
	pub fn new(gravity: [f32; 3]) -> Result<Self, String> {
		Self::with_interaction_matrix(gravity, InteractionMatrix::ALLOW_ALL)
	}

	pub fn with_interaction_matrix(
		gravity: [f32; 3],
		interactions: InteractionMatrix,
	) -> Result<Self, String> {
		let mut world = PhysicsWorld::new();
		world.gravity = checked_vector("gravity", gravity, MAX_GRAVITY)?;
		world.integration_parameters.max_ccd_substeps = 4;
		Ok(Self {
			world,
			bodies: BTreeMap::new(),
			hinges: BTreeMap::new(),
			interactions,
			budget: ShapeBudget::default(),
			dynamic_bodies: 0,
			kinematic_targets: 0,
			failed: false,
		})
	}

	/// A scene with only fixed collision has no motion to integrate.
	pub fn needs_step(&self) -> bool {
		self.dynamic_bodies != 0 || self.kinematic_targets != 0
	}

	/// Insert a whole body atomically. Each shape has its own local pose and filters.
	/// Insert authored bodies in a stable order for reproducible simulations.
	pub fn add_body(&mut self, descriptor: RigidBodyDescriptor) -> Result<(), String> {
		let RigidBodyDescriptor {
			entity,
			pose,
			settings,
			shapes,
		} = descriptor;
		entity.validate()?;
		if self.bodies.contains_key(&entity) {
			return Err(format!("Rigid body {} already exists", entity.as_str()));
		}
		if self.bodies.len() == MAX_BODIES {
			return Err(format!("Rigid physics supports up to {MAX_BODIES} bodies"));
		}
		let body = settings.builder()?.pose(pose.checked()?);
		let budget = ShapeBudget::for_body(&shapes)?;
		self.budget.check_room(budget)?;
		let use_project_filter = self.interactions != InteractionMatrix::ALLOW_ALL;
		let colliders = geometry::build_shapes(shapes, settings, use_project_filter)?;
		let handle = self.world.insert_body(body);
		for collider in colliders {
			self.world.insert_collider(collider, Some(handle));
		}
		self.world.bodies[handle].recompute_mass_properties_from_colliders(&self.world.colliders);
		self.bodies.insert(
			entity,
			BodyEntry {
				handle,
				budget,
				kinematic_target: None,
			},
		);
		self.budget.add(budget);
		self.dynamic_bodies += usize::from(settings.body_type == RigidBodyKind::Dynamic);
		Ok(())
	}

	pub fn remove_body(&mut self, entity: &EntityKey) -> bool {
		let Some(entry) = self.bodies.remove(entity) else {
			return false;
		};
		self.dynamic_bodies -= usize::from(self.world.bodies[entry.handle].is_dynamic());
		self.kinematic_targets -= usize::from(entry.kinematic_target.is_some());
		self.world.remove_body(entry.handle);
		self.hinges
			.retain(|(body1, body2), _| body1 != entity && body2 != entity);
		self.budget.remove(entry.budget);
		true
	}

	pub fn add_hinge(&mut self, hinge: HingeDescriptor) -> Result<(), String> {
		let key = hinge_key(&hinge.body1, &hinge.body2);
		if hinge.body1 == hinge.body2 || self.hinges.contains_key(&key) {
			return Err("A hinge requires two distinct bodies without an existing hinge".into());
		}
		if self.hinges.len() == MAX_HINGES {
			return Err(format!("Rigid physics supports up to {MAX_HINGES} hinges"));
		}
		let first = self.body_entry(&hinge.body1)?.handle;
		let second = self.body_entry(&hinge.body2)?.handle;
		let builder = hinge.builder(&self.world.bodies[first], &self.world.bodies[second])?;
		let handle = self.world.insert_impulse_joint(first, second, builder);
		self.hinges.insert(key, handle);
		Ok(())
	}

	pub fn remove_hinge(&mut self, body1: &EntityKey, body2: &EntityKey) -> bool {
		let Some(handle) = self.hinges.remove(&hinge_key(body1, body2)) else {
			return false;
		};
		self.world.remove_impulse_joint(handle);
		true
	}

	/// Advance one fixed engine tick. Longer ticks use up to 60 solver substeps.
	/// A kinematic target is reached at the end of the tick and then held.
	pub fn step(&mut self, fixed_seconds: f32) -> Result<(), String> {
		if !fixed_seconds.is_finite() || !(0.001..=1.0).contains(&fixed_seconds) {
			return Err("Rigid physics tick must be finite and between 1 ms and 1 s".into());
		}
		if self.failed {
			return Err("Rigid physics must be rebuilt after a non-finite solver result".into());
		}
		let segments = (fixed_seconds / MAX_SUBSTEP).ceil() as u32;
		let mut paths = Vec::with_capacity(self.kinematic_targets);
		if self.kinematic_targets != 0 {
			paths.extend(self.bodies.values_mut().filter_map(|entry| {
				let target = entry.kinematic_target.take()?;
				let start = *self.world.bodies[entry.handle].position();
				Some((entry.handle, start, target))
			}));
			self.kinematic_targets = 0;
		}
		self.world.integration_parameters.dt = fixed_seconds / segments as f32;
		let hooks = InteractionHooks(self.interactions);
		for segment in 1..=segments {
			let blend = segment as f32 / segments as f32;
			for (handle, start, target) in &paths {
				let pose = Pose::from_parts(
					start.translation.lerp(target.translation, blend),
					start.rotation.slerp(target.rotation, blend),
				);
				self.world.bodies[*handle].set_next_kinematic_position(pose);
			}
			self.world.step_with_events(&hooks, &());
			if !self.world.quarantine().is_empty() {
				self.failed = true;
				return Err("Rigid physics produced a non-finite solver result".into());
			}
		}
		Ok(())
	}

	pub fn state(&self, entity: &EntityKey) -> Option<RigidBodyState> {
		let entry = self.bodies.get(entity)?;
		let body = &self.world.bodies[entry.handle];
		Some(RigidBodyState {
			pose: RigidBodyPose {
				translation: body.translation().to_array(),
				rotation: body.rotation().to_array(),
			},
			linear_velocity: body.linvel().to_array(),
			angular_velocity: body.angvel().to_array(),
			sleeping: body.is_sleeping(),
		})
	}

	pub fn set_linear_velocity(
		&mut self,
		entity: &EntityKey,
		velocity: [f32; 3],
	) -> Result<(), String> {
		let velocity = checked_vector("linear velocity", velocity, MAX_SPEED)?;
		self.dynamic_body_mut(entity)?.set_linvel(velocity, true);
		Ok(())
	}

	pub fn apply_impulse(&mut self, entity: &EntityKey, impulse: [f32; 3]) -> Result<(), String> {
		let impulse = checked_vector("linear impulse", impulse, MAX_SPEED)?;
		self.dynamic_body_mut(entity)?.apply_impulse(impulse, true);
		Ok(())
	}

	pub fn set_kinematic_pose(
		&mut self,
		entity: &EntityKey,
		pose: RigidBodyPose,
	) -> Result<(), String> {
		let target = pose.checked()?;
		let entry = self
			.bodies
			.get_mut(entity)
			.ok_or_else(|| format!("Unknown rigid body {}", entity.as_str()))?;
		if !self.world.bodies[entry.handle].is_kinematic() {
			return Err("Kinematic targets require a kinematic body".into());
		}
		self.kinematic_targets += usize::from(entry.kinematic_target.replace(target).is_none());
		Ok(())
	}

	fn body_entry(&self, entity: &EntityKey) -> Result<&BodyEntry, String> {
		self.bodies
			.get(entity)
			.ok_or_else(|| format!("Unknown rigid body {}", entity.as_str()))
	}

	fn dynamic_body_mut(&mut self, entity: &EntityKey) -> Result<&mut RigidBody, String> {
		let handle = self.body_entry(entity)?.handle;
		let body = &mut self.world.bodies[handle];
		if body.is_dynamic() {
			Ok(body)
		} else {
			Err("Velocity and impulses require a dynamic body".into())
		}
	}
}

impl Clone for DynamicPhysics {
	/// Snapshot fixed-step state for an independent simulation transaction.
	fn clone(&self) -> Self {
		let world = &self.world;
		Self {
			world: PhysicsWorld {
				gravity: world.gravity,
				integration_parameters: world.integration_parameters,
				islands: world.islands.clone(),
				broad_phase: world.broad_phase.clone(),
				narrow_phase: world.narrow_phase.clone(),
				bodies: world.bodies.clone(),
				colliders: world.colliders.clone(),
				impulse_joints: world.impulse_joints.clone(),
				multibody_joints: world.multibody_joints.clone(),
				soft_bodies: world.soft_bodies.clone(),
				// The collision, physics and CCD pipelines are temporary solver workspace.
				..PhysicsWorld::new()
			},
			bodies: self.bodies.clone(),
			hinges: self.hinges.clone(),
			interactions: self.interactions,
			budget: self.budget,
			dynamic_bodies: self.dynamic_bodies,
			kinematic_targets: self.kinematic_targets,
			failed: self.failed,
		}
	}
}

impl fmt::Debug for DynamicPhysics {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		formatter
			.debug_struct("DynamicPhysics")
			.field("body_count", &self.bodies.len())
			.field("hinge_count", &self.hinges.len())
			.field("failed", &self.failed)
			.finish_non_exhaustive()
	}
}

impl RigidBodyPose {
	pub const IDENTITY: Self = Self {
		translation: [0.0; 3],
		rotation: [0.0, 0.0, 0.0, 1.0],
	};

	pub fn from_transform(transform: &Transform) -> Self {
		let [x, y, z] = transform.rotation;
		Self {
			translation: transform.position,
			rotation: Rotation::from_euler(glam::EulerRot::XYZ, x, y, z).to_array(),
		}
	}

	/// Copy the simulated pose while preserving the entity's authored scale.
	pub fn write_transform(self, transform: &mut Transform) {
		let rotation = Rotation::from_array(self.rotation);
		let (x, y, z) = rotation.to_euler(glam::EulerRot::XYZ);
		transform.position = self.translation;
		transform.rotation = [x, y, z];
	}

	fn checked(self) -> Result<Pose, String> {
		let translation = checked_vector("pose translation", self.translation, MAX_POSITION)?;
		let rotation = Rotation::from_array(self.rotation);
		if !rotation.is_finite() || (rotation.length_squared() - 1.0).abs() > 0.001 {
			return Err(
				"Rigid body rotation must be a finite unit quaternion in XYZW order".into(),
			);
		}
		Ok(Pose::from_parts(translation, rotation.normalize()))
	}
}

impl Default for RigidBodyPose {
	fn default() -> Self {
		Self::IDENTITY
	}
}

impl Default for RigidBodySettings {
	fn default() -> Self {
		Self {
			body_type: RigidBodyKind::Dynamic,
			mass: 1.0,
			gravity_scale: 1.0,
			friction: 0.6,
			restitution: 0.0,
			linear_damping: 0.0,
			angular_damping: 0.0,
			initial_linear_velocity: [0.0; 3],
			initial_angular_velocity: [0.0; 3],
			continuous_collision: false,
		}
	}
}

impl RigidBodySettings {
	pub fn validate(self) -> Result<(), String> {
		self.builder().map(|_| ())
	}

	fn builder(self) -> Result<RigidBodyBuilder, String> {
		checked_range("mass", self.mass, 0.001, 100_000.0)?;
		checked_range("gravity scale", self.gravity_scale, -10.0, 10.0)?;
		checked_range("friction", self.friction, 0.0, 4.0)?;
		checked_range("restitution", self.restitution, 0.0, 1.0)?;
		checked_range("linear damping", self.linear_damping, 0.0, 100.0)?;
		checked_range("angular damping", self.angular_damping, 0.0, 100.0)?;
		let linear_velocity = checked_vector(
			"initial linear velocity",
			self.initial_linear_velocity,
			MAX_SPEED,
		)?;
		let angular_velocity = checked_vector(
			"initial angular velocity",
			self.initial_angular_velocity,
			MAX_SPEED,
		)?;
		let builder = match self.body_type {
			RigidBodyKind::Fixed => RigidBodyBuilder::fixed(),
			RigidBodyKind::Dynamic => RigidBodyBuilder::dynamic()
				.linvel(linear_velocity)
				.angvel(angular_velocity)
				.ccd_enabled(self.continuous_collision),
			RigidBodyKind::Kinematic => RigidBodyBuilder::kinematic_position_based(),
		};
		Ok(builder
			.gravity_scale(self.gravity_scale)
			.linear_damping(self.linear_damping)
			.angular_damping(self.angular_damping))
	}
}

impl HingeDescriptor {
	fn builder(
		&self,
		first: &RigidBody,
		second: &RigidBody,
	) -> Result<RevoluteJointBuilder, String> {
		if !first.is_dynamic() && !second.is_dynamic() {
			return Err("At least one hinge participant must be dynamic".into());
		}
		let first_anchor = checked_vector("first hinge anchor", self.local_anchor1, MAX_POSITION)?;
		let second_anchor =
			checked_vector("second hinge anchor", self.local_anchor2, MAX_POSITION)?;
		let axis = checked_vector("hinge axis", self.local_axis, 1.0)?
			.try_normalize()
			.ok_or("Hinge axis must be nonzero")?;
		if first
			.position()
			.transform_point(first_anchor)
			.distance(second.position().transform_point(second_anchor))
			> 0.05
		{
			return Err("Hinge anchors must start within 5 cm of the same world position".into());
		}
		if (*first.rotation() * axis).dot(*second.rotation() * axis) < 0.999 {
			return Err("Hinge axes must align in world space".into());
		}
		let mut builder = RevoluteJointBuilder::new(axis)
			.local_anchor1(first_anchor)
			.local_anchor2(second_anchor)
			.contacts_enabled(false);
		let [minimum, maximum] = self.limits.unwrap_or([-PI, PI]);
		checked_range("minimum hinge angle", minimum, -PI, PI)?;
		checked_range("maximum hinge angle", maximum, minimum, PI)?;
		if self.limits.is_some() {
			builder = builder.limits([minimum, maximum]);
		}
		if let Some(motor) = self.motor {
			checked_range("target hinge angle", motor.target_angle, minimum, maximum)?;
			checked_range("hinge stiffness", motor.stiffness, 0.0, 100_000.0)?;
			checked_range("hinge damping", motor.damping, 0.0, 100_000.0)?;
			checked_range("hinge motor force", motor.max_force, 0.0, 100_000.0)?;
			builder = builder
				.motor_position(motor.target_angle, motor.stiffness, motor.damping)
				.motor_max_force(motor.max_force);
		}
		Ok(builder)
	}
}

impl PhysicsHooks for InteractionHooks {
	fn filter_contact_pair(&self, context: &PairFilterContext<'_>) -> Option<SolverFlags> {
		let dynamic = [context.rigid_body1, context.rigid_body2]
			.into_iter()
			.flatten()
			.any(|handle| context.bodies[handle].is_dynamic());
		(dynamic && self.filter_intersection_pair(context))
			.then_some(SolverFlags::COMPUTE_RIGID_IMPULSES)
	}

	fn filter_intersection_pair(&self, context: &PairFilterContext<'_>) -> bool {
		let first = context.colliders[context.collider1].user_data;
		let second = context.colliders[context.collider2].user_data;
		self.0
			.allows_pair(decode_interaction(first), decode_interaction(second))
	}
}

fn hinge_key(first: &EntityKey, second: &EntityKey) -> (EntityKey, EntityKey) {
	if first < second {
		(first.clone(), second.clone())
	} else {
		(second.clone(), first.clone())
	}
}

fn encode_interaction(interaction: ColliderInteraction) -> u128 {
	(u128::from(interaction.layers) << 32) | u128::from(interaction.mask)
}

fn decode_interaction(bits: u128) -> ColliderInteraction {
	ColliderInteraction {
		sensor: false,
		layers: (bits >> 32) as u32,
		mask: bits as u32,
	}
}

fn checked_range(label: &str, value: f32, minimum: f32, maximum: f32) -> Result<(), String> {
	if (minimum..=maximum).contains(&value) {
		Ok(())
	} else {
		Err(format!(
			"Rigid physics {label} must be between {minimum} and {maximum}"
		))
	}
}

fn checked_vector(label: &str, values: [f32; 3], limit: f32) -> Result<Vector, String> {
	if values.iter().all(|value| (-limit..=limit).contains(value)) {
		Ok(Vector::from_array(values))
	} else {
		Err(format!(
			"Rigid physics {label} components must be between {} and {limit}",
			-limit
		))
	}
}
