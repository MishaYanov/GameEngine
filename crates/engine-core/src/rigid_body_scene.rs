//! Binds a fixed-step rigid-body world to authored scene roots.

use crate::{
	EntityKey, SceneData,
	collider::{ColliderData, ColliderPart, CompoundData},
	collision::{CollisionWorld, InteractionMatrix},
	dynamic_physics::{
		DynamicPhysics, HingeDescriptor, RigidBodyDescriptor, RigidBodyKind, RigidBodyPose,
		RigidBodySettings, RigidBodyState, RigidGeometry, RigidShape,
	},
	project::ProjectData,
	scene_catalog::SceneId,
	scene_data::EntityData,
	world::{ChangeAccumulator, RuntimeWorld, WorldChange},
};
use glam::{EulerRot, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::{
	collections::{HashMap, HashSet},
	sync::Arc,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScenePhysics {
	pub scene_id: SceneId,
	pub gravity: [f32; 3],
	pub bodies: Vec<SceneRigidBody>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub hinges: Vec<HingeDescriptor>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneRigidBody {
	pub entity: EntityKey,
	pub settings: RigidBodySettings,
}

const MAX_SCENES: usize = 64;
const MAX_BODIES: usize = 128;
const MAX_SHAPES: usize = 256;

#[derive(Clone)]
pub(crate) struct BoundPhysics {
	simulation: DynamicPhysics,
	bodies: Arc<[BoundBody]>,
}

struct BoundBody {
	entry: SceneRigidBody,
	initial_collider: ColliderData,
	initial_scale: [f32; 3],
}

pub(crate) fn validate_bindings(project: &ProjectData) -> Result<(), String> {
	if !project.rigid_body_scenes.is_empty() && project.fixed_hz < 30 {
		return Err("Rigid body scenes require a project rate of at least 30 Hz".into());
	}
	if project.rigid_body_scenes.len() > MAX_SCENES {
		return Err("Project exceeds 64 rigid body scenes".into());
	}
	let mut scenes = HashSet::new();
	for scene in &project.rigid_body_scenes {
		project
			.scenes
			.get(&scene.scene_id)
			.map_err(|error| error.to_string())?;
		if !scenes.insert(&scene.scene_id) {
			return Err("Duplicate rigid body scene".into());
		}
		if scene.bodies.is_empty()
			|| scene.bodies.len() > MAX_BODIES
			|| scene.hinges.len() > MAX_BODIES
		{
			return Err(
				"A rigid body scene requires 1–128 bodies and supports up to 128 hinges".into(),
			);
		}
		if !scene
			.gravity
			.iter()
			.all(|value| value.is_finite() && value.abs() <= 1_000.0)
		{
			return Err("Each rigid body gravity axis must be between -1000 and 1000 m/s²".into());
		}
		let mut bodies = HashSet::new();
		for body in &scene.bodies {
			if !bodies.insert(&body.entity) {
				return Err(format!("Duplicate rigid body {}", body.entity.as_str()));
			}
			body.settings.validate()?;
		}
		for hinge in &scene.hinges {
			if hinge.body1 == hinge.body2
				|| !bodies.contains(&hinge.body1)
				|| !bodies.contains(&hinge.body2)
			{
				return Err("A hinge requires two distinct bodies in its rigid body scene".into());
			}
		}
	}
	Ok(())
}

pub(crate) fn validate_document(
	project: &ProjectData,
	id: &SceneId,
	scene: &SceneData,
) -> Result<(), String> {
	if let Some(settings) = find_scene(project, id) {
		let matrix = InteractionMatrix::compile(project.physics_layers.as_ref())?;
		prepare(settings, scene, matrix)?;
	}
	Ok(())
}

pub(crate) fn find_scene<'a>(project: &'a ProjectData, id: &SceneId) -> Option<&'a ScenePhysics> {
	project
		.rigid_body_scenes
		.iter()
		.find(|scene| &scene.scene_id == id)
}

pub(crate) fn prepare(
	settings: &ScenePhysics,
	scene: &SceneData,
	matrix: InteractionMatrix,
) -> Result<BoundPhysics, String> {
	let entities: HashMap<_, _> = scene
		.entities
		.iter()
		.map(|entity| (&entity.key, entity))
		.collect();
	let mut simulation = DynamicPhysics::with_interaction_matrix(settings.gravity, matrix)?;
	let mut bodies = Vec::with_capacity(settings.bodies.len());
	let mut shape_count = 0;
	for entry in &settings.bodies {
		let entity = entities
			.get(&entry.entity)
			.ok_or_else(|| format!("Rigid body entity {} does not exist", entry.entity.as_str()))?;
		let descriptor = body_descriptor(entry, entity)?;
		shape_count += descriptor.shapes.len();
		if shape_count > MAX_SHAPES {
			return Err(
				"A rigid body scene supports up to 256 collider shapes, including compound parts"
					.into(),
			);
		}
		simulation
			.add_body(descriptor)
			.map_err(|error| format!("Rigid body {}: {error}", entry.entity.as_str()))?;
		bodies.push(BoundBody {
			entry: entry.clone(),
			initial_collider: entity
				.collider
				.clone()
				.ok_or("Rigid body collider is missing")?,
			initial_scale: entity.transform.scale,
		});
	}
	for hinge in &settings.hinges {
		simulation.add_hinge(hinge.clone())?;
	}
	Ok(BoundPhysics {
		simulation,
		bodies: bodies.into(),
	})
}

impl BoundPhysics {
	pub(crate) fn needs_tick(&self) -> bool {
		self.simulation.needs_step()
	}

	pub(crate) fn state(&self, entity: &EntityKey) -> Option<RigidBodyState> {
		self.simulation.state(entity)
	}

	pub(crate) fn apply_impulse(
		&mut self,
		entity: &EntityKey,
		impulse: [f32; 3],
	) -> Result<(), String> {
		self.simulation.apply_impulse(entity, impulse)
	}

	pub(crate) fn step(
		&mut self,
		seconds: f32,
		world: &mut RuntimeWorld,
		collisions: &mut CollisionWorld,
		before: &mut HashMap<EntityKey, EntityData>,
		initial_matrix_updates: u64,
	) -> Result<WorldChange, String> {
		for body in self.bodies.iter() {
			let key = &body.entry.entity;
			let entity = bound_entity(world, key)?;
			if entity.parent.is_some()
				|| !entity.active
				|| !entity.collision_enabled
				|| entity.transform.scale != body.initial_scale
				|| entity.collider.as_ref() != Some(&body.initial_collider)
			{
				return Err(format!(
					"Rigid body {} changed its collision geometry during Play",
					key.as_str()
				));
			}
			let current = pose(entity);
			let solver = self
				.state(key)
				.ok_or("Rigid body is missing from the solver")?;
			match body.entry.settings.body_type {
				RigidBodyKind::Kinematic if !poses_match(current, solver.pose) => {
					self.simulation.set_kinematic_pose(key, current)?;
				}
				_ if !poses_match(current, solver.pose) => {
					return Err(format!(
						"Only the rigid body solver may move {} during Play",
						key.as_str()
					));
				}
				_ => {}
			}
		}
		self.simulation.step(seconds)?;
		let mut changes = ChangeAccumulator::default();
		for body in self
			.bodies
			.iter()
			.filter(|body| body.entry.settings.body_type == RigidBodyKind::Dynamic)
		{
			let key = &body.entry.entity;
			let entity = bound_entity(world, key)?;
			let state = self
				.state(key)
				.ok_or("Rigid body is missing from the solver")?;
			if poses_match(pose(entity), state.pose) {
				continue;
			}
			let mut transform = entity.transform.clone();
			transform.position = state.pose.translation;
			transform.rotation = scene_rotation(state.pose.rotation);
			before.entry(key.clone()).or_insert_with(|| entity.clone());
			let change = world.set_transform(key, transform)?;
			changes.merge(change);
			if world
				.matrix_updates()
				.saturating_sub(initial_matrix_updates)
				> crate::simulation_session::SimulationSession::MAX_MATRIX_UPDATES_PER_TICK
			{
				return Err("Rigid body matrix update budget exceeded".into());
			}
		}
		let changes = changes.finish();
		if !changes.is_empty() {
			collisions.synchronize(world, &changes)?;
		}
		Ok(changes)
	}
}

fn bound_entity<'a>(world: &'a RuntimeWorld, key: &EntityKey) -> Result<&'a EntityData, String> {
	world
		.entity_index(key)
		.map(|index| &world.data().entities[index])
		.ok_or_else(|| format!("Rigid body {} was removed during Play", key.as_str()))
}

