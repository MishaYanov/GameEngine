//! Read-only gameplay queries over the synchronized simulation snapshot.
use super::{
	CachedCollider, ColliderInteraction, CollisionWorld, EntityKey, MAX_CANDIDATES, MAX_CONTACTS,
	Shape, consume_candidates, geometry::OrientedBox,
};
use glam::{DVec3, Vec3};

/// Reciprocal layer and mask filtering uses the same project matrix as movement.
/// By default all layers participate, except sensors and particle-only geometry.
#[derive(Clone, Copy, Debug)]
pub struct QueryFilter<'a> {
	pub layers: u32,
	pub mask: u32,
	pub include_sensors: bool,
	pub exclude: Option<&'a EntityKey>,
}

impl Default for QueryFilter<'_> {
	fn default() -> Self {
		Self {
			layers: u32::MAX,
			mask: u32::MAX,
			include_sensors: false,
			exclude: None,
		}
	}
}

/// World-space contact. The entity key belongs to the queried scene snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct RayHit {
	pub entity: EntityKey,
	pub position: [f32; 3],
	pub normal: [f32; 3],
	pub distance: f32,
}

struct Probe {
	from: DVec3,
	delta: DVec3,
	radius: f64,
}

impl Probe {
	fn sphere(from: [f32; 3], to: [f32; 3], radius: f32) -> Result<Self, String> {
		let from = Vec3::from_array(from).as_dvec3();
		let delta = Vec3::from_array(to).as_dvec3() - from;
		if !from.is_finite() || !delta.as_vec3().is_finite() || !radius.is_finite() || radius <= 0.
		{
			return Err(
				"Sphere query needs finite endpoints, displacement and positive radius".into(),
			);
		}
		Ok(Self {
			from,
			delta,
			radius: radius.into(),
		})
	}

	fn ray_contact(&self, collider: &CachedCollider) -> Option<(f64, Vec3)> {
		let Self { from, delta, .. } = *self;
		match &collider.shape {
			Shape::Box => OrientedBox::from_bounds(collider.bounds).segment(from, delta, true),
			Shape::Heightfield(field) => field.sweep(from, delta, 0.).map(|(t, n)| (t, -n)),
			Shape::Compound(parts) => parts
				.iter()
				.filter_map(|(_, part)| part.part_segment(from, delta, true))
				.min_by(|(a, _), (b, _)| a.total_cmp(b)),
			shape => shape.part_segment(from, delta, true),
		}
	}

	fn blocked(&self, collider: &CachedCollider) -> bool {
		let Self {
			from,
			delta,
			radius,
		} = *self;
		let moving = delta != DVec3::ZERO;
		let part_blocked = |part: &Shape| {
			part.part_penetrates_sphere(from, radius)
				|| moving && part.part_sphere_cast(from, delta, radius).is_some()
		};
		match &collider.shape {
			Shape::Box => {
				let shape = OrientedBox::from_bounds(collider.bounds);
				shape.penetrates_sphere(from, radius)
					|| moving && shape.sweep_sphere(from, radius, delta).is_some()
			}
			Shape::Heightfield(field) => {
				field.penetrates_sphere(from, radius)
					|| moving && field.sweep(from, delta, radius).is_some()
			}
			Shape::Compound(parts) => parts.iter().any(|(_, part)| part_blocked(part)),
			shape => part_blocked(shape),
		}
	}
}

