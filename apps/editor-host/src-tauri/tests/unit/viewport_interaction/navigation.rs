use super::*;

#[test]
fn navigation_and_view_preferences_never_change_authored_camera_revision_or_history() {
	let fixture = Fixture::new(2);
	let mut workspace = fixture.open();
	let mut controller = controller(&mut workspace);
	select(&mut workspace, &["entity-0"]);
	let original = serde_json::to_value(workspace.backend.snapshot().unwrap()).unwrap();
	let original_position = controller.camera.position();
	for action in [
		ViewportActionDto::Zoom { factor: 0.8 },
		ViewportActionDto::FrameSelection,
		ViewportActionDto::Orient {
			orientation: ViewportOrientation::Top,
		},
		ViewportActionDto::SetGrid { visible: false },
		ViewportActionDto::SetFlySpeed { multiplier: 4.0 },
		ViewportActionDto::SetOverlays { visible: false },
		ViewportActionDto::SetOverlays { visible: true },
		ViewportActionDto::SetGridSpacing { spacing: 0.25 },
		ViewportActionDto::SetSnap { enabled: true },
		ViewportActionDto::SetPlane {
			plane: ViewportPlane::Xy,
		},
		ViewportActionDto::SetSpace {
			space: ViewportSpace::Local,
		},
		ViewportActionDto::SetPivot {
			pivot: ViewportPivot::Center,
		},
		ViewportActionDto::SetShading {
			shading: ViewportShading::Unlit,
		},
		ViewportActionDto::SetShowVertices { visible: true },
	] {
		controller.action(action, &mut workspace, EXTENT).unwrap();
	}
	let mut down = event("pointer_down", [200.0, 200.0], Some("left"));
	down.modifiers.alt = true;
	send(&mut controller, &mut workspace, down);
	send(
		&mut controller,
		&mut workspace,
		event("pointer_move", [240.0, 220.0], None),
	);
	send(
		&mut controller,
		&mut workspace,
		event("pointer_up", [240.0, 220.0], Some("left")),
	);
	send(
		&mut controller,
		&mut workspace,
		event("pointer_down", [200.0, 200.0], Some("middle")),
	);
	send(
		&mut controller,
		&mut workspace,
		event("pointer_move", [220.0, 250.0], None),
	);
	send(
		&mut controller,
		&mut workspace,
		event("pointer_up", [220.0, 250.0], Some("middle")),
	);
	let mut wheel = event("wheel_lines", [200.0, 200.0], None);
	wheel.delta = Some([0.0, 2.0]);
	send(&mut controller, &mut workspace, wheel);
	let state = controller.state();
	assert_eq!(state.settings.shading, ViewportShading::Unlit);
	assert!(state.settings.show_vertices);
	assert_ne!(controller.camera.position(), original_position);
	assert_eq!(
		serde_json::to_value(workspace.backend.snapshot().unwrap()).unwrap(),
		original
	);
	assert!(!workspace.backend.session().is_dirty());
	assert!(!workspace.backend.session().state().can_undo);
}

#[test]
fn scene_switches_restore_editor_camera_bookmarks_without_authoring_camera_data() {
	let fixture = Fixture::new(1);
	let mut workspace = fixture.open();
	let mut controller = controller(&mut workspace);
	let first_id = workspace.backend.session().active_scene_id().clone();
	let second_id = runtime::scene_catalog::SceneId::new("second").unwrap();
	let document = (*workspace.backend.session().authored_document()).clone();
	command(
		&mut workspace,
		Command::AddScene {
			id: second_id.clone(),
			asset_path: "scenes/second.json".into(),
			document,
		},
	);
	controller.camera.pivot = Vec3::new(2.0, 3.0, 4.0);
	controller.camera.distance = 7.0;
	let first_pose = controller.camera.position();
	command(
		&mut workspace,
		Command::SwitchScene {
			scene_id: second_id,
		},
	);
	controller.sync(&mut workspace).unwrap();
	controller.camera.pivot = Vec3::new(-5.0, 8.0, 1.0);
	controller.camera.distance = 12.0;
	command(&mut workspace, Command::SwitchScene { scene_id: first_id });
	let authored_camera = workspace
		.backend
		.session()
		.authored_document()
		.camera
		.clone();
	let revision = workspace.backend.session().revision();
	controller.sync(&mut workspace).unwrap();
	assert!((controller.camera.position() - first_pose).length() < 1e-5);
	assert_eq!(
		workspace.backend.session().authored_document().camera,
		authored_camera
	);
	assert_eq!(workspace.backend.session().revision(), revision);
}

