use super::*;
use glam::EulerRot;

/// World-space endpoints from the committed first-person pose.
#[derive(Debug, Clone, Copy)]
pub struct HeldGripPreview {
	pub eye: [f32; 3],
	pub rest: [f32; 3],
	pub current: [f32; 3],
	pub reach_scale: f32,
}

impl SimulationSession {
	pub fn held_grip_preview(&self) -> Option<HeldGripPreview> {
		let rig = self.first_person_state()?;
		let key = self.world.binding_key("first_person_held")?;
		let index = self.world.entity_index(key)?;
		let entity = &self.world.data().entities[index];
		let active = self.camera_objects.active.as_ref()?;
		if rig.target_lost || entity.parent.as_ref() != Some(&active.key) || entity.collider.is_some() {
			return None;
		}
		let motion = self.camera_objects.held.as_ref().filter(|m| &m.key == key);
		let rest = motion.map_or(&entity.transform, |m| &m.rest);
		Some(HeldGripPreview {
			eye: self.camera().position,
			rest: self.world.parent_matrix(index).ok()?.transform_point3(rest.position.into()).to_array(),
			current: self.world.world_matrices()[index].w_axis.truncate().to_array(),
			reach_scale: motion.map_or(1.0, |m| m.reach_scale),
		})
	}
}

/// Bind a direct camera child to `first_person_held` to move that group with
/// each stride. The authored grip is the reference for every sample, so resting
/// restores the exact local transform, including arbitrary rotation and scale.
#[derive(Clone)]
pub(super) struct HeldMotion {
	key: EntityKey,
	rest: TransformData,
	wave: Vec3,
	reach_scale: f32,
}

impl HeldMotion {
	fn sample(&mut self, target: Vec3, seconds: f32) -> TransformData {
		// The hand trails the eye slightly. Ease individual axes to avoid a
		// discontinuity if walking stops halfway through a stride or a jump.
		self.wave = self.wave.lerp(target, -(-seconds / 0.065).exp_m1());
		if self.wave.abs().max_element() < 0.0001 {
			self.wave = Vec3::ZERO;
			return self.rest.clone();
		}
		let [side, lift, reach] = self.wave.to_array();
		let offset = Vec3::new(0.022 * side, 0.016 * lift, 0.021 * reach);
		let swing = Quat::from_euler(EulerRot::XYZ, 0.035 * reach, -0.030 * side, -0.055 * side);
		let [x, y, z] = self.rest.rotation;
		let (x, y, z) = (swing * Quat::from_euler(EulerRot::XYZ, x, y, z)).to_euler(EulerRot::XYZ);
		TransformData {
			position: (Vec3::from_array(self.rest.position) + offset).to_array(),
			rotation: [x, y, z],
			scale: self.rest.scale,
		}
	}
}

impl CameraObjects {
	pub(in crate::simulation_session) fn step_held(
		&mut self,
		camera: &GameCameraController,
		previous_stride: Option<f32>,
		seconds: f32,
		world: &mut RuntimeWorld,
		collisions: &mut CollisionWorld,
		before: &mut HashMap<EntityKey, EntityData>,
	) -> Result<WorldChange, String> {
		let binding = world.binding_key("first_person_held");
		let Some(key) = self.held.as_ref().map(|motion| &motion.key).or(binding) else {
			return Ok(WorldChange::default());
		};
		let Some(index) = world.entity_index(key) else {
			self.held = None;
			return Ok(WorldChange::default());
		};
		let entity = &world.data().entities[index];
		let mut target = Vec3::ZERO;
		if binding == Some(key)
			&& let Some(active) = &self.active
			&& entity.parent.as_ref() == Some(&active.key)
			&& let Some(rig) = camera.first_person_state()
			&& rig.grounded
			&& !rig.target_lost
			&& let Some(previous) = previous_stride
		{
			// Use the same distance-driven phase as the camera, independent of
			// head-bob amplitude. One arm swing per stride and a lift per footfall.
			let phase = rig.stride_phase;
			let advance = (phase - previous).rem_euclid(std::f32::consts::TAU);
			let weight = (advance / (seconds * 9.0)).min(1.0);
			target = weight * Vec3::new(phase.sin(), (2.0 * phase - 0.6).sin(), phase.cos());
		}
		// Probe the authored grip, never the retracted pose. The latter would
		// alternate between collision and clear on successive stationary ticks.
		let mut limit = 1.0_f32;
		if binding == Some(key)
			&& let Some(active) = &self.active
			&& entity.parent.as_ref() == Some(&active.key)
			&& let Some(rig) = camera.first_person_state()
			&& !rig.target_lost
			&& entity.collider.is_none()
		{
			let rest = self.held.as_ref().map_or(&entity.transform, |m| &m.rest);
			let grip = world
				.parent_matrix(index)?
				.transform_vector3(rest.position.into());
			let length = grip.length();
			if length > 0.001
				&& let Some(hit) = collisions.raycast(
					camera.camera().position,
					grip.to_array(),
					length + 0.1,
					crate::collision::QueryFilter {
						exclude: Some(&rig.target.key),
						..Default::default()
					},
				)? {
				limit = (hit.distance / (length + 0.1)).clamp(0.1, 1.);
			}
		}
		if self.held.is_none() && target == Vec3::ZERO && limit == 1. {
			return Ok(WorldChange::default());
		}
		let motion = self.held.get_or_insert_with(|| HeldMotion {
			key: entity.key.clone(),
			rest: entity.transform.clone(),
			wave: Vec3::ZERO,
			reach_scale: 1.,
		});
		let mut transform = motion.sample(target, seconds);
		// Move immediately out of a wall and ease back into the authored grip.
		motion.reach_scale = limit.min(motion.reach_scale + seconds * 5.);
		if motion.reach_scale < 1. {
			transform.position = transform.position.map(|v| v * motion.reach_scale);
			transform.scale = transform.scale.map(|v| v * motion.reach_scale);
		}
		if motion.wave == Vec3::ZERO && motion.reach_scale == 1. {
			self.held = None;
		}
		if transform == entity.transform {
			return Ok(WorldChange::default());
		}
		let key = entity.key.clone();
		before.entry(key.clone()).or_insert_with(|| entity.clone());
		let changes = world.set_transform(&key, transform)?;
		collisions.synchronize(world, &changes)?;
		Ok(changes)
	}
}
