//! Camera transitions sample the live destination and follow the short yaw arc.
use engine_core::Camera;

#[derive(Clone, Copy, PartialEq)]
pub struct Blend {
	position: [f32; 3],
	yaw: f32,
	pitch: f32,
	fov: f32,
	duration: u32,
	elapsed: u32,
}

impl Blend {
	pub(super) fn start(from: &Camera, duration: u32) -> Result<Self, String> {
		if !(1..=3600).contains(&duration) {
			return Err("Camera blend needs 1 to 3600 fixed ticks".into());
		}
		Ok(Self {
			position: from.position,
			yaw: from.yaw,
			pitch: from.pitch,
			fov: from.vertical_fov,
			duration,
			elapsed: 1,
		})
	}

	pub(super) fn next(self) -> Option<Self> {
		(self.elapsed + 1 < self.duration).then_some(Self {
			elapsed: self.elapsed + 1,
			..self
		})
	}

	pub(super) fn apply(self, camera: &mut Camera) {
		let t = self.elapsed as f32 / self.duration as f32;
		let t = t * t * (3. - 2. * t);
		for (value, start) in camera.position.iter_mut().zip(self.position) {
			*value = start + (*value - start) * t;
		}
		let angle = camera.yaw - self.yaw;
		camera.yaw = self.yaw + angle.sin().atan2(angle.cos()) * t;
		camera.pitch = self.pitch + (camera.pitch - self.pitch) * t;
		camera.vertical_fov = self.fov + (camera.vertical_fov - self.fov) * t;
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn follows_live_target_across_yaw_wrap_and_releases_on_final_tick() {
		let start = Camera {
			yaw: 3.1,
			position: [0.; 3],
			..Default::default()
		};
		let mut end = Camera {
			yaw: -3.1,
			position: [4.; 3],
			..Default::default()
		};
		let blend = Blend::start(&start, 4).unwrap().next().unwrap();
		blend.apply(&mut end);
		assert_eq!(end.position, [2.; 3]);
		assert!((end.yaw - std::f32::consts::PI).abs() < 0.001);
		assert!(blend.next().unwrap().next().is_none());
		assert!(Blend::start(&start, 0).is_err());
	}
}
