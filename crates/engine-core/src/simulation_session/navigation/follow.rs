//! Fixed-step navigation steering for existing character motors.

use crate::{
	EntityKey,
	character_controller::{CharacterControllerSettings, CharacterRuntime},
	npc_navigation::{
		NavigationAgent, NavigationFollowerStatus as Status, NavigationPath, SceneNavigation,
		follower_body, valid_coordinate,
	},
	world::RuntimeWorld,
};
use glam::{Vec2, Vec3, Vec3Swizzles};
use serde::Serialize;
use std::{collections::HashSet, sync::Arc};

const WAYPOINT_RADIUS: f32 = 0.035;
const REPLAN_DISTANCE: f32 = 0.20;
const PROGRESS_DISTANCE: f32 = 0.01;

#[derive(Clone)]
pub(in crate::simulation_session) struct NavigationFollowers {
	states: Vec<FollowerState>,
	closed: Arc<HashSet<EntityKey>>,
	next_search: usize,
}

#[derive(Clone, Default, Serialize)]
struct FollowerState {
	status: Status,
	path: Option<Arc<NavigationPath>>,
	waypoint: usize,
	planned_destination: Option<[f32; 3]>,
	best_distance: Option<f32>,
	last_progress_tick: u64,
	next_search_tick: u64,
	#[serde(skip_serializing_if = "Option::is_none")]
	patrol: Option<PatrolState>,
}

#[derive(Clone, Serialize)]
struct PatrolState {
	home: [f32; 3],
	returning: bool,
	departure_tick: Option<u64>,
	paused: bool,
}

struct Position<'a> {
	feet: Vec3,
	destination: Vec3,
	agent: NavigationAgent,
	motor: &'a CharacterControllerSettings,
	arrived_within: f32,
}

pub(in crate::simulation_session) struct NavigationFollowerStep<'a> {
	pub world: &'a RuntimeWorld,
	pub tick: u64,
	pub fixed_hz: u32,
	pub local_owner: Option<&'a EntityKey>,
	pub sequence_owns_actor: &'a dyn Fn(&EntityKey) -> bool,
}

impl NavigationFollowers {
	pub(in crate::simulation_session) fn new(navigation: Option<&SceneNavigation>) -> Option<Self> {
		let count = navigation?.source().followers.len();
		(count != 0).then(|| Self {
			states: vec![FollowerState::default(); count],
			closed: Arc::default(),
			next_search: 0,
		})
	}

	pub(in crate::simulation_session) fn status(
		&self,
		navigation: &SceneNavigation,
		actor: &EntityKey,
	) -> Option<Status> {
		let index = navigation
			.source()
			.followers
			.iter()
			.position(|follower| &follower.actor == actor)?;
		Some(self.states.get(index)?.status)
	}

	pub(in crate::simulation_session) fn replay_state(&self) -> serde_json::Value {
		let mut gates: Vec<_> = self.closed.iter().collect();
		gates.sort_unstable();
		serde_json::json!({"followers": self.states, "closed_gates": gates, "next_search": self.next_search})
	}

	pub(in crate::simulation_session) fn invalidate_routes(&mut self, tick: u64) {
		for follower in &mut self.states {
			follower.invalidate(Status::Waiting, tick);
		}
	}