#[test]
fn scene_keyboard_requires_focus_and_preserves_transform_shortcuts() {
	let fixture = Fixture::new(1);
	let mut workspace = fixture.open();
	let mut controller = controller(&mut workspace);
	let initial = controller.settings.tool;
	send(&mut controller, &mut workspace, key("KeyR"));
	assert_eq!(controller.settings.tool, initial);
	focus_keyboard(&mut controller, &mut workspace);
	for (code, tool) in [
		("KeyQ", ViewportTool::Hand),
		("KeyW", ViewportTool::Move),
		("KeyE", ViewportTool::Rotate),
		("KeyR", ViewportTool::Scale),
	] {
		send(&mut controller, &mut workspace, key(code));
		assert_eq!(controller.settings.tool, tool);
	}
	send(&mut controller, &mut workspace, key("Escape"));
	send(&mut controller, &mut workspace, key("KeyQ"));
	assert!(!controller.state().focused);
	assert_eq!(controller.settings.tool, ViewportTool::Scale);
}

#[test]
fn scene_right_click_returns_a_scoped_work_plane_point_without_moving_the_camera() {
	let fixture = Fixture::new(1);
	let mut workspace = fixture.open();
	let mut controller = controller(&mut workspace);
	controller.camera.orient(ViewportOrientation::Top);
	controller.settings.plane = ViewportPlane::Xz;
	controller.settings.snap = true;
	controller.settings.move_snap = 0.5;
	let position = pixel(&controller, Vec3::new(0.6, 0.0, 0.6));
	let initial = controller.camera.position();
	let yaw = controller.camera.yaw;
	let snapshot = workspace.backend.snapshot().unwrap();

	send(
		&mut controller,
		&mut workspace,
		event("pointer_down", position, Some("right")),
	);
	controller.look_from_fly_motion([1.0, -1.0]);
	assert!(controller.is_flying());
	assert!(controller.take_context_click().is_none());
	send(
		&mut controller,
		&mut workspace,
		event("pointer_up", position, Some("right")),
	);

	let result = controller.take_context_click().expect("short right click");
	assert_eq!(result.workspace_generation, workspace.generation);
	assert_eq!(result.revision, snapshot.revision);
	assert_eq!(result.scene_id, snapshot.active_scene_id);
	assert_eq!(
		result.normalized,
		[
			position[0] / f64::from(EXTENT[0]),
			position[1] / f64::from(EXTENT[1])
		]
	);
	assert_eq!(result.position, Some([0.5, 0.0, 0.5]));
	let measurement = Vec3::from_array(result.measurement_position.unwrap());
	assert!(measurement.abs_diff_eq(Vec3::new(0.6, 0.0, 0.6), 1.0e-4));
	assert_eq!(controller.camera.position(), initial);
	assert_eq!(controller.camera.yaw, yaw);
	assert!(!controller.captured());
	assert!(controller.take_context_click().is_none());
	assert_eq!(workspace.backend.session().revision(), snapshot.revision);
}

#[test]
fn scene_guides_restore_and_fly_speed_scales_the_same_input() {
	let fixture = Fixture::new(1);
	let mut workspace = fixture.open();
	let mut view = controller(&mut workspace);
	let guides = view.visuals(&workspace, EXTENT, 1.0).unwrap();
	assert_ne!(guides, EditorVisuals::default());
	for visible in [false, true] {
		view.action(
			ViewportActionDto::SetOverlays { visible },
			&mut workspace,
			EXTENT,
		)
		.unwrap();
		let actual = view.visuals(&workspace, EXTENT, 1.0).unwrap();
		if visible {
			assert_eq!(actual, guides);
		} else {
			assert_eq!(actual, EditorVisuals::default());
		}
	}

	let mut distance = |multiplier| {
		let mut view = controller(&mut workspace);
		view.action(
			ViewportActionDto::SetFlySpeed { multiplier },
			&mut workspace,
			EXTENT,
		)
		.unwrap();
		focus_keyboard(&mut view, &mut workspace);
		send(
			&mut view,
			&mut workspace,
			event("pointer_down", [320.0, 260.0], Some("right")),
		);
		send(&mut view, &mut workspace, key("KeyW"));
		let initial = view.camera.position();
		view.camera_tick(0.05);
		view.camera.position().distance(initial)
	};
	let normal = distance(1.0);
	assert!(normal > 0.0);
	assert!((distance(4.0) / normal - 4.0).abs() < 0.001);
}

