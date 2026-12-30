use super::{CharacterControllerSettings, CharacterState};
use crate::{
	EntityKey, animation::RootMotionDelta, collision::CollisionWorld,
	simulation_session::RegionMovementGuard, world::RuntimeWorld,
};
use glam::Vec3;

fn deadline(tick: u64, window: u32) -> Result<u64, String> {
	tick.checked_add(u64::from(window))
		.ok_or_else(|| "Character deadline overflow".into())
}
fn live(until: Option<u64>, tick: u64) -> bool {
	until.is_some_and(|end| tick <= end)
}
fn approach(current: Vec3, target: Vec3, maximum: f32) -> Vec3 {
	let difference = target - current;
	let length = difference.length();
	if length <= maximum || length == 0. {
		target
	} else {
		current + difference * (maximum / length)
	}
}
fn supported(
	cast: &crate::collision::BodyCast,
	body: crate::Bounds3,
	offset: Vec3,
	min_up: f32,
) -> bool {
	cast.flat_support
		&& cast
			.contact
			.as_ref()
			.is_some_and(|c| -c.normal[1] + 1e-6 >= min_up)
		&& cast.obstacle_bounds.is_some_and(|top| {
			[0, 2].into_iter().all(|axis| {
				(body.max()[axis] + offset[axis]).min(top.max()[axis])
					- (body.min()[axis] + offset[axis]).max(top.min()[axis])
					>= 0.001
			})
		})
}
impl CollisionWorld {
	/// Sweep a standing character one short XZ step from a hypothetical world
	/// position. The caller supplies a shared candidate budget for the search.
	/// This checks clearance and support without moving the body or spending
	/// simulation ticks. Only actual controller movement confirms a route.
	pub fn probe_character_step(
		&self,
		world: &RuntimeWorld,
		key: &EntityKey,
		from: [f32; 3],
		delta: [f32; 2],
		budget: &mut usize,
	) -> Result<Option<[f32; 3]>, String> {
		let index = world.entity_index(key).ok_or("Missing character")?;
		let owner = &world.data().entities[index];
		let settings = &owner
			.character_controller
			.as_ref()
			.filter(|c| c.enabled)
			.ok_or("Missing Character Controller")?
			.settings;
		let origin = Vec3::from_array(owner.transform.position);
		let offset = Vec3::from_array(from) - origin;
		let planar = Vec3::new(delta[0], 0., delta[1]);
		let height = settings.step_height;
		let mut across = offset;
		if self
			.cast_body(world, key, offset, planar, budget)?
			.contact
			.is_some()
		{
			if height == 0. {
				return Ok(None);
			}
			let up = self.cast_body(world, key, offset, Vec3::Y * height, budget)?;
			if up.contact.is_some() {
				return Ok(None);
			}
			across += up.applied;
			if self
				.cast_body(world, key, across, planar, budget)?
				.contact
				.is_some()
			{
				return Ok(None);
			}
		}
		across += planar;
		let drop = (across.y - offset.y) + height + settings.ground_probe;
		let down = self.cast_body(world, key, across, -Vec3::Y * drop, budget)?;
		let landing = across + down.applied;
		let min_up = settings.min_up();
		let support = supported(&down, self.body_bounds(key)?, landing, min_up)
			|| down
				.contact
				.as_ref()
				.and_then(|c| self.terrain_grade(c, min_up))
				.is_some_and(|g| g.0);
		Ok(support.then_some((origin + landing).to_array()))
	}
}

