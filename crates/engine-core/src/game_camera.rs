//! Authored game camera modes and the fixed-step controller that publishes their runtime pose.
mod first_person;
mod follow;
mod object;
mod obstruction;
mod orbit;

use crate::{
	Camera, EntityKey, camera_input::CameraIntent, scene_data::CameraData, world::RuntimeWorld,
};

pub use first_person::{FirstPersonCameraSettings, FirstPersonRuntimeState};
pub use follow::FollowCameraSettings;
pub use object::{CameraComponent, CameraLens, CameraRig, CameraSettings, PerspectiveLens};
pub(crate) use obstruction::obstruction_query;
pub use orbit::{
	CameraTargetSnapshot, MAX_GAME_ASPECT, OrbitArmLimit, OrbitCameraSettings, OrbitRuntimeState,
	OrbitStepInput, OrbitStepResult, orbit_pose, required_probe_radius, resolve_orbit,
};

pub(crate) struct CameraStep {
	pub elapsed: f32,
	pub intent: CameraIntent,
	pub tick: u64,
	pub grounded: bool,
}

#[derive(Clone)]
pub struct GameCameraController {
	camera: Camera,
	follow: Option<FollowCameraSettings>,
	orbit: Option<orbit::OrbitRig>,
	first_person: Option<first_person::FirstPersonRig>,
}

impl GameCameraController {
	fn fixed_or_follow(world: &RuntimeWorld, authored: &CameraData) -> Result<Self, String> {
		let mut controller = Self {
			camera: authored.to_camera(),
			follow: authored.follow.clone(),
			first_person: None,
			orbit: None,
		};
		follow::step(
			&mut controller.camera,
			controller.follow.as_ref(),
			world,
			0.0,
			true,
		)?;
		Ok(controller)
	}

	pub(crate) fn hold_pose(camera: Camera) -> Self {
		Self {
			camera,
			follow: None,
			first_person: None,
			orbit: None,
		}
	}

	pub(crate) fn is_following(&self) -> bool {
		self.follow.is_some()
	}

	pub(crate) fn tracks_entity(&self, entity: &EntityKey) -> bool {
		self.follow
			.as_ref()
			.is_some_and(|rig| &rig.target == entity)
			|| self
				.first_person_state()
				.is_some_and(|rig| &rig.target.key == entity)
			|| self
				.orbit_state()
				.is_some_and(|rig| &rig.target.key == entity)
	}

	pub fn camera(&self) -> &Camera {
		&self.camera
	}

	pub fn needs_tick(&self, world: &RuntimeWorld) -> bool {
		if let Some(rig) = &self.first_person {
			return rig.needs_tick(world);
		}
		match &self.orbit {
			Some(rig) => rig.needs_tick(world),
			None => follow::needs_tick(&self.camera, self.follow.as_ref(), world),
		}
	}
}
