//! Shared XZ bins for weather columns and short-lived particle sweeps. This
//! index is allocated on first use and updated with the collision snapshot.
use super::{CachedCollider, CollisionWorld, Shape, projectile::sphere_contact};
use crate::{Bounds3, collider::ColliderInteraction, components::ParticleCollisionSettings};
use glam::Vec3;
use std::collections::HashMap;

const CELL: f64 = 8.;
const MAX_BIN_CELLS: i64 = 64;
const MAX_PARTICLE_VISITS: usize = 1_000_000;

#[derive(Default)]
pub(super) struct ParticleIndex {
	bins: HashMap<(i32, i32), Vec<usize>>,
	wide: Vec<usize>,
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn sparse_weather_queries_stay_local_with_thousands_of_colliders() {
		let mut records = Vec::new();
		for x in 0..48 {
			for z in 0..48 {
				let p = Vec3::new(x as f32 * 3., 4., z as f32 * 3.);
				let i = records.len();
				records.push(CachedCollider {
					key: crate::EntityKey::new(format!("roof-{i}")).unwrap(),
					entity_index: i,
					bounds: Bounds3::new((p - Vec3::ONE).to_array(), (p + Vec3::ONE).to_array())
						.unwrap(),
					shape: Shape::Box,
					interaction: ColliderInteraction {
						layers: 2,
						mask: 8,
						sensor: false,
					},
				});
			}
		}
		let world = CollisionWorld {
			matrix: crate::collision::InteractionMatrix::ALLOW_ALL,
			records,
			indices: Default::default(),
			ordered: Default::default(),
			stats: Default::default(),
			particle_index: Default::default(),
		};
		let settings = ParticleCollisionSettings {
			layers: 8,
			mask: 2,
			require_open_sky: false,
		};
		let mut queries = ParticleQueries::new(&world);
		let _ = queries.blocked(settings, Vec3::ZERO, Vec3::Y, false);
		let before = queries.remaining;
		let started = std::time::Instant::now();
		for i in 0..2048 {
			let p = Vec3::new((i % 47) as f32 * 3., 8., (i / 47) as f32 * 3.);
			assert!(!queries.blocked(settings, p, p - Vec3::Y, false));
		}
		let visited = before - queries.remaining;
		eprintln!(
			"2,048 weather segments, 2,304 colliders: {visited} candidates in {:?}",
			started.elapsed()
		);
		assert!(visited < 40_000);
	}
}

fn range(min: [f32; 3], max: [f32; 3]) -> Option<(i32, i32, i32, i32)> {
	let cell = |value: f32| (f64::from(value) / CELL).floor() as i32;
	let (a, b, c, d) = (cell(min[0]), cell(max[0]), cell(min[2]), cell(max[2]));
	let w = i64::from(b) - i64::from(a) + 1;
	let h = i64::from(d) - i64::from(c) + 1;
	(w <= MAX_BIN_CELLS && h <= MAX_BIN_CELLS && w * h <= MAX_BIN_CELLS).then_some((a, b, c, d))
}

impl ParticleIndex {
	fn new(records: &[CachedCollider]) -> Self {
		let mut grid = Self::default();
		for (i, c) in records.iter().enumerate() {
			grid.insert(i, c.bounds);
		}
		grid
	}
	fn insert(&mut self, i: usize, bounds: Bounds3) {
		if let Some((a, b, c, d)) = range(bounds.min(), bounds.max()) {
			for x in a..=b {
				for z in c..=d {
					self.bins.entry((x, z)).or_default().push(i);
				}
			}
		} else {
			self.wide.push(i);
		}
	}
	pub(super) fn replace(&mut self, i: usize, from: Bounds3, to: Bounds3) {
		let old = range(from.min(), from.max());
		if old == range(to.min(), to.max()) {
			return;
		}
		if let Some((a, b, c, d)) = old {
			for x in a..=b {
				for z in c..=d {
					if let Some(cell) = self.bins.get_mut(&(x, z)) {
						cell.retain(|&v| v != i);
						if cell.is_empty() {
							self.bins.remove(&(x, z));
						}
					}
				}
			}
		} else {
			self.wide.retain(|&v| v != i);
		}
		self.insert(i, to);
	}
}

pub(crate) struct ParticleQueries<'a> {
	world: &'a CollisionWorld,
	remaining: usize,
}

impl<'a> ParticleQueries<'a> {
	pub(crate) fn new(world: &'a CollisionWorld) -> Self {
		Self {
			world,
			remaining: MAX_PARTICLE_VISITS,
		}
	}
	pub(crate) fn blocked(
		&mut self,
		s: ParticleCollisionSettings,
		start: Vec3,
		end: Vec3,
		sky: bool,
	) -> bool {
		if s.layers == 0 || s.mask == 0 {
			return false;
		}
		if !start.is_finite() || !end.is_finite() {
			return true;
		}
		let q = self.world;
		let grid = q
			.particle_index
			.get_or_init(|| ParticleIndex::new(&q.records));
		let interaction = ColliderInteraction {
			layers: s.layers,
			mask: s.mask,
			sensor: false,
		};
		let mut hit = |i: usize| {
			let Some(left) = self.remaining.checked_sub(1) else {
				return true;
			};
			self.remaining = left;
			let c = &q.records[i];
			if !q.matrix.allows_blocking(interaction, c.interaction) {
				return false;
			}
			let lo = c.bounds.min();
			let hi = c.bounds.max();
			if sky {
				if start.y > hi[1]
					|| start.x < lo[0]
					|| start.x > hi[0]
					|| start.z < lo[2]
					|| start.z > hi[2]
				{
					return false;
				}
				return match &c.shape {
					Shape::Heightfield(f) => {
						f.height(start.x, start.z).is_some_and(|y| y >= start.y)
					}
					Shape::Box => true,
					Shape::Sphere { center, radius } => {
						let dx = start.x - center.x;
						let dz = start.z - center.z;
						let h = radius * radius - dx * dx - dz * dz;
						h >= 0. && start.y <= center.y + h.sqrt()
					}
					Shape::ParticleSurface(f) => {
						f.segment_hit(start, Vec3::new(start.x, hi[1] + 1., start.z))
					}
				};
			}
			let delta = end - start;
			if !(0..3).all(|a| start[a].min(end[a]) <= hi[a] && start[a].max(end[a]) >= lo[a]) {
				return false;
			}
			match &c.shape {
				Shape::Box => {
					(0..3).all(|a| (lo[a]..=hi[a]).contains(&start[a]))
						|| c.bounds.ray_distance(start, delta, 1.).is_some()
				}
				Shape::Sphere { center, radius } => {
					start.distance_squared(*center) <= radius * radius
						|| sphere_contact(*center, *radius, start, delta).is_some()
				}
				Shape::Heightfield(f) => f.sweep(start.as_dvec3(), delta.as_dvec3(), 0.).is_some(),
				Shape::ParticleSurface(f) => f.segment_hit(start, end),
			}
		};
		let Some((a, b, c, d)) = range(start.min(end).to_array(), start.max(end).to_array()) else {
			return (0..q.records.len()).any(hit);
		};
		if grid.wide.iter().copied().any(&mut hit) {
			return true;
		}
		for x in a..=b {
			for z in c..=d {
				if let Some(bin) = grid.bins.get(&(x, z))
					&& bin.iter().copied().any(&mut hit)
				{
					return true;
				}
			}
		}
		false
	}
}
