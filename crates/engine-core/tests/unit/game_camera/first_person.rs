use super::*;

fn camera() -> (Camera, FirstPersonRig) {
	let settings: FirstPersonCameraSettings =
		serde_json::from_value(serde_json::json!({"target":"actor"})).unwrap();
	let state = FirstPersonRuntimeState {
		target: RuntimeEntityHandle {
			key: settings.target.clone(),
			world_id: "world".into(),
			generation: 0,
		},
		target_lost: false,
		tick: 0,
		yaw: 0.0,
		pitch: 0.0,
		previous_position: [0.0; 3],
		grounded: true,
		step_offset: 0.0,
		stride_phase: 0.0,
		bob_offset: [0.0; 2],
	};
	let mut pose = Camera::default();
	let mut rig = FirstPersonRig {
		settings: Arc::new(settings),
		state,
		world_token: Arc::new(()),
	};
	advance(&mut rig, &mut pose, [0.0; 3], true);
	(pose, rig)
}

fn advance(rig: &mut FirstPersonRig, pose: &mut Camera, pos: [f32; 3], grounded: bool) {
	rig.step(
		pose,
		Some(pos),
		grounded,
		1.0 / 60.0,
		CameraIntent::default(),
		rig.state.tick + 1,
	)
	.unwrap();
}

#[test]
fn stairs_ease_both_directions_while_ground_contacts_and_jumps_remain_exact() {
	let (mut pose, mut rig) = camera();
	let settings = Arc::make_mut(&mut rig.settings);
	settings.bob_sway = 0.0;
	settings.bob_height = 0.0;
	advance(&mut rig, &mut pose, [0.06, 0.2, 0.0], true);
	assert!((0.72..0.77).contains(&pose.position[1]));
	assert_eq!(rig.state.previous_position[1], 0.2);
	for _ in 0..80 {
		advance(&mut rig, &mut pose, [0.06, 0.2, 0.0], true);
	}
	assert_eq!(pose.position[1], 0.92);
	advance(&mut rig, &mut pose, [0.12, 0.16, 0.0], true);
	assert!((0.90..0.92).contains(&pose.position[1]));
	advance(&mut rig, &mut pose, [0.18, 0.0, 0.0], true);
	assert!((0.85..0.92).contains(&pose.position[1]));
	for _ in 0..80 {
		advance(&mut rig, &mut pose, [0.18, 0.0, 0.0], true);
	}
	advance(&mut rig, &mut pose, [0.24, 0.12, 0.0], false);
	assert!((pose.position[1] - 0.84).abs() < 1e-5);
	advance(&mut rig, &mut pose, [0.3, 0.3, 0.0], false);
	advance(&mut rig, &mut pose, [0.36, 0.24, 0.0], false);
	assert_eq!(rig.state.step_offset, 0.0);
	advance(&mut rig, &mut pose, [40.0, 9.0, -8.0], true);
	assert_eq!(pose.position, [40.0, 9.72, -8.0]);
}

#[test]
fn walking_wave_uses_travel_distance_and_decays_to_an_exact_still_eye() {
	let (mut pose, mut rig) = camera();
	let mut vertical_range = [0.0_f32; 2];
	let mut sway = 0.0_f32;
	let mut z = 0.0;
	for _ in 0..120 {
		z -= 0.055;
		advance(&mut rig, &mut pose, [0.0, 0.0, z], true);
		vertical_range[0] = vertical_range[0].min(pose.position[1] - 0.72);
		vertical_range[1] = vertical_range[1].max(pose.position[1] - 0.72);
		sway = sway.max(pose.position[0].abs());
		assert_eq!(pose.yaw, 0.0);
		assert_eq!(pose.pitch, 0.0);
	}
	assert!(vertical_range[0] < -0.01 && vertical_range[1] > 0.01);
	assert!((0.005..0.0121).contains(&sway));
	let phase = rig.state.stride_phase;
	for _ in 0..120 {
		advance(&mut rig, &mut pose, [0.0, 0.0, z], true);
	}
	assert_eq!(rig.state.stride_phase, phase);
	assert_eq!(rig.state.bob_offset, [0.0; 2]);
	assert_eq!(pose.position, [0.0, 0.72, z]);
	advance(&mut rig, &mut pose, [0.0, 0.1, z - 0.05], false);
	assert_eq!(rig.state.stride_phase, phase);
	assert_eq!(rig.state.bob_offset, [0.0; 2]);
	advance(&mut rig, &mut pose, [0.0, 19.0, z + 20.0], true);
	assert_eq!(rig.state.stride_phase, 0.0);
}

#[test]
fn lost_target_holds_pose_and_refuses_a_replacement_generation() {
	let (mut pose, mut rig) = camera();
	let saved = pose.position;
	assert!(
		rig.step(
			&mut pose,
			None,
			false,
			1.0 / 60.0,
			CameraIntent::default(),
			2
		)
		.unwrap()
	);
	assert!(
		rig.step(
			&mut pose,
			Some([5.0; 3]),
			true,
			1.0 / 60.0,
			CameraIntent {
				yaw_delta: 1.0,
				..Default::default()
			},
			3
		)
		.unwrap()
	);
	assert_eq!(pose.position, saved);
	assert_eq!(pose.yaw, 0.0);
	assert!(rig.state.target_lost);
}
