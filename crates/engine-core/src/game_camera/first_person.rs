//! A target-bound eye with direct aiming and presentation-only walking offsets.
use super::{GameCameraController, orbit::normalize_yaw};
use crate::{
	Camera, EntityKey,
	camera_input::CameraIntent,
	runtime_lifecycle::{RuntimeEntityHandle, RuntimeLifecycle},
	world::RuntimeWorld,
};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FirstPersonCameraSettings {
	pub target: EntityKey,
	#[serde(default = "eye_offset")]
	pub eye_offset: [f32; 3],
	#[serde(default)]
	pub initial_yaw: f32,
	#[serde(default)]
	pub initial_pitch: f32,
	#[serde(default = "min_pitch")]
	pub min_pitch: f32,
	#[serde(default = "max_pitch")]
	pub max_pitch: f32,
	#[serde(default = "step_time")]
	pub step_smoothing_seconds: f32,
	#[serde(default = "bob_height")]
	pub bob_height: f32,
	#[serde(default = "bob_sway")]
	pub bob_sway: f32,
	#[serde(default = "stride_length")]
	pub stride_length: f32,
}

impl FirstPersonCameraSettings {
	/// Same defaults as a serialized first-person camera with only a target.
	pub(crate) fn for_target(target: EntityKey) -> Self {
		Self {
			target,
			eye_offset: eye_offset(),
			initial_yaw: 0.,
			initial_pitch: 0.,
			min_pitch: min_pitch(),
			max_pitch: max_pitch(),
			step_smoothing_seconds: step_time(),
			bob_height: bob_height(),
			bob_sway: bob_sway(),
			stride_length: stride_length(),
		}
	}

	pub fn validate(&self) -> Result<(), String> {
		self.target.validate()?;
		if self.target.as_str().len() > 256 || self.target.as_str().chars().any(char::is_control) {
			return Err("First-person target must fit 256 bytes without control characters".into());
		}
		if self
			.eye_offset
			.iter()
			.any(|v| !(-100.0..=100.0).contains(v))
		{
			return Err("First-person eye offsets must be within ±100 metres".into());
		}
		let pi = std::f32::consts::PI;
		let limit = 89_f32.to_radians();
		if !(-pi..=pi).contains(&self.initial_yaw)
			|| !(-limit..=limit).contains(&self.min_pitch)
			|| !(-limit..=limit).contains(&self.max_pitch)
			|| self.min_pitch >= self.max_pitch
			|| !(self.min_pitch..=self.max_pitch).contains(&self.initial_pitch)
		{
			return Err("First-person angles require yaw within ±180° and ordered pitch limits within ±89° containing the initial pitch".into());
		}
		if !(0.0..=1.0).contains(&self.step_smoothing_seconds)
			|| !(0.0..=0.15).contains(&self.bob_height)
			|| !(0.0..=0.15).contains(&self.bob_sway)
			|| !(0.1..=4.0).contains(&self.stride_length)
		{
			return Err("First-person motion requires 0–1 seconds of step smoothing, 0–0.15 metre bob offsets and a 0.1–4 metre stride".into());
		}
		Ok(())
	}
}

fn eye_offset() -> [f32; 3] {
	[0.0, 0.72, 0.0]
}
fn min_pitch() -> f32 {
	-max_pitch()
}
fn max_pitch() -> f32 {
	85_f32.to_radians()
}
fn step_time() -> f32 {
	0.11
}
fn bob_height() -> f32 {
	0.025
}
fn bob_sway() -> f32 {
	0.012
}
fn stride_length() -> f32 {
	1.65
}

#[derive(Debug, Clone, PartialEq)]
pub struct FirstPersonRuntimeState {
	pub target: RuntimeEntityHandle,
	pub target_lost: bool,
	pub tick: u64,
	pub yaw: f32,
	pub pitch: f32,
	pub previous_position: [f32; 3],
	pub grounded: bool,
	pub step_offset: f32,
	pub stride_phase: f32,
	/// Signed displacement in view-right and world-up metres.
	pub bob_offset: [f32; 2],
}

#[derive(Clone)]
pub(super) struct FirstPersonRig {
	pub(super) state: FirstPersonRuntimeState,
	settings: Arc<FirstPersonCameraSettings>,
	world_token: Arc<()>,
}

impl FirstPersonRig {
	pub(super) fn needs_tick(&self, world: &RuntimeWorld) -> bool {
		let state = &self.state;
		!state.target_lost
			&& (state.step_offset != 0.0
				|| state.bob_offset != [0.0; 2]
				|| world.entity_world_position(&state.target.key) != Some(state.previous_position))
	}

	pub(super) fn update_standalone(
		&mut self,
		camera: &mut Camera,
		world: &RuntimeWorld,
		elapsed: f32,
		tick: u64,
	) -> Result<(), String> {
		let position = Arc::ptr_eq(&self.world_token, world.instance_token())
			.then(|| world.entity_world_position(&self.state.target.key))
			.flatten();
		self.step(
			camera,
			position,
			false,
			elapsed,
			CameraIntent::default(),
			tick,
		)?;
		Ok(())
	}

