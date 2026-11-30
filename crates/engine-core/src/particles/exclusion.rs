//! Bounded, static world-space exclusion for one continuous emitter.

use glam::Vec3;

pub(super) const MAX_EXCLUSION_BOXES: usize = 16;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct ExclusionBox {
	min: Vec3,
	max: Vec3,
}

impl ExclusionBox {
	pub(super) fn new(center: [f32; 3], half_extents: [f32; 3]) -> Result<Self, String> {
		let center = Vec3::from_array(center);
		let half = Vec3::from_array(half_extents);
		let min = center - half;
		let max = center + half;
		if !min.is_finite()
			|| !max.is_finite()
			|| !min.cmplt(max).all()
			|| half.min_element() <= 0.0
		{
			return Err("Particle exclusion requires a finite box with positive extents".into());
		}
		Ok(Self { min, max })
	}

	pub(super) fn contains(self, point: Vec3) -> bool {
		point.cmpge(self.min).all() && point.cmple(self.max).all()
	}

	pub(super) fn intersects_segment(self, start: Vec3, end: Vec3) -> bool {
		// Reject most drops without any division.
		if start.max(end).cmplt(self.min).any() || start.min(end).cmpgt(self.max).any() {
			return false;
		}
		let mut enter: f32 = 0.0;
		let mut leave: f32 = 1.0;
		for axis in 0..3 {
			let delta = end[axis] - start[axis];
			if delta == 0.0 {
				continue;
			}
			let near = (self.min[axis] - start[axis]) / delta;
			let far = (self.max[axis] - start[axis]) / delta;
			enter = enter.max(near.min(far));
			leave = leave.min(near.max(far));
		}
		enter <= leave
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn shelter_blocks_births_and_drops_crossing_a_thin_roof_in_one_step() {
		let roof = ExclusionBox::new([0.0, 1.0, 0.0], [1.0, 0.2, 1.0]).unwrap();
		assert!(roof.contains(Vec3::Y));
		assert!(roof.intersects_segment(Vec3::Y * 3.0, Vec3::ZERO));
		assert!(!roof.intersects_segment(Vec3::new(2.0, 3.0, 0.0), Vec3::new(2.0, 0.0, 0.0)));
		assert!(ExclusionBox::new([0.0; 3], [0.0, 1.0, 1.0]).is_err());
	}
}