#[allow(clippy::too_many_arguments)]
pub(super) fn solve(
	world: &RuntimeWorld,
	collisions: &CollisionWorld,
	key: &EntityKey,
	old: &CharacterState,
	movement: [f32; 2],
	press: bool,
	s: &CharacterControllerSettings,
	tick: u64,
	dt: f32,
	root_motion: Option<RootMotionDelta>,
	region_movement: &RegionMovementGuard,
	budget: &mut usize,
) -> Result<(Vec3, CharacterState), String> {
	let mut next = old.clone();
	let body = collisions.body_bounds(key)?;
	let pre = collisions.cast_body(world, key, Vec3::ZERO, -Vec3::Y * s.ground_probe, budget)?;
	let min_up = s.min_up();
	let grounded = old.velocity[1] <= 0. && supported(&pre, body, Vec3::ZERO, min_up);
	if grounded {
		next.jump_available = true;
		next.coyote_until = Some(deadline(tick, s.coyote_ticks)?);
	}
	if press {
		next.jump_buffer_until = Some(deadline(tick, s.jump_buffer_ticks)?);
	}
	let jump = next.jump_available
		&& (grounded || live(next.coyote_until, tick))
		&& live(next.jump_buffer_until, tick);
	let mut velocity = Vec3::from_array(old.velocity);
	let speed = s
		.crouch
		.as_ref()
		.filter(|_| old.crouched)
		.map_or(s.walk_speed, |c| c.speed);
	let horizontal = approach(
		Vec3::new(velocity.x, 0., velocity.z),
		Vec3::new(movement[0], 0., movement[1]) * speed,
		if grounded && !jump {
			s.ground_acceleration * dt
		} else {
			s.air_acceleration * dt
		},
	);
	velocity.x = horizontal.x;
	velocity.z = horizontal.z;
	if jump {
		velocity.y = s.jump_speed;
		next.jump_available = false;
		next.coyote_until = None;
		next.jump_buffer_until = None;
		next.jumped_at_tick = Some(tick);
	} else if grounded {
		velocity.y = 0.;
	}
	velocity.y = (velocity.y - s.gravity * dt).max(-s.max_fall_speed);
	let impact = (-velocity.y).max(0.);
	let mut requested = velocity * dt;
	if let Some(motion) = root_motion {
		// Root displacement contributes only to this cast. The motor retains its own acceleration history.
		requested.x =
			requested.x * (1.0 - motion.motor_weight) + motion.displacement.x * motion.motor_weight;
		requested.z =
			requested.z * (1.0 - motion.motor_weight) + motion.displacement.y * motion.motor_weight;
	}
	let terrain_grade = pre
		.contact
		.as_ref()
		.and_then(|c| collisions.terrain_grade(c, min_up))
		.filter(|g| g.0);
	if grounded
		&& !jump
		&& terrain_grade.is_some()
		&& let Some(c) = &pre.contact
	{
		let n = Vec3::from_array(c.normal);
		requested.y = -(n.x * requested.x + n.z * requested.z) / n.y + requested.y.min(0.);
	}
	let requested_movement = region_movement.clamp(body, requested);
	requested = requested_movement.delta;
	let (applied, contacts) = collisions.slide_body(world, key, requested, min_up, budget)?;
	let accepted_movement = region_movement.clamp(body, applied);
	let mut applied = accepted_movement.delta;
	let wall = contacts.iter().any(|c| c.normal[1].abs() < 0.01);
	for contact in &contacts {
		let normal = Vec3::from_array(contact.normal);
		if let Some((walkable, _)) = collisions.terrain_grade(contact, min_up) {
			if walkable {
				if velocity.y <= 0. {
					velocity.y = 0.;
				}
				continue;
			}
			let uphill = Vec3::new(normal.x, 0., normal.z).normalize_or_zero();
			velocity -= uphill * velocity.dot(uphill).max(0.);
		}
		velocity -= normal * velocity.dot(normal).max(0.);
	}
	let mut step_support = None;
	let planar = Vec3::new(requested.x, 0., requested.z);
	if grounded && !jump && wall && s.step_height > 0. && planar.length_squared() > 1e-12 {
		let up = collisions.cast_body(world, key, Vec3::ZERO, Vec3::Y * s.step_height, budget)?;
		if up.contact.is_none() {
			let forward = collisions.cast_body(world, key, up.applied, planar, budget)?;
			if forward.contact.is_none() {
				let raised = up.applied + forward.applied;
				let down = collisions.cast_body(
					world,
					key,
					raised,
					-Vec3::Y * (s.step_height + s.ground_probe),
					budget,
				)?;
				let candidate = raised + down.applied;
				if !region_movement.clamp(body, candidate).blocked()
					&& supported(&down, body, candidate, min_up)
					&& candidate.y <= s.step_height + 0.0002
					&& candidate.y >= -s.ground_probe - 0.0002
					&& candidate.dot(planar.normalize()) > applied.dot(planar.normalize()) + 0.0002
				{
					applied = candidate;
					step_support = down.contact;
					velocity = horizontal;
				}
			}
		}
	}
	next.grounded = false;
	next.support = None;
	next.support_normal = None;
	next.blocked_by = contacts
		.iter()
		.find(|contact| {
			collisions
				.terrain_grade(contact, min_up)
				.map_or(contact.normal[1] > -0.999, |g| !g.0)
		})
		.map(|contact| contact.entity.clone());
	if let Some(support) = step_support {
		next.blocked_by = None;
		next.grounded = true;
		next.support_normal = Some(support.normal.map(|axis| -axis));
		next.support = Some(support.entity);
	} else if !jump && velocity.y <= 0. {
		let follow = if grounded {
			terrain_grade.map_or(0., |(_, grade)| grade * planar.length())
		} else {
			0.
		};
		let mut probe_depth = s.ground_probe + follow;
		// The walk motor can follow a lower tread by the same height it can step up.
		// Count height from the previous body position, including any descent already swept.
		if grounded && applied.x.hypot(applied.z) > 0.0001 {
			probe_depth = probe_depth.max(s.step_height + applied.y + 0.0001);
		}
		let post = collisions.cast_body(world, key, applied, -Vec3::Y * probe_depth, budget)?;
		if !region_movement
			.clamp(body, applied + post.applied)
			.blocked()
			&& supported(&post, body, applied, min_up)
			&& (grounded
				|| contacts.iter().any(|c| {
					c.normal[1] < -0.999 || collisions.terrain_grade(c, min_up).is_some_and(|g| g.0)
				}) || !old.initialized)
		{
			applied += post.applied;
			next.grounded = true;
			next.support_normal = post.contact.as_ref().map(|c| c.normal.map(|axis| -axis));
			next.support = post.contact.map(|c| c.entity);
			velocity.y = 0.;
		}
	}
	if next.grounded {
		next.jump_available = true;
		if old.initialized && !old.grounded {
			next.landed_at_tick = Some(tick);
			next.impact_speed = impact;
		}
	}
	if jump
		&& applied.y <= 0.0
		&& (requested_movement.blocks_vertical_motion()
			|| accepted_movement.blocks_vertical_motion())
	{
		next.jumped_at_tick = old.jumped_at_tick;
		next.jump_available = old.jump_available;
		next.coyote_until = old.coyote_until;
	}
	requested_movement.stop_velocity(&mut velocity);
	accepted_movement.stop_velocity(&mut velocity);
	next.velocity = velocity.to_array();
	next.applied_delta = applied.to_array();
	next.planar_speed = Vec3::new(applied.x, 0., applied.z).length() / dt;
	next.initialized = true;
	next.tick = tick;
	if !applied.is_finite() || !velocity.is_finite() {
		return Err("Character motion is nonfinite".into());
	}
	Ok((applied, next))
}
