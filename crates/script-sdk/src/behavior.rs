//! Perception, pursuit memory and local waypoint routing for fixed-step scripts.
//! Share a blueprint across actors. Store each actor's awareness and last known
//! target in its own rollback-safe game or script state.

/// Bound the number of collision queries in a single Wasm hook. This router is
/// for a local set of corners, with a straight path as the common case.
pub const MAX_WAYPOINTS: usize = 16;

/// A closed volume in world metres. Radius zero represents a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sphere {
	pub center: [f32; 3],
	pub radius: f32,
}

impl Sphere {
	pub fn contains(self, point: [f32; 3]) -> bool {
		self.overlaps(Self {
			center: point,
			radius: 0.,
		})
	}

	pub fn overlaps(self, other: Self) -> bool {
		if !self.radius.is_finite()
			|| !other.radius.is_finite()
			|| self.radius < 0.
			|| other.radius < 0.
		{
			return false;
		}
		// Widen before subtracting so even large finite positions have a defined result.
		let distance_sq: f64 = self
			.center
			.into_iter()
			.zip(other.center)
			.map(|(a, b)| (f64::from(a) - f64::from(b)).powi(2))
			.sum();
		distance_sq <= (f64::from(self.radius) + f64::from(other.radius)).powi(2)
	}
}

/// The project decides how to animate, steer or interrupt a committed action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intent {
	/// No new stimulus. An ongoing search can continue on its own timer.
	Patrol,
	/// Turn toward an audible event at its origin.
	Investigate,
	/// Approach the confirmed or last known position.
	Pursue,
	/// Emitted once when the target escapes pursuit without making a sound.
	Search,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Awareness {
	pub tracking: bool,
	/// Consecutive fixed steps without a confirmed target.
	pub lost: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blueprint {
	/// Acquisition radius in metres.
	pub awareness: f32,
	/// Retention radius in metres, at least as large as awareness.
	pub chase: f32,
	/// Omnidirectional radius in metres, still subject to occlusion.
	pub near: f32,
	/// Cosine of half the horizontal field of view.
	pub view_cos: f32,
	/// Steps without confirmation before pursuit expires. Zero loses sight immediately.
	pub memory: u32,
}

impl Blueprint {
	/// Test a sight line supplied by the scene against a 3D range and a horizontal
	/// view cone. Yaw is in radians, measured from +Z toward +X.
	pub fn visible(
		self,
		observer: [f32; 3],
		yaw: f32,
		target: [f32; 3],
		tracking: bool,
		unobstructed: bool,
	) -> bool {
		if !unobstructed
			|| !yaw.is_finite()
			|| !(-1. ..=1.).contains(&self.view_cos)
			|| !self.near.is_finite()
			|| self.near < 0.
			|| self.awareness < 0.
			|| !self.awareness.is_finite()
			|| !self.chase.is_finite()
			|| self.chase < self.awareness
		{
			return false;
		}
		let radius = if tracking { self.chase } else { self.awareness };
		let field = Sphere {
			center: observer,
			radius,
		};
		if !field.contains(target) {
			return false;
		}
		if (Sphere {
			radius: self.near,
			..field
		})
		.contains(target)
		{
			return true;
		}
		let dx = target[0] - observer[0];
		let dz = target[2] - observer[2];
		let (x, z) = yaw.sin_cos();
		dx * x + dz * z >= self.view_cos * dx.hypot(dz)
	}

	/// Advance once per fixed step. A confirmed sighting or hit starts pursuit.
	/// A noise can redirect a search but never reveals an unseen actor's position
	/// or refreshes its pursuit timer. Leaving the chase volume ends memory early.
	pub fn decide(
		self,
		state: &mut Awareness,
		visible: bool,
		heard: bool,
		provoked: bool,
		inside_chase: bool,
	) -> Intent {
		if visible || provoked {
			state.tracking = true;
			state.lost = 0;
			return Intent::Pursue;
		}
		let searching = state.tracking;
		if searching && inside_chase {
			state.lost = state.lost.saturating_add(1);
			if state.lost < self.memory {
				return Intent::Pursue;
			}
		}
		*state = Awareness::default();
		if heard {
			Intent::Investigate
		} else if searching {
			Intent::Search
		} else {
			Intent::Patrol
		}
	}
}

/// Project a disallowed target back toward the actor's position. Probe sixteen
/// intervals, then refine the nearest sampled boundary five times. This only
/// checks the endpoint. Use [route] to test the intervening ground.
pub fn reachable(start: [f32; 2], goal: [f32; 2], allowed: impl Fn(f32, f32) -> bool) -> [f32; 2] {
	if !finite(start) || !finite(goal) {
		return start;
	}
	let sample = |i: f32| {
		let t = i / 16.;
		[
			start[0] * (1. - t) + goal[0] * t,
			start[1] * (1. - t) + goal[1] * t,
		]
	};
	if allowed(goal[0], goal[1]) {
		return goal;
	}
	for i in (0..16).rev() {
		let mut lo = i as f32;
		let mut hi = lo + 1.;
		let mut best = sample(lo);
		if !allowed(best[0], best[1]) {
			continue;
		}
		for _ in 0..5 {
			let mid = (lo + hi) / 2.;
			let p = sample(mid);
			if allowed(p[0], p[1]) {
				best = p;
				lo = mid;
			} else {
				hi = mid;
			}
		}
		return best;
	}
	start
}

/// Return the first point on the shortest clear path through local waypoints.
/// The callback tests the whole directed segment, including body clearance.
/// Returns None for invalid points, excess waypoints or a disconnected goal.
/// The caller can retain the waypoint until arrival or a change in obstacles.
pub fn route(
	start: [f32; 2],
	goal: [f32; 2],
	waypoints: &[[f32; 2]],
	clear: impl Fn([f32; 2], [f32; 2]) -> bool,
) -> Option<[f32; 2]> {
	if waypoints.len() > MAX_WAYPOINTS
		|| !finite(start)
		|| !finite(goal)
		|| !waypoints.iter().copied().all(finite)
	{
		return None;
	}
	if clear(start, goal) {
		return Some(goal);
	}
	// Dijkstra over the visible edges. Keep the first hop with each cost to
	// avoid allocating a graph or walking predecessor chains in the guest.
	let mut cost = [f32::INFINITY; MAX_WAYPOINTS];
	let mut first = [start; MAX_WAYPOINTS];
	let mut visited = [false; MAX_WAYPOINTS];
	let mut best = f32::INFINITY;
	let mut result = None;
	let mut from = start;
	let mut travelled = 0.;
	let mut hop = None;
	loop {
		let mut next = None;
		let mut minimum = best;
		for (i, &point) in waypoints.iter().enumerate() {
			if visited[i] || point == start || point == goal {
				continue;
			}
			let candidate = travelled + distance(from, point);
			if candidate < cost[i] && candidate < best && clear(from, point) {
				cost[i] = candidate;
				first[i] = hop.unwrap_or(point);
			}
			if cost[i] < minimum {
				next = Some(i);
				minimum = cost[i];
			}
		}
		let Some(i) = next else { return result };
		visited[i] = true;
		from = waypoints[i];
		travelled = cost[i];
		hop = Some(first[i]);
		let total = travelled + distance(from, goal);
		if total < best && clear(from, goal) {
			result = hop;
			best = total;
		}
	}
}

fn finite(point: [f32; 2]) -> bool {
	point.into_iter().all(f32::is_finite)
}

fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
	(a[0] - b[0]).hypot(a[1] - b[1])
}
