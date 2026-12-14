use super::*;
use std::time::Duration;

const MAX_CONTEXT_PRESS: Duration = Duration::from_millis(500);
const FLY_SPEED: f32 = 5.0;
const FLY_BOOST_SPEED: f32 = 15.0;
const FLY_SUSTAINED_BOOST_SPEED: f32 = 30.0;
const FLY_BOOST_HOLD_SECONDS: f32 = 0.75;
const FLY_BOOST_RAMP_SECONDS: f32 = 0.35;

impl ViewportInteraction {
	pub fn take_context_click(&mut self) -> Option<SceneContextClick> {
		self.context_click.take()
	}

	pub fn tracking_context_press(&self) -> bool {
		self.navigation
			.as_ref()
			.is_some_and(|nav| nav.context_press.is_some())
	}

	pub(super) fn can_open_context_menu(
		&self,
		workspace: &EditorWorkspace,
		modifiers: &ViewportModifiersDto,
	) -> bool {
		self.can_author(workspace)
			&& !workspace.backend.session().has_transaction()
			&& self.placement.is_none()
			&& !(modifiers.alt || modifiers.control || modifiers.shift || modifiers.super_key)
	}

	pub(super) fn context_click_at_release(
		&self,
		workspace: &EditorWorkspace,
		input: &ViewportInputDto,
		extent: [u32; 2],
		press: Option<&ContextPress>,
	) -> Option<SceneContextClick> {
		let press = press?;
		let [x, y] = input.position?;
		let session = workspace.backend.session();
		if !self.can_open_context_menu(workspace, &input.modifiers)
			|| session.revision() != press.revision
			|| press.started.elapsed() > MAX_CONTEXT_PRESS
			|| Vec2::new(x as f32, y as f32).distance(press.origin) >= press.threshold
			|| x < 0.0
			|| x >= f64::from(extent[0])
			|| y < 0.0
			|| y >= f64::from(extent[1])
		{
			return None;
		}
		let ray = self
			.camera
			.ray([x, y], extent, self.settings.projection)
			.ok()?;
		let snap = self.settings.snap.then_some(self.settings.move_snap);
		let plane_normal = tools::plane_basis(self.settings.plane).0;
		let plane_hit = ray.plane(Vec3::ZERO, plane_normal);
		let position = plane_hit
			.and_then(|point| tools::snap_in_plane(point, plane_normal, snap))
			.map(|point| point.to_array());
		let surface_hit = tools::pick_contact(ray, &self.targets, &HashSet::new());
		let measurement_position = surface_hit
			.map(|(point, _)| point)
			.or(plane_hit)
			.filter(|point| point.is_finite())
			.map(|point| point.to_array());
		let play_position = match surface_hit {
			Some((point, normal)) => (normal.y >= 0.7).then(|| point.to_array()),
			None if session
				.project()
				.world_regions
				.iter()
				.any(|region| &region.scene == session.active_scene_id()) =>
				{
					// Cells can omit the persistent ground mesh. The Play command
					// validates collision support even when only the edit plane is visible.
					ray.plane(Vec3::ZERO, Vec3::Y).map(|point| point.to_array())
				}
			None => None,
		};
		Some(SceneContextClick {
			workspace_generation: workspace.generation,
			revision: session.revision(),
			scene_id: session.active_scene_id().clone(),
			normalized: [x / f64::from(extent[0]), y / f64::from(extent[1])],
			position,
			play_position,
			measurement_position,
		})
	}

	pub(super) fn selected_bounds(&self, workspace: &EditorWorkspace) -> Option<Bounds3> {
		workspace
			.backend
			.session()
			.selection()
			.iter()
			.filter_map(|key| {
				self.target_indices
					.get(key.as_str())
					.map(|&index| self.targets[index].bounds)
			})
			.reduce(Bounds3::union)
	}

	pub(super) fn frame_selection(
		&mut self,
		workspace: &EditorWorkspace,
		extent: [u32; 2],
	) -> Result<(), String> {
		let bounds = self
			.selected_bounds(workspace)
			.or_else(|| {
				self.targets
					.iter()
					.map(|target| target.bounds)
					.reduce(Bounds3::union)
			})
			.ok_or("There is no renderable entity to frame")?;
		self.camera
			.frame(bounds, extent[0].max(1) as f32 / extent[1].max(1) as f32);
		Ok(())
	}