fn poses_match(first: RigidBodyPose, second: RigidBodyPose) -> bool {
	let first_rotation = Quat::from_array(first.rotation);
	let mut second_rotation = Quat::from_array(second.rotation);
	if first_rotation.dot(second_rotation) < 0.0 {
		second_rotation = -second_rotation;
	}
	first.translation == second.translation
		&& (first_rotation - second_rotation).length_squared() <= 1.0e-12
}

fn body_descriptor(
	entry: &SceneRigidBody,
	entity: &EntityData,
) -> Result<RigidBodyDescriptor, String> {
	if entity.parent.is_some()
		|| entity.character_controller.is_some()
		|| entity.linked_prefab.is_some()
		|| !entity.active
		|| !entity.collision_enabled
		|| entity.terrain_tile.is_some()
		|| entity.water_surface.is_some()
	{
		return Err(format!(
			"Rigid body {} requires an active scene root with its own collider and transform",
			entry.entity.as_str()
		));
	}
	let collider = entity
		.collider
		.as_ref()
		.ok_or("A rigid body requires an enabled collider")?;
	let scale = Vec3::from_array(entity.transform.scale);
	let shapes = match collider {
		ColliderData::Compound(compound) => compound_shapes(compound, scale)?,
		_ => vec![primitive_shape(
			collider,
			scale,
			entry.settings.body_type,
			entity.transform.rotation,
		)?],
	};
	Ok(RigidBodyDescriptor {
		entity: entry.entity.clone(),
		pose: pose(entity),
		settings: entry.settings,
		shapes,
	})
}