#[test]
fn scene_right_drag_and_fly_keys_continue_to_control_the_camera() {
	let fixture = Fixture::new(1);
	let mut workspace = fixture.open();
	let mut controller = controller(&mut workspace);
	focus_keyboard(&mut controller, &mut workspace);
	let point = [320.0, 260.0];
	let initial = controller.camera.position();
	let yaw = controller.camera.yaw;

	send(
		&mut controller,
		&mut workspace,
		event("pointer_down", point, Some("right")),
	);
	controller.look_from_fly_motion([11.0, 4.0]);
	assert_ne!(controller.camera.yaw, yaw);
	send(
		&mut controller,
		&mut workspace,
		event("pointer_up", point, Some("right")),
	);
	assert!(controller.take_context_click().is_none());

	send(
		&mut controller,
		&mut workspace,
		event("pointer_down", point, Some("right")),
	);
	send(&mut controller, &mut workspace, key("KeyW"));
	assert!(controller.needs_camera_tick());
	controller.camera_tick(0.05);
	assert!(!controller.camera.position().abs_diff_eq(initial, 1.0e-5));
	send(
		&mut controller,
		&mut workspace,
		event("pointer_up", point, Some("right")),
	);
	assert!(!controller.captured());
	assert!(controller.take_context_click().is_none());
}

#[test]
fn scene_fly_accepts_keys_already_held_when_right_button_takes_focus() {
	let fixture = Fixture::new(1);
	let mut workspace = fixture.open();
	let mut controller = controller(&mut workspace);
	let point = [320.0, 260.0];
	let initial = controller.camera.position();
	let direction = controller.camera.forward();

	controller.seed_fly_keys(["KeyW".into()]);
	assert!(!controller.needs_camera_tick());
	focus_keyboard(&mut controller, &mut workspace);
	send(
		&mut controller,
		&mut workspace,
		event("pointer_down", point, Some("right")),
	);
	controller.seed_fly_keys(["KeyW".into()]);

	assert!(!controller.tracking_context_press());
	assert!(controller.needs_camera_tick());
	controller.camera_tick(0.05);
	let traveled = controller.camera.position() - initial;
	assert!(traveled.abs_diff_eq(direction * 0.25, 1.0e-5));

	let mut up = key("KeyW");
	up.kind = "key_up".into();
	send(&mut controller, &mut workspace, up);
	assert!(!controller.needs_camera_tick());
	send(
		&mut controller,
		&mut workspace,
		event("pointer_up", point, Some("right")),
	);
	assert!(controller.take_context_click().is_none());
	assert!(!controller.captured());

	send(
		&mut controller,
		&mut workspace,
		event("pointer_down", point, Some("right")),
	);
	controller.seed_fly_keys(["KeyD".into()]);
	controller
		.set_keyboard_focus(false, &mut workspace)
		.unwrap();
	assert!(!controller.needs_camera_tick());
	assert!(!controller.captured());
}

#[test]
fn scene_walk_recovers_a_held_direction_and_shift_and_clears_them_on_blur() {
	let fixture = Fixture::new(1);
	let mut workspace = fixture.open();
	let mut controller = controller(&mut workspace);
	focus_keyboard(&mut controller, &mut workspace);

	let mut walk = key("Backquote");
	walk.modifiers.shift = true;
	send(&mut controller, &mut workspace, walk.clone());
	assert!(controller.persistent_fly());
	let start = controller.camera.position();
	controller.seed_fly_keys(["KeyW".into(), "ShiftRight".into()]);
	controller.camera_tick(0.05);
	assert!((controller.camera.position().distance(start) - 0.75).abs() < 1.0e-5);

	controller
		.set_keyboard_focus(false, &mut workspace)
		.unwrap();
	focus_keyboard(&mut controller, &mut workspace);
	send(&mut controller, &mut workspace, walk);
	assert!(!controller.needs_camera_tick());

	controller.reconcile_fly_shift(true);
	assert!(!controller.needs_camera_tick());
	let mut repeated_direction = key("KeyW");
	repeated_direction.repeat = true;
	send(&mut controller, &mut workspace, repeated_direction);
	let start = controller.camera.position();
	controller.camera_tick(0.05);
	assert!((controller.camera.position().distance(start) - 0.75).abs() < 1.0e-5);

	send(&mut controller, &mut workspace, key("ShiftLeft"));
	controller.reconcile_fly_shift(false);
	let start = controller.camera.position();
	controller.camera_tick(0.05);
	assert!((controller.camera.position().distance(start) - 0.25).abs() < 1.0e-5);
}

