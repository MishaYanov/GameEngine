//! Reused coarse index for static world bounds. It only schedules tests.

use engine_core::{Bounds3, visibility::Frustum};

const AXIS: usize = 16;
const CELL_COUNT: usize = AXIS * AXIS;
pub(super) const MAX_INDEX_ENTRIES: usize = 32_768;

#[derive(Default)]
pub(super) struct StaticBoundsIndex {
	bins: Vec<BoundsBin>,
	entries: Vec<IndexedBounds>,
	membership: Vec<u8>,
}

struct BoundsBin {
	bounds: Bounds3,
	start: usize,
	end: usize,
}

struct IndexedBounds {
	object: usize,
	bounds: Bounds3,
	bin: usize,
}

impl StaticBoundsIndex {
	pub(super) fn rebuild(&mut self, count: usize, bounds: impl Iterator<Item = (usize, Bounds3)>) {
		self.entries.clear();
		self.bins.clear();
		self.membership.clear();
		self.membership.resize(count.min(MAX_INDEX_ENTRIES), 0);
		let mut world = None;
		for (object, bounds) in bounds {
			if object >= self.membership.len() {
				continue;
			}
			self.entries.push(IndexedBounds {
				object,
				bounds,
				bin: 0,
			});
			world = Some(world.map_or(bounds, |world: Bounds3| world.union(bounds)));
		}
		let Some(world) = world else {
			return;
		};
		let min = world.min().map(f64::from);
		let max = world.max().map(f64::from);
		let axis_bin = |value: f64, axis: usize| {
			let span = max[axis] - min[axis];
			if span == 0.0 {
				0
			} else {
				(((value - min[axis]) / span * AXIS as f64) as usize).min(AXIS - 1)
			}
		};
		for entry in &mut self.entries {
			let low = entry.bounds.min().map(f64::from);
			let high = entry.bounds.max().map(f64::from);
			let [x0, x1] = [axis_bin(low[0], 0), axis_bin(high[0], 0)];
			let [z0, z1] = [axis_bin(low[2], 2), axis_bin(high[2], 2)];
			// Objects extending across bins are tested through one aggregate
			// overflow node with their true conservative bounds.
			entry.bin = if x0 == x1 && z0 == z1 {
				x0 + AXIS * z0
			} else {
				CELL_COUNT
			};
		}
		self.entries
			.sort_unstable_by_key(|entry| (entry.bin, entry.object));
		let mut start = 0;
		while let Some(first) = self.entries.get(start) {
			let mut bounds = first.bounds;
			let mut end = start + 1;
			while let Some(entry) = self.entries.get(end).filter(|entry| entry.bin == first.bin) {
				bounds = bounds.union(entry.bounds);
				end += 1;
			}
			self.bins.push(BoundsBin { bounds, start, end });
			start = end;
		}
	}

	pub(super) fn select_visible(&mut self, frustum: &Frustum) -> usize {
		self.membership.fill(0);
		let mut skipped = 0;
		for bin in &self.bins {
			let members = &self.entries[bin.start..bin.end];
			if frustum.intersects(bin.bounds) {
				for entry in members {
					self.membership[entry.object] = 1;
				}
			} else {
				skipped += members.len();
			}
		}
		skipped
	}

	/// A stale or missing entry only disables testing. Camera culling still
	/// compares current transforms and full-detail bounds.
	pub(super) fn should_test(&self, object: usize) -> bool {
		self.membership
			.get(object)
			.is_some_and(|member| *member != 0)
	}

	pub(super) fn indexed_count(&self) -> usize {
		self.entries.len()
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use glam::Mat4;

	#[test]
	fn bins_filter_known_offscreen_bounds_and_exclude_untracked_entries() {
		let mut index = StaticBoundsIndex::default();
		let inside = Bounds3::new([-0.2, -0.2, 0.4], [0.2, 0.2, 0.4]).unwrap();
		let outside = Bounds3::new([100.0, -0.2, 0.4], [100.1, 0.2, 0.4]).unwrap();
		index.rebuild(5, [(0, inside), (4, outside)].into_iter());
		let frustum = Frustum::from_view_projection(Mat4::IDENTITY).unwrap();
		assert_eq!(index.select_visible(&frustum), 1);
		assert!(index.should_test(0));
		assert!(!index.should_test(1));
		assert!(!index.should_test(4));
	}

	#[test]
	fn straddling_bounds_use_global_lane_and_keep_all_interesting_candidates() {
		let mut index = StaticBoundsIndex::default();
		let crossing = Bounds3::new([-100.0, -0.2, 0.2], [100.0, 0.2, 0.4]).unwrap();
		index.rebuild(1, [(0, crossing)].into_iter());
		assert_eq!(index.entries[0].bin, CELL_COUNT);
		let frustum = Frustum::from_view_projection(Mat4::IDENTITY).unwrap();
		assert_eq!(index.select_visible(&frustum), 0);
		assert!(index.should_test(0));
	}
}
