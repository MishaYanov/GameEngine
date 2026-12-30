//! Hold to crouch. Keep the feet fixed and retry standing until the head is clear.
use super::{CharacterControllerSettings, CharacterState};
use crate::{
	EntityKey,
	collision::CollisionWorld,
	input::valid_game_action_id,
	scene_data::ColliderData,
	world::{RuntimeWorld, WorldChange},
};
use glam::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CrouchSettings {
	pub action: String,
	/// Full box height in metres.
	pub height: f32,
	/// Target planar speed in metres per second.
	pub speed: f32,
}

impl CrouchSettings {
	pub(super) fn validate(&self, motor: &CharacterControllerSettings) -> Result<(), String> {
		if !valid_game_action_id(&self.action) || self.action == motor.jump_action {
			return Err("Crouch requires a valid action distinct from jump".into());
		}
		if !self.height.is_finite()
			|| self.height <= motor.step_height.max(2. * motor.ground_probe)
			|| !(0.0..=100.).contains(&self.speed)
		{
			return Err("Crouch height must exceed the step height and twice the ground probe; speed must be 0–100".into());
		}
		Ok(())
	}
}

#[derive(Debug, Clone, Copy, Serialize)]
pub(super) struct StandingBox {
	half_height: f32,
	offset_y: f32,
}

impl CharacterState {
	pub(crate) fn eye_drop(&self, world: &RuntimeWorld, key: &EntityKey) -> Option<f32> {
		let standing = self.standing?;
		let ColliderData::Box { half_extents, .. } =
			world.effective_collider(world.entity_index(key)?)?
		else {
			return None;
		};
		Some(2. * (standing.half_height - half_extents[1]))
	}

	pub(super) fn update_stance(
		&mut self,
		world: &mut RuntimeWorld,
		collisions: &CollisionWorld,
		key: &EntityKey,
		settings: &CrouchSettings,
		held: bool,
		budget: &mut usize,
	) -> Result<WorldChange, String> {
		self.stand_blocked_by = None;
		if self.crouched == held {
			return Ok(WorldChange::default());
		}
		let index = world.entity_index(key).ok_or("Missing character")?;
		let Some(ColliderData::Box {
			half_extents,
			offset,
			..
		}) = world.effective_collider(index)
		else {
			return Err("Character stance requires a box".into());
		};
		let (half_height, offset_y) = if let Some(standing) = self.standing {
			// Sweeping the smaller box upwards covers the entire new volume and
			// uses the same layers, sensors and candidate budget as movement.
			let rise = 2. * (standing.half_height - half_extents[1]);
			let cast = collisions.cast_body(world, key, Vec3::ZERO, Vec3::Y * rise, budget)?;
			if let Some(contact) = cast.contact {
				self.stand_blocked_by = Some(contact.entity);
				return Ok(WorldChange::default());
			}
			self.standing = None;
			(standing.half_height, standing.offset_y)
		} else {
			self.standing = Some(StandingBox {
				half_height: half_extents[1],
				offset_y: offset[1],
			});
			let half = settings.height * 0.5;
			(half, offset[1] - (half_extents[1] - half))
		};
		self.crouched = held;
		world.resize_character_box(key, half_height, offset_y)
	}
}
