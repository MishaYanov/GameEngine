use super::{MAX_PARTICLES_PER_EMITTER, Particle};
use std::collections::VecDeque;

/// Iteration stays in birth order, and touches only live slots. Every released
/// slot goes to the tail of the free queue, including impact and expiry.
#[derive(Clone)]
pub(super) struct ParticlePool {
	slots: Vec<Particle>,
	live: Vec<usize>,
	free: VecDeque<usize>,
	limit: usize,
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn preallocated_slots_recycle_in_release_order_and_only_visit_live_particles() {
		let mut pool = ParticlePool::new(Some(3));
		let ptr = pool.slots.as_ptr();
		for age in 0..3 {
			pool.push(Particle {
				age_steps: age,
				..Default::default()
			});
		}
		pool.retain_mut(|p| p.age_steps == 1);
		pool.push(Particle::default());
		pool.push(Particle::default());
		assert_eq!(pool.live, [1, 0, 2]);
		assert_eq!(pool.slots.as_ptr(), ptr);
		pool.retain_mut(|_| false);
		let mut visits = 0;
		pool.retain_mut(|_| {
			visits += 1;
			true
		});
		assert_eq!(visits, 0);
		assert_eq!(pool.iter().count(), 0);
	}
}

impl ParticlePool {
	pub(super) fn new(capacity: Option<u16>) -> Self {
		let reserved = capacity.map_or(0, usize::from);
		Self {
			slots: vec![Particle::default(); reserved],
			live: Vec::with_capacity(reserved),
			free: (0..reserved).collect(),
			limit: capacity.map_or(MAX_PARTICLES_PER_EMITTER, usize::from),
		}
	}
	pub(super) fn push(&mut self, particle: Particle) {
		if self.live.len() >= self.limit {
			return;
		}
		let slot = if let Some(i) = self.free.pop_front() {
			self.slots[i] = particle;
			i
		} else {
			let i = self.slots.len();
			self.slots.push(particle);
			i
		};
		self.live.push(slot);
	}
	pub(super) fn retain_mut(&mut self, mut keep: impl FnMut(&mut Particle) -> bool) {
		self.live.retain(|&slot| {
			if keep(&mut self.slots[slot]) {
				true
			} else {
				self.free.push_back(slot);
				false
			}
		});
	}
	pub(super) fn iter(&self) -> impl Iterator<Item = &Particle> {
		self.live.iter().map(|&i| &self.slots[i])
	}
	pub(super) fn len(&self) -> usize {
		self.live.len()
	}
	pub(super) fn is_empty(&self) -> bool {
		self.live.is_empty()
	}
	pub(super) fn available(&self) -> usize {
		self.limit - self.live.len()
	}
}