#[test]
fn scene_fly_shift_accelerates_after_a_continuous_hold_and_resets_at_idle() {
	let fixture = Fixture::new(1);
	let mut workspace = fixture.open();
	let mut controller = controller(&mut workspace);
	focus_keyboard(&mut controller, &mut workspace);
	send(
		&mut controller,
		&mut workspace,
		event("pointer_down", [320.0, 260.0], Some("right")),
	);
	controller.seed_fly_keys(["KeyW".into(), "ShiftLeft".into()]);

	let displacement = |controller: &mut ViewportInteraction| {
		let before = controller.camera.position();
		controller.camera_tick(0.05);
		controller.camera.position().distance(before)
	};
	let initial_boost = displacement(&mut controller);
	assert!((initial_boost - 0.75).abs() < 1.0e-5);
	for _ in 0..17 {
		controller.camera_tick(0.05);
	}
	let ramp = displacement(&mut controller);
	assert!(ramp > 0.75 && ramp < 1.5);
	for _ in 0..6 {
		controller.camera_tick(0.05);
	}
	assert!((displacement(&mut controller) - 1.5).abs() < 1.0e-5);

	let mut stationary = key("KeyW");
	stationary.kind = "key_up".into();
	send(&mut controller, &mut workspace, stationary);
	assert!(!controller.needs_camera_tick());
	send(&mut controller, &mut workspace, key("KeyW"));
	assert!((displacement(&mut controller) - 0.75).abs() < 1.0e-5);

	let mut release = key("ShiftLeft");
	release.kind = "key_up".into();
	send(&mut controller, &mut workspace, release);
	assert!((displacement(&mut controller) - 0.25).abs() < 1.0e-5);
}

#[test]
fn scene_context_menu_discards_long_outside_modified_stale_and_play_input() {
	let fixture = Fixture::new(1);
	let mut workspace = fixture.open();
	let mut controller = controller(&mut workspace);
	let point = [320.0, 260.0];
	let down = event("pointer_down", point, Some("right"));
	let up = event("pointer_up", point, Some("right"));

	send(&mut controller, &mut workspace, down.clone());
	controller
		.navigation
		.as_mut()
		.unwrap()
		.context_press
		.as_mut()
		.unwrap()
		.started -= std::time::Duration::from_secs(1);
	send(&mut controller, &mut workspace, up.clone());
	assert!(controller.take_context_click().is_none());

	send(&mut controller, &mut workspace, down.clone());
	send(
		&mut controller,
		&mut workspace,
		event("pointer_move", [329.0, 260.0], None),
	);
	send(&mut controller, &mut workspace, up.clone());
	assert!(controller.take_context_click().is_none());

	let mut modified = down.clone();
	modified.modifiers.shift = true;
	send(&mut controller, &mut workspace, modified);
	send(&mut controller, &mut workspace, up.clone());
	assert!(controller.take_context_click().is_none());

	focus_keyboard(&mut controller, &mut workspace);
	send(&mut controller, &mut workspace, down.clone());
	assert!(controller.tracking_context_press());
	controller.reconcile_fly_shift(true);
	controller.reconcile_fly_shift(false);
	send(&mut controller, &mut workspace, up.clone());
	assert!(controller.take_context_click().is_none());

	send(&mut controller, &mut workspace, down.clone());
	send(
		&mut controller,
		&mut workspace,
		event("pointer_up", [-1.0, 260.0], Some("right")),
	);
	assert!(controller.take_context_click().is_none());

	send(&mut controller, &mut workspace, down.clone());
	select(&mut workspace, &["entity-0"]);
	send(&mut controller, &mut workspace, up.clone());
	assert!(controller.take_context_click().is_none());

	send(&mut controller, &mut workspace, down.clone());
	send(
		&mut controller,
		&mut workspace,
		event("blurred", point, None),
	);
	send(&mut controller, &mut workspace, up.clone());
	assert!(controller.take_context_click().is_none());

	command(&mut workspace, Command::StartPlay);
	send(&mut controller, &mut workspace, down);
	send(&mut controller, &mut workspace, up);
	assert!(controller.take_context_click().is_none());
}

