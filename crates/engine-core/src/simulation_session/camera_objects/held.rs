use super::*;
use glam::EulerRot;

/// Bind a direct camera child to `first_person_held` to move that group with
/// each stride. The authored grip is the reference for every sample, so resting
/// restores the exact local transform, including arbitrary rotation and scale.
#[derive(Clone)]
pub(super) struct HeldMotion {
	key: EntityKey,
	rest: TransformData,
	wave: Vec3,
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
		if self.held.is_none() && target == Vec3::ZERO {
			return Ok(WorldChange::default());
		}
		let motion = self.held.get_or_insert_with(|| HeldMotion {
			key: entity.key.clone(),
			rest: entity.transform.clone(),
			wave: Vec3::ZERO,
		});
		let transform = motion.sample(target, seconds);
		if motion.wave == Vec3::ZERO {
			self.held = None;
		}
		let key = entity.key.clone();
		before.entry(key.clone()).or_insert_with(|| entity.clone());
		let changes = world.set_transform(&key, transform)?;
		collisions.synchronize(world, &changes)?;
		Ok(changes)
	}
}