	pub(in crate::simulation_session) fn step(
		&mut self,
		step: NavigationFollowerStep<'_>,
		characters: &mut CharacterRuntime,
	) -> Result<(), String> {
		let Some(navigation) = step.world.data().navigation.as_ref() else {
			return Ok(());
		};
		let closed = super::closed_gates(step.world, navigation);
		if closed != *self.closed {
			self.closed = Arc::new(closed);
			self.invalidate_routes(step.tick);
		}
		let followers = &navigation.source().followers;
		let mut searched = false;
		for turn in 0..followers.len() {
			let index = (self.next_search + turn) % followers.len();
			let follower = &followers[index];
			let state = &mut self.states[index];
			if !characters.contains(&follower.actor) || step.local_owner == Some(&follower.actor) {
				state.suspend(step.tick);
				continue;
			}
			// Clear sampled legacy keyboard and scripted jump input. The navigation
			// follower is the motor owner unless local input or a sequence owns it.
			characters.clear_entity_input(&follower.actor);
			if (step.sequence_owns_actor)(&follower.actor) {
				state.suspend(step.tick);
				continue;
			}
			let mut position = match live_position(step.world, follower) {
				Ok(position) => position,
				Err(status) => {
					state.invalidate(status, step.tick);
					continue;
				}
			};
			if let Some(patrol) = follower.patrol {
				let near = patrol.pause_distance > 0.
					&& step
						.local_owner
						.and_then(|key| step.world.entity_world_position(key))
						.is_some_and(|point| {
							let center = position.feet + Vec3::Y * (0.5 * position.agent.height);
							center.distance_squared(Vec3::from_array(point))
								<= patrol.pause_distance.powi(2)
						});
				if !state.advance_patrol(&mut position, patrol, near, step.tick, step.fixed_hz) {
					continue;
				}
			}
			state.observe_destination(&position, step.tick);
			if !searched && state.needs_route(step.tick) {
				state.plan(
					navigation,
					&self.closed,
					&position,
					step.tick,
					step.fixed_hz,
				)?;
				searched = true;
			}
			let speed = characters
				.state(&follower.actor)
				.map_or(0., |state| state.planar_speed);
			let movement = state.steer(&position, speed, step.tick, step.fixed_hz);
			characters.set_input(&follower.actor, movement.to_array(), false)?;
		}
		// One bounded search per fixed step. Advance the starting slot regardless
		// of whether that slot needed a query so unreachable actors cannot starve others.
		self.next_search = (self.next_search + 1) % followers.len();
		Ok(())
	}
}

impl FollowerState {
	/// Keep route direction and the original home across replans and gate changes.
	/// A wait never consumes the shared per-tick pathfinding budget.
	fn advance_patrol(
		&mut self,
		position: &mut Position<'_>,
		settings: crate::npc_navigation::NavigationPatrol,
		near: bool,
		tick: u64,
		hz: u32,
	) -> bool {
		let route = self.patrol.get_or_insert_with(|| PatrolState {
			home: position.feet.to_array(),
			returning: false,
			departure_tick: None,
			paused: false,
		});
		if self.status == Status::Arrived && route.departure_tick.is_none() {
			let delay = (settings.wait_seconds * hz as f32).ceil() as u64;
			route.departure_tick = Some(tick.saturating_add(delay));
		}
		if near {
			route.paused = true;
			self.status = Status::Waiting;
			return false;
		}
		let mut restart = std::mem::take(&mut route.paused);
		if let Some(departure) = route.departure_tick {
			if tick < departure {
				self.status = Status::Arrived;
				return false;
			}
			route.departure_tick = None;
			route.returning = !route.returning;
			restart = true;
		}
		if route.returning {
			position.destination = Vec3::from_array(route.home);
		}
		if restart {
			self.invalidate(Status::Waiting, tick);
		}
		true
	}

	fn invalidate(&mut self, status: Status, next_search_tick: u64) {
		*self = Self {
			status,
			next_search_tick,
			patrol: self.patrol.take(),
			..Self::default()
		};
	}

	fn suspend(&mut self, tick: u64) {
		if self.status != Status::Suspended {
			self.invalidate(Status::Suspended, tick);
		}
	}

	fn observe_destination(&mut self, position: &Position<'_>, tick: u64) {
		let movement_threshold = REPLAN_DISTANCE.min(0.5 * position.arrived_within);
		if self.planned_destination.is_some_and(|previous| {
			Vec3::from_array(previous).distance_squared(position.destination)
				>= movement_threshold * movement_threshold
		}) {
			self.invalidate(Status::Waiting, tick);
		}
	}

