use super::*;

#[test]
fn scene_camera_steps_on_each_movement_start_without_waiting_for_a_frame() {
	let now = Instant::now();
	let mut last_step = None;

	assert_eq!(
		scene_camera_step(&mut last_step, now, true, FRAME),
		Some(FRAME)
	);
	assert_eq!(scene_camera_step(&mut last_step, now, true, FRAME), None);
	assert_eq!(
		scene_camera_step(&mut last_step, now + FRAME, true, FRAME),
		Some(FRAME)
	);

	let tap = now + FRAME + Duration::from_millis(1);
	assert_eq!(scene_camera_step(&mut last_step, tap, false, FRAME), None);
	assert_eq!(
		scene_camera_step(&mut last_step, tap, true, FRAME),
		Some(FRAME)
	);
	assert_eq!(scene_camera_step(&mut last_step, tap, false, FRAME), None);
	assert_eq!(last_step, None);
}

#[test]
fn scene_camera_can_step_at_the_active_monitors_higher_refresh_rate() {
	let now = Instant::now();
	let frame = scene_camera_frame_period(Some(120_000));
	assert_eq!(scene_camera_frame_period(None), FRAME);
	assert_eq!(scene_camera_frame_period(Some(60_000)), FRAME);
	assert!((frame.as_secs_f64() - 1.0 / 120.0).abs() < 1.0e-9);
	assert!(frame * 2 < FRAME);

	let mut last_step = None;
	assert_eq!(
		scene_camera_step(&mut last_step, now, true, frame),
		Some(frame)
	);
	assert_eq!(
		scene_camera_step(&mut last_step, now + frame / 2, true, frame),
		None
	);
	assert_eq!(
		scene_camera_step(&mut last_step, now + frame, true, frame),
		Some(frame)
	);
	let late_step = frame * 2 + Duration::from_millis(2);
	assert_eq!(
		scene_camera_step(&mut last_step, now + late_step, true, frame),
		Some(late_step - frame)
	);
}
