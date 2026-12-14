//! Bounded keyboard checks on the detached simulation owned by Gameplay checks.
#[path = "walking_check/search.rs"]
mod search;

use bridge::editor::{EditorCommandDto, EditorCommandRequest};
use glam::{Vec2, Vec3, Vec3Swizzles};
use runtime::{
	collision::CollisionWorld,
	components::PlayerMovementSpace,
	editor::{EditorSession, GameplayEvidence},
	input::{ActionBinding, InputActionMap, InputProfile, MovementBindings},
	world::RuntimeWorld,
	EntityKey,
};
use std::{
	collections::HashSet,
	sync::atomic::{AtomicBool, Ordering},
	time::{Duration, Instant},
};

type VisibilityProbe =
	fn(&RuntimeWorld, &CollisionWorld, &EntityKey, &EntityKey, Vec3, f32) -> Option<f32>;

pub(super) fn movement_keys(
	map: Option<&InputActionMap>,
	profile: Option<&InputProfile>,
) -> Result<MovementBindings, String> {
	let Some(map) = map else {
		return Ok(profile.map(|p| p.movement).unwrap_or_default());
	};
	map.actions
		.iter()
		.find(|a| a.id == "move")
		.and_then(|a| {
			a.bindings.iter().find_map(|b| match b {
				ActionBinding::KeyboardVector { keys } => Some(*keys),
				_ => None,
			})
		})
		.ok_or_else(|| "The automatic route requires a keyboard binding for move.".into())
}

struct Budget<'a> {
	cancel: &'a AtomicBool,
	started: Instant,
	candidates: usize,
}

impl Budget<'_> {
	fn check(&self) -> Result<(), String> {
		if self.cancel.load(Ordering::Acquire) {
			return Err("Check cancelled".into());
		}
		if self.started.elapsed() > Duration::from_secs(18) {
			return Err("Walking check timed out. Try a shorter route or Replay.".into());
		}
		Ok(())
	}
}

pub(super) struct WalkingCheck<'a> {
	report: &'a mut GameplayEvidence,
	budget: Budget<'a>,
	sequence: u64,
	keys: MovementBindings,
	codes: HashSet<String>,
}

pub(super) fn position(sim: &EditorSession) -> Result<Vec3, String> {
	sim.render_world()
		.and_then(|w| w.data().local_player())
		.map(|p| Vec3::from_array(p.transform.position))
		.filter(|p| p.is_finite())
		.ok_or_else(|| "No player in this scene.".into())
}

impl<'a> WalkingCheck<'a> {
	pub(super) fn start(
		sim: &mut EditorSession,
		cancel: &'a AtomicBool,
		report: &'a mut GameplayEvidence,
	) -> Result<Self, String> {
		let budget = Budget {
			cancel,
			started: Instant::now(),
			candidates: 48_000_000,
		};
		budget.check()?;
		sim.execute_command(EditorCommandRequest {
			expected_revision: sim.revision(),
			command: EditorCommandDto::StartPlay,
		})?;
		let keys = movement_keys(
			sim.play_input_action_map(),
			sim.project().input_profile.as_ref(),
		)?;
		let mut driver = Self {
			report,
			budget,
			sequence: 0,
			keys,
			codes: HashSet::new(),
		};
		driver.step(sim, None)?;
		Ok(driver)
	}

	pub(super) fn step(
		&mut self,
		sim: &mut EditorSession,
		code: Option<&str>,
	) -> Result<(), String> {
		if let Some(key) = code {
			self.codes.insert(key.to_owned());
		}
		self.budget.check()?;
		let hz = self.report.fixed_hz;
		if self.sequence >= u64::from(hz) * 120 {
			return Err(
				"Route exceeds two minutes of walking. Use Replay for longer routes.".into(),
			);
		}
		let scope = sim
			.local_input_scope()
			.ok_or("Route needs a local player.")?;
		self.sequence += 1;
		if !sim.submit_ordered_play_controls_from_codes(
			&scope,
			self.sequence,
			&self.codes,
			Default::default(),
			Default::default(),
		)? {
			return Err("Local player input changed.".into());
		}
		self.codes.clear();
		// The fixed stepper accepts at most 250 ms per call, including at 1–3 Hz.
		let chunks = 4u32.div_ceil(hz);
		for _ in 0..chunks {
			let outcome = sim.tick(1.0 / f64::from(hz * chunks))?;
			self.report.ticks += outcome.steps;
		}
		Ok(())
	}

	fn steer(&mut self, direction: Vec2, yaw: f32) {
		// Invert the controller's camera-relative basis. Use both keys for
		// diagonals and re-evaluate the live heading every fixed step.
		let (sine, cosine) = yaw.sin_cos();
		let side = direction.dot(Vec2::new(cosine, sine));
		let forward = direction.dot(Vec2::new(sine, -cosine));
		let threshold = (std::f32::consts::FRAC_PI_8).sin();
		if side.abs() > threshold {
			self.codes.insert(
				if side > 0. {
					self.keys.positive_x
				} else {
					self.keys.negative_x
				}
				.physical_code(),
			);
		}
		if forward.abs() > threshold {
			self.codes.insert(
				if forward > 0. {
					self.keys.positive_y
				} else {
					self.keys.negative_y
				}
				.physical_code(),
			);
		}
	}

	pub(super) fn walk_to(
		&mut self,
		sim: &mut EditorSession,
		roles: &[&str],
		range: f32,
	) -> Result<(), String> {
		self.follow(sim, roles, range, None)
	}

	pub(super) fn walk_visible(
		&mut self,
		sim: &mut EditorSession,
		roles: &[&str],
		range: f32,
		visible: VisibilityProbe,
	) -> Result<(), String> {
		self.follow(sim, roles, range, Some(visible))
	}

	fn follow(
		&mut self,
		sim: &mut EditorSession,
		roles: &[&str],
		range: f32,
		visible: Option<VisibilityProbe>,
	) -> Result<(), String> {
		for _ in 0..3 {
			let waypoints = search::plan(sim, roles, range, visible, &mut self.budget)?;
			if self.walk(sim, waypoints)? {
				return Ok(());
			}
		}
		let at = position(sim)?.to_array();
		Err(format!(
			"Walking stalled at {at:.1?}. Check obstacle clearance and the movement bindings."
		))
	}

	fn walk(&mut self, sim: &mut EditorSession, waypoints: Vec<Vec2>) -> Result<bool, String> {
		let actor = sim
			.render_world()
			.and_then(|w| w.data().local_player())
			.ok_or("No local player.")?;
		let relative = actor
			.player_controller
			.as_ref()
			.is_some_and(|c| c.settings.space == PlayerMovementSpace::CameraRelative);
		let speed = actor
			.character_controller
			.as_ref()
			.ok_or("No Character Controller.")?
			.settings
			.walk_speed;
		let hz = self.report.fixed_hz;
		let tolerance = (speed / hz as f32 * 0.7).clamp(0.09, 0.35);
		for destination in waypoints {
			let mut closest = f32::INFINITY;
			let mut stalled = 0;
			loop {
				let delta = destination - position(sim)?.xz();
				let distance = delta.length();
				if distance <= tolerance {
					break;
				}
				if distance + 0.005 < closest {
					closest = distance;
					stalled = 0;
				} else {
					stalled += 1;
					if stalled > hz.max(6) {
						// The body may have slid onto a new line at a corner.
						// Replan from its real position without resetting Play.
						return Ok(false);
					}
				}
				self.steer(
					delta / distance,
					if relative {
						sim.render_camera().yaw
					} else {
						0.
					},
				);
				self.step(sim, None)?;
			}
		}
		Ok(true)
	}
}