#[test]
fn middle_mouse_modifiers_choose_orbit_pan_and_dolly() {
	let fixture = Fixture::new(1);
	let mut workspace = fixture.open();
	let mut controller = controller(&mut workspace);
	let initial = controller.camera.clone();
	let start = [300.0, 300.0];
	let end = [340.0, 330.0];
	send(
		&mut controller,
		&mut workspace,
		event("pointer_down", start, Some("middle")),
	);
	send(
		&mut controller,
		&mut workspace,
		event("pointer_up", start, Some("right")),
	);
	assert!(controller.captured());
	send(
		&mut controller,
		&mut workspace,
		event("pointer_move", end, None),
	);
	send(
		&mut controller,
		&mut workspace,
		event("pointer_up", end, Some("middle")),
	);
	assert!(!controller.captured());
	assert_ne!(controller.camera.yaw, initial.yaw);
	assert_eq!(controller.camera.pivot, initial.pivot);
	assert_eq!(controller.camera.distance, initial.distance);
	let orbit = controller.camera.clone();
	let mut pan = event("pointer_down", start, Some("middle"));
	pan.modifiers.shift = true;
	send(&mut controller, &mut workspace, pan);
	send(
		&mut controller,
		&mut workspace,
		event("pointer_move", end, None),
	);
	send(
		&mut controller,
		&mut workspace,
		event("pointer_up", end, Some("middle")),
	);
	assert_eq!(controller.camera.yaw, orbit.yaw);
	assert_eq!(controller.camera.distance, orbit.distance);
	assert_ne!(controller.camera.pivot, orbit.pivot);
	let panned = controller.camera.clone();
	let mut dolly = event("pointer_down", start, Some("middle"));
	dolly.modifiers.control = true;
	send(&mut controller, &mut workspace, dolly);
	send(
		&mut controller,
		&mut workspace,
		event("pointer_move", end, None),
	);
	send(
		&mut controller,
		&mut workspace,
		event("pointer_up", end, Some("middle")),
	);
	assert_eq!(controller.camera.pivot, panned.pivot);
	assert!(controller.camera.distance > panned.distance);
	assert!(controller.camera.ortho_height > panned.ortho_height);
}

#[test]
fn walk_uses_wasd_and_mouse_look_and_only_explicit_cancel_restores_the_camera() {
	let fixture = Fixture::new(1);
	let mut workspace = fixture.open();
	let mut controller = controller(&mut workspace);
	focus_keyboard(&mut controller, &mut workspace);
	send(&mut controller, &mut workspace, key("KeyE"));
	let initial = controller.camera.clone();
	for boundary in ["Escape", "right", "Enter"] {
		start_walk(&mut controller, &mut workspace);
		controller.look_from_fly_motion([50.0, 30.0]);
		assert_ne!(controller.camera.yaw, initial.yaw);
		assert!(controller
			.camera
			.position()
			.abs_diff_eq(initial.position(), 1.0e-5));
		send(&mut controller, &mut workspace, key("KeyW"));
		assert!(controller.needs_camera_tick());
		controller.camera_tick(0.05);
		assert!(!controller
			.camera
			.position()
			.abs_diff_eq(initial.position(), 1.0e-5));
		assert_eq!(controller.settings.tool, ViewportTool::Rotate);
		if boundary == "right" {
			send(
				&mut controller,
				&mut workspace,
				event("pointer_down", [300.0, 300.0], Some("right")),
			);
		} else {
			send(&mut controller, &mut workspace, key(boundary));
		}
		assert!(!controller.captured());
		assert!(!controller.needs_camera_tick());
		assert_eq!(controller.camera.yaw == initial.yaw, boundary != "Enter");
		if boundary == "Escape" {
			assert!(!controller.state().focused);
			focus_keyboard(&mut controller, &mut workspace);
		}
	}
	assert!(!workspace.backend.session().is_dirty());
}