impl CollisionWorld {
	/// Finds the nearest hit along a direction of arbitrary nonzero length.
	/// The range is inclusive, in world units. Equal distances resolve by entity key.
	pub fn raycast(
		&self,
		origin: [f32; 3],
		direction: [f32; 3],
		max_distance: f32,
		filter: QueryFilter<'_>,
	) -> Result<Option<RayHit>, String> {
		let from = Vec3::from_array(origin).as_dvec3();
		let direction = Vec3::from_array(direction)
			.as_dvec3()
			.try_normalize()
			.ok_or("Ray direction must be finite and nonzero")?;
		let delta = direction * f64::from(max_distance);
		if max_distance <= 0. || !(from + delta).as_vec3().is_finite() {
			return Err("Ray needs finite endpoints and a positive range".into());
		}
		let probe = Probe {
			from,
			delta,
			radius: 0.,
		};
		let mut best: Option<(f64, &EntityKey, Vec3)> = None;
		self.visit_query(&probe, filter, |collider| {
			if let Some((time, normal)) = probe.ray_contact(collider)
				&& best.is_none_or(|(old, key, _)| time < old || time == old && collider.key < *key)
			{
				best = Some((time, &collider.key, normal));
			}
			Ok(true)
		})?;
		Ok(best.map(|(time, entity, normal)| RayHit {
			entity: entity.clone(),
			position: (from + delta * time).as_vec3().to_array(),
			normal: normal.to_array(),
			distance: (time * f64::from(max_distance)) as f32,
		}))
	}

	/// Checks initial penetration and sweeps along the entire path. Equal
	/// endpoints are a stationary test. Terrain is one-sided, as for movement.
	pub fn sphere_clear(
		&self,
		from: [f32; 3],
		to: [f32; 3],
		radius: f32,
		filter: QueryFilter<'_>,
	) -> Result<bool, String> {
		let probe = Probe::sphere(from, to, radius)?;
		self.visit_query(&probe, filter, |collider| Ok(!probe.blocked(collider)))
	}

	/// Returns penetrating colliders once each, in stable key order.
	pub fn overlap_sphere(
		&self,
		center: [f32; 3],
		radius: f32,
		filter: QueryFilter<'_>,
	) -> Result<Vec<EntityKey>, String> {
		let probe = Probe::sphere(center, center, radius)?;
		let mut hits = Vec::new();
		self.visit_query(&probe, filter, |collider| {
			if probe.blocked(collider) {
				if hits.len() >= MAX_CONTACTS {
					return Err("Sphere query exceeds the collision contact limit".into());
				}
				hits.push(collider.key.clone());
			}
			Ok(true)
		})?;
		hits.sort_unstable();
		Ok(hits)
	}

	/// Returns false when the visitor requested an early stop.
	fn visit_query<'a>(
		&'a self,
		probe: &Probe,
		filter: QueryFilter<'_>,
		mut visit: impl FnMut(&'a CachedCollider) -> Result<bool, String>,
	) -> Result<bool, String> {
		let source = ColliderInteraction {
			layers: filter.layers,
			mask: filter.mask,
			sensor: false,
		};
		let end = probe.from + probe.delta;
		let min = probe.from.min(end) - DVec3::splat(probe.radius);
		let max = probe.from.max(end) + DVec3::splat(probe.radius);
		let mut remaining = MAX_CANDIDATES;
		for entry in &self.ordered {
			consume_candidates(&mut remaining, 1)?;
			let collider = &self.records[entry.index];
			let low = Vec3::from_array(collider.bounds.min()).as_dvec3();
			if low.x > max.x {
				break;
			}
			let high = Vec3::from_array(collider.bounds.max()).as_dvec3();
			if low.cmpgt(max).any()
				|| high.cmplt(min).any()
				|| filter.exclude == Some(&collider.key)
				|| collider.interaction.sensor && !filter.include_sensors
				|| !self.matrix.allows_pair(source, collider.interaction)
				|| matches!(collider.shape, Shape::ParticleSurface(_))
			{
				continue;
			}
			let casts = if probe.radius > 0. && probe.delta != DVec3::ZERO {
				2
			} else {
				1
			};
			if let Shape::Compound(parts) = &collider.shape {
				consume_candidates(&mut remaining, parts.len())?;
			}
			consume_candidates(&mut remaining, casts * collider.shape.mesh_query_work())?;
			if !visit(collider)? {
				return Ok(false);
			}
		}
		Ok(true)
	}
}