	pub(super) fn scene_shortcut(&self, code: &str, control: bool) -> Option<ViewportActionDto> {
		use ViewportActionDto::{FrameSelection, Orient, SetProjection, SetTool, Zoom};
		use ViewportOrientation::{Back, Bottom, Front, Left, Right, Top};
		use ViewportProjection::{Orthographic, Perspective};
		use ViewportTool::{Hand, Move, Rotate, Scale};
		Some(match (code, control) {
			("KeyQ", false) => SetTool { tool: Hand },
			("KeyW", false) => SetTool { tool: Move },
			("KeyE", false) => SetTool { tool: Rotate },
			("KeyR", false) => SetTool { tool: Scale },
			("KeyF" | "NumpadDecimal", false) => FrameSelection,
			("NumpadAdd", false) => Zoom { factor: 0.87 },
			("NumpadSubtract", false) => Zoom { factor: 1.0 / 0.87 },
			("Numpad1", false) => Orient { orientation: Front },
			("Numpad1", true) => Orient { orientation: Back },
			("Numpad3", false) => Orient { orientation: Right },
			("Numpad3", true) => Orient { orientation: Left },
			("Numpad7", false) => Orient { orientation: Top },
			("Numpad7", true) => Orient {
				orientation: Bottom,
			},
			("Numpad5", false) => SetProjection {
				projection: match self.settings.projection {
					Perspective => Orthographic,
					Orthographic => Perspective,
				},
			},
			_ => return None,
		})
	}

	pub(super) fn orbit_key(
		&mut self,
		code: &str,
		workspace: &mut EditorWorkspace,
	) -> Result<bool, String> {
		let step = std::f32::consts::PI / 12.0;
		let (yaw, pitch) = match code {
			"Numpad2" => (0.0, step),
			"Numpad4" => (step, 0.0),
			"Numpad6" => (-step, 0.0),
			"Numpad8" => (0.0, -step),
			"Numpad9" => (std::f32::consts::PI, -2.0 * self.camera.pitch),
			_ => return Ok(false),
		};
		self.cancel_transform(workspace)?;
		self.end_navigation();
		self.click = None;
		self.camera.orbit_angles(Vec2::new(yaw, pitch));
		self.changed();
		Ok(true)
	}

	pub(super) fn end_navigation(&mut self) {
		if self.navigation.take().is_some() {
			self.keys.clear();
			self.changed();
		}
	}

	pub fn is_flying(&self) -> bool {
		self.navigation
			.as_ref()
			.is_some_and(|nav| nav.mode == NavigationMode::Fly)
	}

	pub(super) fn persistent_fly(&self) -> bool {
		self.navigation
			.as_ref()
			.is_some_and(|nav| nav.walk_origin.is_some())
	}

	pub(super) fn restore_walk_camera(&mut self) {
		if let Some(original) = self
			.navigation
			.as_mut()
			.and_then(|nav| nav.walk_origin.take())
		{
			self.camera = original;
		}
	}

	pub fn look_from_fly_motion(&mut self, delta: [f64; 2]) {
		let mut delta = Vec2::new(delta[0] as f32, delta[1] as f32);
		if !delta.is_finite() || delta == Vec2::ZERO {
			return;
		}
		let Some(navigation) = self
			.navigation
			.as_mut()
			.filter(|nav| nav.mode == NavigationMode::Fly)
		else {
			return;
		};
		if let Some(press) = navigation.context_press.as_mut() {
			press.fly_motion += delta;
			if press.fly_motion.length() < press.threshold {
				return;
			}
			delta = press.fly_motion;
			navigation.context_press = None;
		}
		// Device motion is relative, independent of the cursor reaching an edge.
		self.camera.look(delta * 0.35);
		self.changed();
	}

	pub(super) fn fly_movement(&self) -> Vec3 {
		let down = |key: &str| if self.keys.contains(key) { 1.0 } else { 0.0 };
		Vec3::new(
			down("KeyD") - down("KeyA"),
			down("KeyE") - down("KeyQ"),
			down("KeyW") - down("KeyS"),
		)
	}
	/// Recover keys pressed before Fly or Walk started. Release events then
	/// clear the held state as usual.
	pub fn seed_fly_keys(&mut self, held: impl IntoIterator<Item=String>) {
		if !self.focused || !self.is_flying() {
			return;
		}
		self.keys = held.into_iter().collect();
		let uses_camera = self.fly_movement() != Vec3::ZERO || self.fly_boost_held();
		if let Some(navigation) = self.navigation.as_mut().filter(|_| uses_camera) {
			navigation.context_press = None;
		}
	}