#[test]
fn bookmarks_restore_exact_scene_view_and_reject_stale_or_invalid_inputs() {
	let fixture = Fixture::new(1);
	let mut workspace = fixture.open();
	let mut view = controller(&mut workspace);
	view.settings.projection = ViewportProjection::Orthographic;
	view.camera.ortho_height = 8.5;
	let saved = view.state().bookmark.unwrap();
	let generation = workspace.generation;
	let before = serde_json::to_value(workspace.backend.snapshot().unwrap()).unwrap();
	view.camera.zoom(2.0);
	view.settings.projection = ViewportProjection::Perspective;
	let moved = view.state().bookmark.unwrap();
	let mut other = saved.clone();
	other.scene_id = "different".into();
	let mut malformed = saved.clone();
	malformed.near = -1.0;
	for (expected_generation, bookmark) in [
		(generation, other),
		(generation + 1, saved.clone()),
		(generation, malformed),
	] {
		let action = ViewportActionDto::RestoreBookmark {
			expected_generation,
			bookmark,
		};
		assert!(view.action(action, &mut workspace, EXTENT).is_err());
		assert_eq!(view.state().bookmark.unwrap(), moved);
	}
	let action = ViewportActionDto::RestoreBookmark {
		expected_generation: generation,
		bookmark: saved.clone(),
	};
	view.action(action, &mut workspace, EXTENT).unwrap();
	assert_eq!(view.state().bookmark.unwrap(), saved);
	assert_eq!(
		serde_json::to_value(workspace.backend.snapshot().unwrap()).unwrap(),
		before
	);
}

#[test]
fn view_cube_keeps_the_orbit_target_and_rejects_invalid_angles() {
	let fixture = Fixture::new(1);
	let mut workspace = fixture.open();
	let mut view = controller(&mut workspace);
	view.settings.projection = ViewportProjection::Perspective;
	let pivot = view.camera.pivot;
	let distance = view.camera.distance;
	let before = serde_json::to_value(workspace.backend.snapshot().unwrap()).unwrap();
	for snap in [false, true] {
		view.action(
			ViewportActionDto::SetViewAngles {
				yaw: -std::f32::consts::FRAC_PI_4,
				pitch: -(1.0_f32 / 3.0_f32.sqrt()).asin(),
				snap,
			},
			&mut workspace,
			EXTENT,
		)
		.unwrap();
		assert!(view
			.camera
			.forward()
			.abs_diff_eq(-glam::Vec3::ONE.normalize(), 1.0e-5));
		assert_eq!(
			view.settings.projection == ViewportProjection::Orthographic,
			snap
		);
	}
	for (yaw, pitch) in [(f32::NAN, 0.0), (0.0, 2.0)] {
		assert!(view
			.action(
				ViewportActionDto::SetViewAngles {
					yaw,
					pitch,
					snap: false
				},
				&mut workspace,
				EXTENT,
			)
			.is_err());
	}
	assert_eq!(view.camera.pivot, pivot);
	assert_eq!(view.camera.distance, distance);
	assert_eq!(
		serde_json::to_value(workspace.backend.snapshot().unwrap()).unwrap(),
		before
	);
}

#[test]
fn numpad_changes_orientation_and_projection() {
	let fixture = Fixture::new(1);
	let mut workspace = fixture.open();
	let mut controller = controller(&mut workspace);
	focus_keyboard(&mut controller, &mut workspace);
	send(&mut controller, &mut workspace, key("Numpad1"));
	assert!(controller.camera.forward().abs_diff_eq(-Vec3::Z, 1.0e-5));
	let mut back = key("Numpad1");
	back.modifiers.control = true;
	send(&mut controller, &mut workspace, back);
	assert!(controller.camera.forward().abs_diff_eq(Vec3::Z, 1.0e-5));
	send(&mut controller, &mut workspace, key("Numpad9"));
	assert!(controller.camera.forward().abs_diff_eq(-Vec3::Z, 1.0e-5));
	send(&mut controller, &mut workspace, key("Numpad5"));
	assert_eq!(
		controller.settings.projection,
		ViewportProjection::Perspective
	);
}
