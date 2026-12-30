use super::*;
use crate::{
	runtime_lifecycle::{RuntimeEntityHandle, RuntimeLifecycle},
	scene_data::{CameraData, TransformData},
};
use glam::{Mat4, Quat, Vec3};

mod held;
pub use held::HeldGripPreview;

pub(super) struct CameraObstructionStep<'a> {
	pub(super) exclusions: &'a mut Option<CameraExclusions>,
	pub(super) collisions: &'a CollisionWorld,
	pub(super) budget: &'a mut usize,
}

#[derive(Clone)]
pub(super) struct CameraObjects {
	default: Option<RuntimeEntityHandle>,
	override_camera: Option<RuntimeEntityHandle>,
	pub(super) sequence_camera: Option<RuntimeEntityHandle>,
	pub(super) active: Option<RuntimeEntityHandle>,
	pub(super) pending_changes: WorldChange,
	held: Option<held::HeldMotion>,
	unavailable: bool,
}

impl CameraObjects {
	pub(super) fn new(world: &RuntimeWorld, lifecycle: &RuntimeLifecycle) -> Self {
		let default = world
			.data()
			.default_game_camera
			.as_ref()
			.and_then(|key| lifecycle.handle(key));
		Self {
			active: default.clone(),
			pending_changes: WorldChange::default(),
			held: None,
			default,
			override_camera: None,
			sequence_camera: None,
			unavailable: false,
		}
	}

	pub(super) fn needs_tick(&self) -> bool {
		self.held.is_some() || !self.pending_changes.is_empty()
	}

	/// Drive the runtime hierarchy from the final eye pose. This keeps nested
	/// meshes, lights, animation and emitters in the same space during Play.
	pub(super) fn place_first_person_children(
		&self,
		camera: &GameCameraController,
		world: &mut RuntimeWorld,
		collisions: &mut CollisionWorld,
		before: Option<&mut HashMap<EntityKey, EntityData>>,
	) -> Result<WorldChange, String> {
		let (Some(active), Some(rig)) = (&self.active, camera.first_person_state()) else {
			return Ok(WorldChange::default());
		};
		let index = world
			.entity_index(&active.key)
			.ok_or("Active camera is missing")?;
		if !world.has_children(index) {
			return Ok(WorldChange::default());
		}
		let mut ancestor = Some(&rig.target.key);
		while let Some(key) = ancestor {
			if *key == active.key {
				return Err("A first-person camera cannot drive its own target hierarchy".into());
			}
			ancestor = world
				.entity_index(key)
				.and_then(|i| world.data().entities[i].parent.as_ref());
		}
		let eye = camera.camera();
		let basis = Quat::from_rotation_y(-eye.yaw) * Quat::from_rotation_x(eye.pitch);
		let parent = world.parent_matrix(index)?;
		let entity = &world.data().entities[index];
		let original = entity.transform.clone();
		// Preserve inherited size, including mirrored parents. Reuse exact local
		// scale so repeated rotations cannot accumulate decomposition drift.
		let matrix = world.world_matrices()[index];
		let size = Vec3::new(
			matrix.x_axis.length(),
			matrix.y_axis.length(),
			matrix.z_axis.length(),
		);
		let desired = Mat4::from_scale_rotation_translation(size, basis, eye.position.into());
		let local =
			parent.inverse() * desired * Mat4::from_scale(Vec3::from_array(original.scale).recip());
		let mut transform = TransformData::from_matrix(local).map_err(|e| {
			format!("Cannot place first-person camera children under this parent: {e}")
		})?;
		transform.scale = original.scale;
		if transform == original {
			return Ok(WorldChange::default());
		}
		if let Some(before) = before {
			before
				.entry(active.key.clone())
				.or_insert_with(|| entity.clone());
		}
		let change = world.set_transform(&active.key, transform)?;
		if let Err(error) = collisions.synchronize(world, &change) {
			world.set_transform(&active.key, original)?;
			return Err(error);
		}
		Ok(change)
	}

	pub(super) fn projection(
		handle: &RuntimeEntityHandle,
		world: &RuntimeWorld,
		lifecycle: &RuntimeLifecycle,
	) -> Option<CameraData> {
		lifecycle.validate_handle(handle).ok()?;
		let index = world.entity_index(&handle.key)?;
		let camera = world.data().entities[index].camera.as_ref()?;
		if !camera.enabled {
			return None;
		}
		camera
			.settings
			.from_world_matrix(world.world_matrices()[index])
			.ok()
	}