	pub(super) fn hold_fly_key(&mut self, code: &str) {
		if matches!(
			code,
			"KeyW" | "KeyA" | "KeyS" | "KeyD" | "KeyQ" | "KeyE" | "ShiftLeft" | "ShiftRight"
		) && self.keys.insert(code.into())
		{
			if let Some(navigation) = self.navigation.as_mut() {
				navigation.context_press = None;
			}
			self.reset_fly_boost_if_idle();
		}
	}

	pub fn reconcile_fly_shift(&mut self, held: bool) {
		if !self.focused {
			return;
		}
		let Some(navigation) = self
			.navigation
			.as_mut()
			.filter(|nav| nav.mode == NavigationMode::Fly)
		else {
			return;
		};
		navigation.fly_shift = held;
		if held {
			navigation.context_press = None;
		} else {
			self.keys.remove("ShiftLeft");
			self.keys.remove("ShiftRight");
		}
		self.reset_fly_boost_if_idle();
	}

	fn fly_boost_held(&self) -> bool {
		self.navigation.as_ref().is_some_and(|nav| nav.fly_shift)
			|| self.keys.contains("ShiftLeft")
			|| self.keys.contains("ShiftRight")
	}

	pub(super) fn reset_fly_boost_if_idle(&mut self) {
		let idle = !self.fly_boost_held() || self.fly_movement() == Vec3::ZERO;
		if let Some(navigation) = self.navigation.as_mut().filter(|_| idle) {
			navigation.fly_boost_seconds = 0.0;
		}
	}

	pub fn needs_camera_tick(&self) -> bool {
		self.focused && self.is_flying() && self.fly_movement() != Vec3::ZERO
	}

	pub fn camera_tick(&mut self, seconds: f32) {
		if !self.needs_camera_tick() || !seconds.is_finite() || seconds <= 0.0 {
			return;
		}
		let movement = self.fly_movement();
		let boost_held = self.fly_boost_held();
		let navigation = self.navigation.as_mut().expect("active fly navigation");
		navigation.context_press = None;
		let speed = if boost_held {
			navigation.fly_boost_seconds = (navigation.fly_boost_seconds + seconds)
				.min(FLY_BOOST_HOLD_SECONDS + FLY_BOOST_RAMP_SECONDS);
			let progress = ((navigation.fly_boost_seconds - FLY_BOOST_HOLD_SECONDS)
				/ FLY_BOOST_RAMP_SECONDS)
				.clamp(0.0, 1.0);
			FLY_BOOST_SPEED + (FLY_SUSTAINED_BOOST_SPEED - FLY_BOOST_SPEED) * progress
		} else {
			navigation.fly_boost_seconds = 0.0;
			FLY_SPEED
		};
		self.camera
			.fly(movement, seconds.min(0.05), speed * self.settings.fly_speed);
		self.changed();
	}

	pub fn captured(&self) -> bool {
		self.navigation.is_some()
			|| self.drag.is_some()
			|| self.click.is_some()
			|| self.terrain_drawing()
			|| self.placement.as_ref().and_then(|placement| placement.linked.as_ref())
				.is_some_and(|linked| linked.pressed)
	}

	pub fn cancel_pointer_gesture(
		&mut self,
		workspace: &mut EditorWorkspace,
	) -> Result<bool, String> {
		let placed_press = self.update_linked_placement_press(false);
		let terrain = self.terrain_drawing();
		if terrain {
			self.cancel_terrain(workspace);
		}
		let pointer_navigation = self
			.navigation
			.as_ref()
			.is_some_and(|navigation| navigation.button.is_some());
		if self.drag.is_none() && self.click.is_none() && !pointer_navigation {
			return Ok(terrain || placed_press);
		}
		if self.drag.is_some() {
			self.cancel_transform(workspace)?;
		}
		self.click = None;
		if pointer_navigation {
			self.end_navigation();
		}
		self.context_click = None;
		self.changed();
		Ok(true)
	}
}
