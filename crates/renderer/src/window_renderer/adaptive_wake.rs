//! Bounded redraw scheduling for views whose only animation is exposure.

/// Continue for five e-folds, leaving under 0.7% of the initial EV error.
const SETTLE_TIME_CONSTANTS: f32 = 5.0;

#[derive(Default)]
pub(super) struct AdaptiveWake {
	remaining_seconds: f32,
	measurement_changed: bool,
	camera: Option<[f32; 16]>,
}

impl AdaptiveWake {
	pub(super) fn invalidate(&mut self) {
		self.measurement_changed = true;
	}

	pub(super) fn observe_camera(&mut self, view_projection: [f32; 16]) {
		if self.camera != Some(view_projection) {
			self.camera = Some(view_projection);
			self.invalidate();
		}
	}

	pub(super) fn reset(&mut self) {
		self.remaining_seconds = 0.0;
		self.measurement_changed = true;
		self.camera = None;
	}

	/// A redraw after a settled idle interval starts metering its changed inputs
	/// from the current EV without attributing the elapsed idle time to the change.
	pub(super) fn has_active_interval(&self) -> bool {
		self.remaining_seconds > 0.0
	}

	pub(super) fn wants_frames(&self) -> bool {
		self.measurement_changed || self.has_active_interval()
	}

	/// Pass the same bounded delta that was consumed by the GPU for this frame.
	pub(super) fn consume(&mut self, delta_seconds: f32, slower_time_constant_seconds: f32) {
		if self.measurement_changed {
			self.remaining_seconds = slower_time_constant_seconds * SETTLE_TIME_CONSTANTS;
			self.measurement_changed = false;
		}
		self.remaining_seconds = (self.remaining_seconds - delta_seconds).max(0.0);
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn steady_inputs_stop_after_five_time_constants() {
		let mut budget = AdaptiveWake::default();
		budget.reset();
		assert!(budget.wants_frames());
		budget.observe_camera([0.0; 16]);
		budget.consume(0.0, 1.0);
		for _ in 0..19 {
			budget.observe_camera([0.0; 16]);
			budget.consume(0.25, 1.0);
			assert!(budget.wants_frames());
		}
		budget.consume(0.25, 1.0);
		assert!(!budget.wants_frames());
		assert!(!budget.has_active_interval());
	}

	#[test]
	fn moving_camera_and_authored_changes_renew_without_dropping_active_interval() {
		let mut budget = AdaptiveWake::default();
		for order in 0..100 {
			budget.observe_camera([order as f32; 16]);
			budget.consume(0.25, 0.05);
		}
		assert!(!budget.has_active_interval());
		budget.invalidate();
		assert!(budget.wants_frames());
		budget.consume(0.0, 0.5);
		assert!(budget.has_active_interval());
		for order in 0..100 {
			budget.observe_camera([order as f32; 16]);
			budget.consume(0.125, 0.05);
			assert!(budget.has_active_interval());
		}
	}
}