	pub(super) fn stage_override(
		&mut self,
		target: Option<RuntimeEntityHandle>,
		world: &RuntimeWorld,
		lifecycle: &RuntimeLifecycle,
	) -> Result<(), String> {
		if let Some(handle) = &target
			&& Self::projection(handle, world, lifecycle).is_none()
		{
			return Err(
				"Runtime camera switch requires a live enabled Camera in this world".into(),
			);
		}
		self.override_camera = target;
		Ok(())
	}

	pub(super) fn advance(
		&mut self,
		world: &RuntimeWorld,
		lifecycle: &RuntimeLifecycle,
		camera: &mut GameCameraController,
		tick: u64,
		obstructions: CameraObstructionStep<'_>,
	) -> Result<bool, String> {
		let mut override_projection = self.override_camera.as_ref().and_then(|handle| {
			Self::projection(handle, world, lifecycle).map(|scene| (handle.clone(), scene))
		});
		if override_projection.is_none() {
			self.override_camera = None;
		}
		let sequence_projection = self.sequence_camera.as_ref().and_then(|handle| {
			Self::projection(handle, world, lifecycle).map(|scene| (handle.clone(), scene))
		});
		let resolved = sequence_projection
			.or_else(|| override_projection.take())
			.or_else(|| {
				let handle = self.default.as_ref()?;
				Self::projection(handle, world, lifecycle).map(|scene| (handle.clone(), scene))
			});
		let next = resolved.as_ref().map(|(handle, _)| handle);
		let unavailable = self.default.is_some() && next.is_none();
		let changed = self.active.as_ref() != next || self.unavailable != unavailable;
		if changed {
			let replacement = if unavailable {
				GameCameraController::hold_pose(camera.camera().clone())
			} else {
				let authored = resolved
					.as_ref()
					.map(|(_, scene)| scene)
					.unwrap_or(&world.data().camera);
				*obstructions.exclusions = None;
				GameCameraController::from_authored(
					world,
					lifecycle,
					authored,
					tick,
					obstruction_query(
						world,
						lifecycle,
						obstructions.collisions,
						obstructions.exclusions,
						obstructions.budget,
					),
				)?
			};
			*camera = replacement;
			self.active = next.cloned();
			self.unavailable = unavailable;
		} else if let Some((_, scene)) = resolved
			&& scene.follow.is_none()
			&& scene.orbit.is_none()
			&& scene.first_person.is_none()
			&& camera.first_person_state().is_none()
			&& !camera.is_following()
			&& camera.orbit_state().is_none()
		{
			*camera = GameCameraController::hold_pose(scene.to_camera());
		}
		Ok(changed)
	}
}

impl SimulationSession {
	/// The active object belongs to this run's world. A legacy camera has no object handle.
	pub fn active_camera_object(&self) -> Option<&RuntimeEntityHandle> {
		self.camera_objects.active.as_ref()
	}

	pub fn owns_game_camera_view(&self) -> bool {
		self.module.owns_projection()
			|| self.camera_objects.active.is_some()
			|| self.camera_objects.unavailable
			|| self.camera.is_following()
			|| self.camera.orbit_state().is_some()
			|| self.camera.first_person_state().is_some()
	}

	pub fn camera_object_diagnostic(&self) -> Option<&'static str> {
		self.camera_objects
			.unavailable
			.then_some("Game Camera is unavailable; retaining the last valid view")
	}

	pub fn set_runtime_camera(
		&mut self,
		target: Option<RuntimeEntityHandle>,
	) -> Result<(), String> {
		let mut objects = self.camera_objects.clone();
		let owner_changed = objects.override_camera != target;
		objects.stage_override(target, &self.world, &self.lifecycle)?;
		let mut camera = self.camera.clone();
		let mut exclusions = self.camera_exclusions.clone();
		let mut budget = Self::MAX_COLLISION_CANDIDATES_PER_TICK;
		let changed = objects.advance(
			&self.world,
			&self.lifecycle,
			&mut camera,
			self.tick,
			CameraObstructionStep {
				exclusions: &mut exclusions,
				collisions: &self.collisions,
				budget: &mut budget,
			},
		)?;
		if changed {
			let changes = objects.place_first_person_children(
				&camera,
				&mut self.world,
				&mut self.collisions,
				None,
			)?;
			objects.pending_changes.merge(changes);
		}
		if changed || owner_changed {
			self.camera_input.clear();
		}
		self.camera_objects = objects;
		self.camera = camera;
		self.camera_exclusions = exclusions;
		Ok(())
	}
}