	fn needs_route(&self, tick: u64) -> bool {
		self.path.is_none() && tick >= self.next_search_tick
	}

	fn plan(
		&mut self,
		navigation: &SceneNavigation,
		gates: &HashSet<EntityKey>,
		position: &Position<'_>,
		tick: u64,
		fixed_hz: u32,
	) -> Result<(), String> {
		let start = position.feet.to_array();
		let destination = position.destination.to_array();
		self.path = if start.into_iter().chain(destination).all(valid_coordinate) {
			navigation
				.mesh()
				.find_path(start, destination, position.agent, gates)?
				.map(Arc::new)
		} else {
			None
		};
		self.planned_destination = Some(destination);
		self.waypoint = 0;
		self.best_distance = None;
		self.last_progress_tick = tick;
		self.next_search_tick = tick.saturating_add(u64::from(fixed_hz));
		self.status = if self.path.is_some() {
			Status::Following
		} else {
			Status::Unreachable
		};
		Ok(())
	}

	fn steer(
		&mut self,
		position: &Position<'_>,
		planar_speed: f32,
		tick: u64,
		fixed_hz: u32,
	) -> Vec2 {
		let Some(path) = &self.path else {
			return Vec2::ZERO;
		};
		let last = path.waypoints.len() - 1;
		while self.waypoint < last {
			let waypoint = Vec3::from_array(path.waypoints[self.waypoint]);
			if (waypoint - position.feet).xz().length_squared() > WAYPOINT_RADIUS * WAYPOINT_RADIUS
			{
				break;
			}
			self.waypoint += 1;
			self.best_distance = None;
		}
		let delta = Vec3::from_array(path.waypoints[self.waypoint]) - position.feet;
		let horizontal = delta.xz();
		let distance = horizontal.length();
		let close_enough = self.waypoint == last
			&& distance <= position.arrived_within
			&& delta.y.abs() <= position.motor.ground_probe + 0.04;
		if close_enough {
			self.status = if planar_speed <= 0.05 {
				Status::Arrived
			} else {
				Status::Following
			};
			self.last_progress_tick = tick;
			return Vec2::ZERO;
		}
		self.status = Status::Following;
		if self
			.best_distance
			.is_none_or(|best| best - distance >= PROGRESS_DISTANCE)
		{
			self.best_distance = Some(distance);
			self.last_progress_tick = tick;
		} else if tick.saturating_sub(self.last_progress_tick) >= u64::from(fixed_hz) {
			self.invalidate(
				Status::Unreachable,
				tick.saturating_add(u64::from(fixed_hz.max(4) / 4)),
			);
			return Vec2::ZERO;
		}
		// Brake before a corner or destination using the same acceleration as the motor.
		let speed = (2.0 * position.motor.ground_acceleration * distance)
			.sqrt()
			.min(distance * 9.0);
		horizontal.normalize_or_zero() * (speed / position.motor.walk_speed).min(1.0)
	}
}

fn live_position<'a>(
	world: &'a RuntimeWorld,
	follower: &crate::npc_navigation::NavigationFollower,
) -> Result<Position<'a>, Status> {
	let index = world
		.entity_index(&follower.actor)
		.ok_or(Status::Suspended)?;
	let actor = &world.data().entities[index];
	let (agent, feet_offset) = follower_body(actor).ok_or(Status::Suspended)?;
	let destination = world
		.entity_index(&follower.destination)
		.filter(|index| world.data().entities[*index].active)
		.ok_or(Status::MissingDestination)?;
	let motor = &actor
		.character_controller
		.as_ref()
		.ok_or(Status::Suspended)?
		.settings;
	Ok(Position {
		feet: Vec3::from_array(actor.transform.position) + Vec3::from_array(feet_offset),
		destination: world.world_matrices()[destination].w_axis.truncate(),
		agent,
		motor,
		arrived_within: follower.arrival_radius,
	})
}
