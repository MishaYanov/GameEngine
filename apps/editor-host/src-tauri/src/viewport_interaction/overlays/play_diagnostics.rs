//! Read only committed Play state. Keep these lines out of Game and camera previews.
use super::{box_lines, Bounds3, EditorLine, EditorVisuals, Vec3};
use gameplay_catalog::project_gameplay::{target_ray, TargetRay};
use runtime::{editor::EditorSession, simulation_session::HeldGripPreview};

const SUPPORT: [f32; 4] = [0.35, 1., 0.42, 1.];
const BLOCKED: [f32; 4] = [1., 0.2, 0.16, 1.];
const AIM: [f32; 4] = [1., 0.84, 0.12, 1.];
const RIG: [f32; 4] = [0.74, 0.47, 1., 1.];
const BODY: [f32; 4] = [0.2, 0.95, 0.95, 1.];
const MAX_CHARACTERS: usize = 32;

struct Overlay<'a> {
	visuals: &'a mut EditorVisuals,
	width: f32,
}

impl Overlay<'_> {
	fn line(&mut self, a: Vec3, b: Vec3, color: [f32; 4]) {
		if self.visuals.lines.len() < renderer::MAX_EDITOR_LINES
			&& a.is_finite()
			&& b.is_finite()
			&& a != b
		{
			self.visuals.lines.push(EditorLine {
				start: a.into(),
				end: b.into(),
				color,
				width: self.width,
				depth_test: false,
			});
		}
	}

	fn outline(&mut self, bounds: Bounds3, color: [f32; 4]) {
		if self.visuals.lines.len() + 12 <= renderer::MAX_EDITOR_LINES {
			box_lines(self.visuals, bounds, color, self.width);
		}
	}

	fn marker(&mut self, at: Vec3, color: [f32; 4]) {
		for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
			self.line(at - axis * 0.055, at + axis * 0.055, color);
		}
	}

	fn aim(&mut self, ray: TargetRay) {
		let end = Vec3::from(ray.end);
		self.line(ray.origin.into(), end, AIM);
		if let Some(normal) = ray.normal {
			self.marker(end, AIM);
			self.line(end, end + Vec3::from(normal) * 0.35, SUPPORT);
		}
	}

	fn grip(&mut self, grip: HeldGripPreview) {
		let current = Vec3::from(grip.current);
		self.line(grip.eye.into(), current, RIG);
		self.marker(current, RIG);
		if grip.reach_scale < 1. {
			self.line(current, grip.rest.into(), BLOCKED);
			self.marker(grip.rest.into(), BLOCKED);
		}
	}

	fn body(&mut self, bounds: Bounds3, normal: Option<[f32; 3]>, delta: [f32; 3]) {
		self.outline(bounds, BODY);
		let min = Vec3::from(bounds.min());
		let max = Vec3::from(bounds.max());
		let feet = ((min + max) * 0.5).with_y(min.y);
		self.line(feet - Vec3::from(delta), feet, BODY);
		if let Some(normal) = normal {
			self.marker(feet, SUPPORT);
			self.line(feet, feet + Vec3::from(normal) * 0.45, SUPPORT);
		}
	}
}

pub(super) fn append(session: &EditorSession, visuals: &mut EditorVisuals, dpi: f64) {
	let mut overlay = Overlay {
		visuals,
		width: (2.25 * dpi as f32).clamp(0.1, 32.),
	};
	if let Some(ray) = target_ray(session) {
		overlay.aim(ray);
	}
	if let Some(rig) = session.first_person_state().filter(|rig| !rig.target_lost) {
		let camera = session.render_camera();
		let eye = Vec3::from(camera.position);
		overlay.marker(eye, RIG);
		if let Some(bounds) = session.play_collider_bounds(&rig.target.key) {
			let center = (Vec3::from(bounds.min()) + Vec3::from(bounds.max())) * 0.5;
			overlay.line(center, eye, RIG);
		}
		if let Some(grip) = session.play_held_grip() {
			overlay.grip(grip);
		}
	}
	for motion in session.play_character_motion().take(MAX_CHARACTERS) {
		if let Some(bounds) = session.play_collider_bounds(&motion.entity.key) {
			overlay.body(bounds, motion.support_normal, motion.applied_delta);
		}
		for key in [motion.blocked_by, motion.stand_blocked_by]
			.into_iter()
			.flatten()
		{
			if let Some(bounds) = session.play_collider_bounds(&key) {
				overlay.outline(bounds, BLOCKED);
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn support_starts_at_the_live_foot_plane_and_uses_the_surface_normal() {
		let mut visuals = EditorVisuals::default();
		let mut overlay = Overlay {
			visuals: &mut visuals,
			width: 2.,
		};
		overlay.body(
			Bounds3::new([1., 2., 3.], [3., 3., 5.]).unwrap(),
			Some([0.6, 0.8, 0.]),
			[0.25, 0., 0.],
		);
		let normal = visuals.lines.last().unwrap();
		assert_eq!(normal.start, [2., 2., 4.]);
		assert_eq!(normal.color, SUPPORT);
		assert!(Vec3::from(normal.end).abs_diff_eq(Vec3::new(2.27, 2.36, 4.), 1e-5));
		assert_eq!(visuals.lines[12].start, [1.75, 2., 4.]);
	}

	#[test]
	fn ray_misses_and_idle_grips_have_no_false_contact_markers() {
		let mut visuals = EditorVisuals::default();
		let mut overlay = Overlay {
			visuals: &mut visuals,
			width: 2.,
		};
		overlay.aim(TargetRay {
			origin: [0.; 3],
			end: [0., 0., -2.],
			normal: None,
			entity: None,
			distance: 2.,
		});
		assert_eq!(overlay.visuals.lines.len(), 1);
		let grip = HeldGripPreview {
			eye: [0.; 3],
			rest: [0., 0., -1.],
			current: [0., 0., -0.9],
			reach_scale: 1.,
		};
		overlay.grip(grip);
		assert!(overlay
			.visuals
			.lines
			.iter()
			.all(|line| line.color != BLOCKED));
		overlay.grip(HeldGripPreview {
			reach_scale: 0.9,
			..grip
		});
		let gap = visuals
			.lines
			.iter()
			.find(|line| line.color == BLOCKED)
			.unwrap();
		assert_eq!(gap.start, grip.current);
		assert_eq!(gap.end, grip.rest);
	}
}