fn primitive_shape(
	collider: &ColliderData,
	scale: Vec3,
	kind: RigidBodyKind,
	rotation: [f32; 3],
) -> Result<RigidShape, String> {
	let (geometry, offset) = match collider {
		ColliderData::Box {
			half_extents,
			offset,
			..
		} if kind == RigidBodyKind::Fixed && rotation == [0.0; 3] => (
			RigidGeometry::Box {
				half_extents: (scale.abs() * Vec3::from_array(*half_extents)).to_array(),
			},
			*offset,
		),
		ColliderData::OrientedBox {
			half_extents,
			offset,
			..
		} => (
			RigidGeometry::Box {
				half_extents: (scale.abs() * Vec3::from_array(*half_extents)).to_array(),
			},
			*offset,
		),
		ColliderData::Sphere { radius, offset, .. } => (
			RigidGeometry::Sphere {
				radius: radius * scale.abs().max_element(),
			},
			*offset,
		),
		ColliderData::ConvexHull(hull) => (
			RigidGeometry::ConvexHull {
				vertices: hull
					.vertices
					.iter()
					.map(|&vertex| (scale * Vec3::from_array(vertex)).to_array())
					.collect(),
			},
			hull.offset,
		),
		ColliderData::StaticTriMesh(mesh) if kind == RigidBodyKind::Fixed => (
			RigidGeometry::StaticTriMesh {
				vertices: mesh
					.vertices
					.iter()
					.map(|&vertex| (scale * Vec3::from_array(vertex)).to_array())
					.collect(),
				triangles: mesh
					.indices
					.chunks_exact(3)
					.map(|index| [index[0], index[1], index[2]])
					.collect(),
			},
			mesh.offset,
		),
		_ => {
			return Err(
				"Use an Oriented Box, Sphere, Compound, or Convex Hull for a rigid body. Fixed bodies also accept unrotated boxes and static triangle meshes.".into(),
			);
		}
	};
	Ok(RigidShape {
		pose: RigidBodyPose {
			translation: (Vec3::from_array(offset) * scale).to_array(),
			rotation: Quat::IDENTITY.to_array(),
		},
		interaction: collider.interaction(),
		geometry,
	})
}

fn compound_shapes(compound: &CompoundData, scale: Vec3) -> Result<Vec<RigidShape>, String> {
	let translation = Vec3::from_array(compound.offset);
	compound.parts.iter().map(|part| {
		let (geometry, offset, rotation) = match *part {
			ColliderPart::OrientedBox { half_extents, offset, rotation } => {
				if rotation != [0.0; 3] && (scale.x <= 0.0 || scale.x != scale.y || scale.y != scale.z) {
					return Err("Rigid bodies with rotated compound parts require a positive uniform object scale".into());
				}
				(RigidGeometry::Box { half_extents: (scale.abs() * Vec3::from_array(half_extents)).to_array() }, offset, rotation)
			}
			ColliderPart::Sphere { radius, offset } => {
				(RigidGeometry::Sphere { radius: radius * scale.abs().max_element() }, offset, [0.0; 3])
			}
		};
		Ok(RigidShape {
			pose: RigidBodyPose {
				translation: ((translation + Vec3::from_array(offset)) * scale).to_array(),
				rotation: rotation_quaternion(rotation),
			},
			interaction: compound.interaction,
			geometry,
		})
	}).collect()
}

fn pose(entity: &EntityData) -> RigidBodyPose {
	RigidBodyPose {
		translation: entity.transform.position,
		rotation: rotation_quaternion(entity.transform.rotation),
	}
}

fn rotation_quaternion([x, y, z]: [f32; 3]) -> [f32; 4] {
	Quat::from_euler(EulerRot::XYZ, x, y, z)
		.normalize()
		.to_array()
}

fn scene_rotation(quaternion: [f32; 4]) -> [f32; 3] {
	// Use double precision for decomposition near the Euler singularity. A
	// rounded single-precision conversion can be interpreted as external movement.
	let (x, y, z) = Quat::from_array(quaternion)
		.as_dquat()
		.normalize()
		.to_euler(EulerRot::XYZ);
	[x as f32, y as f32, z as f32]
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn dynamic_pose_roundtrips_near_vertical_angles() {
		for pitch in [-std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2] {
			for step in -20..=20 {
				let pose = RigidBodyPose {
					translation: [0.0; 3],
					rotation: rotation_quaternion([-2.8, pitch + step as f32 * 1.0e-6, -1.5]),
				};
				let stored = RigidBodyPose {
					rotation: rotation_quaternion(scene_rotation(pose.rotation)),
					..pose
				};
				assert!(
					poses_match(pose, stored),
					"{pitch} {step}: {pose:?} {stored:?}"
				);
			}
		}
	}
}