	fn step(
		&mut self,
		camera: &mut Camera,
		position: Option<[f32; 3]>,
		grounded: bool,
		seconds: f32,
		intent: CameraIntent,
		tick: u64,
	) -> Result<bool, String> {
		intent.validate_step()?;
		if !seconds.is_finite() || seconds < 0.0 {
			return Err("Camera elapsed time must be finite and nonnegative".into());
		}
		let Some(position) = position.filter(|_| !self.state.target_lost) else {
			self.state.target_lost = true;
			self.state.tick = tick;
			return Ok(true);
		};
		let mut next = self.state.clone();
		let settings = &self.settings;
		if intent.yaw_delta != 0.0 {
			next.yaw = normalize_yaw(f64::from(next.yaw) + intent.yaw_delta)?;
		}
		next.pitch = (f64::from(next.pitch) + intent.pitch_delta)
			.clamp(f64::from(settings.min_pitch), f64::from(settings.max_pitch)) as f32;
		let delta = Vec3::from_array(position) - Vec3::from_array(next.previous_position);
		let moving_distance = delta.x.hypot(delta.z);
		// Large discontinuities are respawns/warps, not a staircase or a stride.
		let continuous = delta.length_squared() <= 2.0 * 2.0;
		let walking = continuous && grounded && next.grounded && moving_distance > 0.0001;
		// Apply step easing only while the motor confirms a supported walk.
		if continuous && settings.step_smoothing_seconds > 0.0 {
			let response = if walking {
				settings.step_smoothing_seconds
			} else {
				settings.step_smoothing_seconds.min(0.05)
			};
			let vertical_step = if walking { delta.y } else { 0.0 };
			let decay = (-seconds / response).exp();
			next.step_offset =
				settle(((next.step_offset - vertical_step) * decay).clamp(-0.45, 0.45));
		} else {
			next.step_offset = 0.0;
		}
		if walking {
			next.stride_phase = (next.stride_phase
				+ std::f32::consts::TAU * moving_distance / settings.stride_length)
				.rem_euclid(std::f32::consts::TAU);
		}
		if grounded && continuous {
			let desired = if walking {
				[
					settings.bob_sway * next.stride_phase.sin(),
					settings.bob_height * (2.0 * next.stride_phase).sin(),
				]
			} else {
				[0.0; 2]
			};
			// Ease out the last footfall at rest. The oscillator advances only with distance.
			let alpha = -(-seconds / 0.045).exp_m1();
			for (offset, target) in next.bob_offset.iter_mut().zip(desired) {
				*offset = settle(*offset + (target - *offset) * alpha);
			}
		} else {
			next.bob_offset = [0.0; 2];
			if !continuous {
				next.stride_phase = 0.0;
			}
		}
		next.grounded = grounded;
		next.previous_position = position;
		next.tick = tick;
		let mut pose = camera.clone();
		let (sin, cos) = next.yaw.sin_cos();
		let right = Vec3::new(cos, 0.0, sin);
		let back = Vec3::new(-sin, 0.0, cos);
		let [x, y, z] = settings.eye_offset;
		pose.position = (Vec3::from_array(position)
			+ right * (x + next.bob_offset[0])
			+ Vec3::Y * (y + next.step_offset + next.bob_offset[1])
			+ back * z)
			.to_array();
		pose.yaw = next.yaw;
		pose.pitch = next.pitch;
		pose.view_projection(1.0)?;
		*camera = pose;
		self.state = next;
		Ok(false)
	}
}

fn settle(value: f32) -> f32 {
	if value.abs() < 0.00001 { 0.0 } else { value }
}

impl GameCameraController {
	/// Apply stance after the rig has rebuilt its pose. This is not a step
	/// through terrain, so it must not feed the step or stride filters.
	pub(crate) fn apply_character_stance(
		&mut self,
		world: &RuntimeWorld,
		characters: &crate::character_controller::CharacterRuntime,
	) -> Result<(), String> {
		if let Some(rig) = self.first_person_state().filter(|rig| !rig.target_lost)
			&& let Some(state) = characters.state(&rig.target.key)
			&& let Some(drop) = state.eye_drop(world, &rig.target.key)
		{
			self.camera.position[1] -= drop;
			self.camera.view_projection(1.)?;
		}
		Ok(())
	}

	pub(crate) fn first_person_from_world(
		world: &RuntimeWorld,
		lifecycle: &RuntimeLifecycle,
		mut template: Camera,
		settings: &FirstPersonCameraSettings,
		tick: u64,
	) -> Result<Self, String> {
		settings.validate()?;
		let target = lifecycle
			.handle(&settings.target)
			.ok_or("First-person camera target is missing")?;
		let position = world.camera_target_snapshot(&target)?.world_position;
		let mut rig = FirstPersonRig {
			state: FirstPersonRuntimeState {
				target,
				target_lost: false,
				tick,
				yaw: normalize_yaw(f64::from(settings.initial_yaw))?,
				pitch: settings.initial_pitch,
				previous_position: position,
				grounded: false,
				step_offset: 0.0,
				stride_phase: 0.0,
				bob_offset: [0.0; 2],
			},
			settings: Arc::new(settings.clone()),
			world_token: Arc::clone(world.instance_token()),
		};
		rig.step(
			&mut template,
			Some(position),
			false,
			0.0,
			CameraIntent::default(),
			tick,
		)?;
		Ok(Self {
			camera: template,
			follow: None,
			orbit: None,
			first_person: Some(rig),
		})
	}

	pub fn first_person_state(&self) -> Option<&FirstPersonRuntimeState> {
		self.first_person.as_ref().map(|rig| &rig.state)
	}

	pub(crate) fn step_first_person(
		&mut self,
		world: &RuntimeWorld,
		lifecycle: &RuntimeLifecycle,
		grounded: bool,
		seconds: f32,
		intent: CameraIntent,
		tick: u64,
	) -> Result<bool, String> {
		let rig = self
			.first_person
			.as_mut()
			.ok_or("First-person camera is inactive")?;
		let position = lifecycle
			.validate_handle(&rig.state.target)
			.ok()
			.and_then(|_| world.entity_world_position(&rig.state.target.key));
		rig.step(&mut self.camera, position, grounded, seconds, intent, tick)
	}
}

#[cfg(test)]
#[path = "../../tests/unit/game_camera/first_person.rs"]
mod tests;
