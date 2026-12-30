use super::*;

fn first_person_room() -> engine_core::SceneData {
	use engine_core::game_camera::{CameraRig, CameraSettings};
	let mut data = room(vec![
		box_at("step", [1.2, 0.1, 0.], [0.4, 0.1, 1.]),
		entity("eyes", [0.; 3]).with_parent(Some(key("player"))),
		entity("hand", [0.2, -0.25, -0.5]).with_parent(Some(key("eyes"))),
		entity("lamp", [0., 0.1, 0.]).with_parent(Some(key("hand"))),
	]);
	let mut settings = CameraSettings::from_legacy(&data.camera);
	settings.rig = CameraRig::FirstPerson(
		serde_json::from_value(serde_json::json!({
			"target": "player", "initial_yaw": 0.5, "initial_pitch": -0.2,
			"bob_height": 0.025, "bob_sway": 0.01
		}))
		.unwrap(),
	);
	data.entities[3]
		.put_component(
			ComponentRecord {
				id: ComponentId::new("view").unwrap(),
				enabled: true,
				schema_version: 1,
				data: ComponentData::Camera { settings },
			},
			false,
		)
		.unwrap();
	data.default_game_camera = Some(key("eyes"));
	data
}

#[test]
fn first_person_children_follow_the_final_eye_on_spawn_look_and_stairs() {
	use engine_core::{
		camera_input::CameraIntent, game_session::GameSession,
		simulation_session::ConfiguredBehaviorFactory,
	};
	use glam::Vec3;

	let data = first_person_room();
	let original = Arc::new(data);
	let project = project(&original);
	let startup = project.startup_scene_id.clone();
	let mut game = GameSession::with_factory_for_scene(
		Arc::new(project),
		startup,
		original.clone(),
		Arc::new(ConfiguredBehaviorFactory),
	)
	.unwrap();
	let check = |session: &SimulationSession| {
		let camera = session.camera();
		let right = Vec3::from_array(camera.right());
		let forward = Vec3::from_array(camera.forward());
		let expected = Vec3::from_array(camera.position) + 0.2 * right
			- 0.15 * right.cross(forward)
			+ 0.5 * forward;
		let world = session.world();
		let lamp = world.world_matrices()[world.entity_index(&key("lamp")).unwrap()];
		assert!(lamp.w_axis.truncate().abs_diff_eq(expected, 1e-5));
	};
	check(game.active());
	let owner = game.camera_input_owner().unwrap();
	game.submit_camera_input(
		&owner.run_id,
		owner.scene_generation,
		CameraIntent {
			yaw_delta: 0.5,
			pitch_delta: 0.35,
			..Default::default()
		},
	)
	.unwrap();
	let outcome = game.tick(1. / 60.).unwrap();
	assert!(outcome.changes.changed_entities.contains(&key("lamp")));
	check(game.active());
	game.active_mut()
		.set_character_input(&key("player"), [1., 0.], false)
		.unwrap();
	let mut bobbed = false;
	let mut eased = false;
	for _ in 0..30 {
		game.tick(1. / 60.).unwrap();
		check(game.active());
		let state = game.active().first_person_state().unwrap();
		bobbed |= state.bob_offset != [0.; 2];
		eased |= state.step_offset.abs() > 0.01;
	}
	assert!(bobbed && eased);
	// The local XYZ representation passes close to a singularity when
	// looking sideways at the horizon. The held object must stay stable.
	for offset in [0.001, 0.0001, 0.00001, 0.] {
		let eye = game.active().camera();
		let look = CameraIntent {
			yaw_delta: std::f64::consts::FRAC_PI_2 + offset - f64::from(eye.yaw),
			pitch_delta: offset - f64::from(eye.pitch),
			..Default::default()
		};
		game.submit_camera_input(&owner.run_id, owner.scene_generation, look)
			.unwrap();
		game.tick(1. / 60.).unwrap();
		check(game.active());
	}
	assert_eq!(original.entities[3].transform.position, [0.; 3]);
}

#[test]
fn held_grip_retracts_near_a_wall_without_moving_the_eye() {
	let mut data = first_person_room();
	data.entities[4].transform.position[2] = -0.8;
	data.entities
		.push(box_at("wall", [0., 1.5, -0.38], [2., 1.3, 0.02]));
	let mut fixed = session(data.clone());
	data.bindings
		.insert("first_person_held".into(), key("hand"));
	let mut held = session(data);
	for _ in 0..8 {
		tick(&mut fixed);
		tick(&mut held);
		assert_eq!(held.camera().position, fixed.camera().position);
		let hand = &held.world().data().entities[4].transform;
		assert!(fixed.held_grip_preview().is_none());
		let preview = held.held_grip_preview().unwrap();
		assert_eq!(preview.eye, held.camera().position);
		assert_eq!(preview.reach_scale, hand.scale[0]);
		let distance = |p: [f32; 3]| glam::Vec3::from(p).distance(preview.eye.into());
		let rest = fixed.world().world_matrices()[4].w_axis.truncate();
		assert!(rest.abs_diff_eq(preview.rest.into(), 0.0001));
		assert!((distance(preview.current) - distance(preview.rest) * preview.reach_scale).abs() < 0.0001);
		assert!(hand.position[2] > -0.8);
		assert!((hand.position[2] + 0.8 * hand.scale[0]).abs() < 0.0001);
	}
}

#[test]
fn held_group_moves_with_footfalls_without_changing_aim_and_returns_exactly_to_rest() {
	let mut data = first_person_room();
	data.entities
		.push(entity("fixed", [0., 0., -1.]).with_parent(Some(key("eyes"))));
	data.entities[4].transform.rotation = [0.3, -0.2, 0.1];
	data.entities[4].transform.scale = [0.65; 3];
	let rest = data.entities[4].transform.clone();
	let mut fixed = session(data.clone());
	data.bindings
		.insert("first_person_held".into(), key("hand"));
	let saved = engine_core::scene_data::parse_json(&data.to_json().unwrap())
		.unwrap()
		.data;
	let mut held = session(saved);
	let hand = |s: &SimulationSession| s.world().data().entities[4].transform.clone();
	for s in [&mut held, &mut fixed] {
		tick(s);
		s.set_character_input(&key("player"), [1., 0.], false)
			.unwrap();
	}
	let mut left = false;
	let mut right = false;
	for _ in 0..60 {
		let result = held.tick(1. / 60.).unwrap();
		tick(&mut fixed);
		assert_eq!(held.camera().position, fixed.camera().position);
		assert_eq!(held.camera().forward(), fixed.camera().forward());
		assert_eq!(
			held.world().world_matrices()[6],
			fixed.world().world_matrices()[6]
		);
		assert_eq!(hand(&fixed), rest);
		let pose = hand(&held);
		let delta = pose.position[0] - rest.position[0];
		assert!(delta.abs() < 0.025);
		left |= delta < -0.005;
		right |= delta > 0.005;
		assert_eq!(pose.scale, rest.scale);
		let world = held.world();
		let expected = world.world_matrices()[4] * world.data().entities[5].transform.matrix();
		assert!(expected.abs_diff_eq(world.world_matrices()[5], 1e-5));
		if delta.abs() > 0.005 {
			assert_ne!(pose.rotation, rest.rotation);
			assert!(result.changes.changed_entities.contains(&key("lamp")));
		}
	}
	assert!(left && right);
	held.set_character_input(&key("player"), [0., 0.], false)
		.unwrap();
	tick(&mut held);
	assert_ne!(hand(&held), rest);
	for _ in 0..90 {
		tick(&mut held);
	}
	assert_eq!(hand(&held), rest);
}

#[test]
fn floor_rest_is_stable_and_walk_uses_xz() {
	let mut s = session(room(vec![]));
	for _ in 0..600 {
		tick(&mut s);
	}
	let resting = position(&s);
	assert!((resting[1] - 0.9001).abs() < 0.0002);
	assert!(s.character_motion()[0].grounded);
	s.set_character_input(&key("player"), [0., -1.], false)
		.unwrap();
	for _ in 0..60 {
		tick(&mut s);
	}
	assert!(position(&s)[2] < -3.5);
	assert!((position(&s)[1] - resting[1]).abs() < 0.0002);
}

#[test]
fn small_box_step_succeeds_but_tall_step_and_low_ceiling_block() {
	for (height, ceiling, should_pass) in
		[(0.2, false, true), (0.5, false, false), (0.2, true, false)]
	{
		let mut extra = vec![box_at(
			"step",
			[1.2, height / 2., 0.],
			[0.4, height / 2., 1.],
		)];
		if ceiling {
			extra.push(box_at("ceiling", [1.2, 2.05, 0.], [0.6, 0.05, 1.]));
		}
		let mut s = session(room(extra));
		s.set_character_input(&key("player"), [1., 0.], false)
			.unwrap();
		let mut highest = 0.0_f32;
		for _ in 0..60 {
			tick(&mut s);
			highest = highest.max(position(&s)[1]);
		}
		if should_pass {
			assert!(position(&s)[0] > 2., "{:?}", position(&s));
			assert!(highest > 1.09);
		} else {
			assert!(position(&s)[0] < 0.501, "{:?}", position(&s));
			assert!(highest < 0.91);
		}
	}
}

#[test]
fn sensor_floor_never_grounds_and_fall_speed_is_bounded() {
	let mut data = room(vec![]);
	if let Some(ColliderData::Box { interaction, .. }) = &mut data.entities[1].collider {
		interaction.sensor = true;
	}
	let mut s = session(data);
	for _ in 0..180 {
		tick(&mut s);
	}
	let state = &s.character_motion()[0];
	assert!(!state.grounded);
	assert_eq!(state.vertical_speed, -30.);
	assert!(position(&s)[1] < -40.);
}

#[test]
fn coyote_jump_and_buffered_landing_use_simulation_ticks() {
	let mut data = room(vec![]);
	data.entities[1] = box_at("floor", [-2., -0.5, 0.], [2.5, 0.5, 2.]);
	let mut s = session(data);
	s.set_character_input(&key("player"), [1., 0.], false)
		.unwrap();
	for _ in 0..60 {
		tick(&mut s);
		if !s.character_motion()[0].grounded {
			break;
		}
	}
	assert!(!s.character_motion()[0].grounded);
	s.set_character_input(&key("player"), [1., 0.], true)
		.unwrap();
	tick(&mut s);
	assert!(s.character_motion()[0].vertical_speed > 0.);
	assert_eq!(s.character_motion()[0].jumped_at_tick, Some(s.tick_index()));

	let mut data = room(vec![]);
	data.entities[0].transform.position[1] = 3.;
	let mut s = session(data);
	for _ in 0..120 {
		tick(&mut s);
		if position(&s)[1] < 1.2 {
			break;
		}
	}
	assert!(!s.character_motion()[0].grounded);
	s.set_character_input(&key("player"), [0.; 2], true)
		.unwrap();
	s.set_character_input(&key("player"), [0.; 2], false)
		.unwrap();
	for _ in 0..8 {
		tick(&mut s);
		if s.character_motion()[0].jumped_at_tick.is_some() {
			break;
		}
	}
	let motion = &s.character_motion()[0];
	assert_eq!(
		motion.jumped_at_tick,
		motion.landed_at_tick.map(|tick| tick + 1)
	);
	assert!(motion.jumped_at_tick.is_some());
}

#[test]
fn removed_or_disabled_support_is_cleared_before_publishing_motion() {
	for remove in [false, true] {
		let data = scene(vec![player()]);
		let script = BoundaryScript::default();
		let mut s =
			SimulationSession::with_factory(project(&data), Arc::new(data), &script).unwrap();
		let item = engine_core::editor::PrefabData {
			schema_version: engine_core::editor::PrefabData::SCHEMA_VERSION,
			composition: Default::default(),
			entities: vec![box_at("floor", [0., -0.5, 0.], [20., 0.5, 20.])],
			gameplay: None,
			reference_slots: Default::default(),
		};
		let candidate = s
			.prepare_runtime_spawn(&item, &"a".repeat(64), [0.; 3], None)
			.unwrap();
		s.commit_runtime_spawn(candidate).unwrap();
		let support = s
			.world()
			.data()
			.entities
			.iter()
			.find(|e| e.key != key("player"))
			.unwrap()
			.key
			.clone();
		tick(&mut s);
		assert!(s.character_motion()[0].grounded);
		*script.0.lock().unwrap() = Some(if remove {
			BoundaryAction::Remove(s.runtime_handle(&support).unwrap())
		} else {
			BoundaryAction::Collider(support, false)
		});
		tick(&mut s);
		assert!(!s.character_motion()[0].grounded);
		*script.0.lock().unwrap() = None;
		tick(&mut s);
		assert!(s.character_motion()[0].vertical_speed < 0.);
	}
}

#[test]
fn coyote_deadline_is_inclusive_and_expired_buffer_cannot_jump_on_landing() {
	for (wait_ticks, allowed) in [(4, true), (5, false)] {
		let mut data = room(vec![]);
		data.entities[1] = box_at("floor", [-2., -0.5, 0.], [2.5, 0.5, 2.]);
		let mut s = session(data);
		s.set_character_input(&key("player"), [1., 0.], false)
			.unwrap();
		for _ in 0..60 {
			tick(&mut s);
			if !s.character_motion()[0].grounded {
				break;
			}
		}
		assert!(!s.character_motion()[0].grounded);
		for _ in 0..wait_ticks {
			tick(&mut s);
		}
		s.set_character_input(&key("player"), [1., 0.], true)
			.unwrap();
		tick(&mut s);
		assert_eq!(s.character_motion()[0].jumped_at_tick.is_some(), allowed);
	}
	let mut data = room(vec![]);
	data.entities[0].transform.position[1] = 3.;
	data.entities[0]
		.character_controller
		.as_mut()
		.unwrap()
		.settings
		.jump_buffer_ticks = 0;
	let mut s = session(data);
	s.set_character_input(&key("player"), [0.; 2], true)
		.unwrap();
	s.set_character_input(&key("player"), [0.; 2], false)
		.unwrap();
	for _ in 0..120 {
		tick(&mut s);
	}
	assert!(s.character_motion()[0].grounded);
	assert_eq!(s.character_motion()[0].jumped_at_tick, None);
}

#[test]
fn ceiling_contact_clips_upward_velocity_and_lands_once() {
	let mut s = session(room(vec![box_at("ceiling", [0., 2., 0.], [2., 0.1, 2.])]));
	tick(&mut s);
	s.set_character_input(&key("player"), [0.; 2], true)
		.unwrap();
	tick(&mut s);
	assert!(position(&s)[1] <= 1.0002);
	assert_eq!(s.character_motion()[0].vertical_speed, 0.);
	for _ in 0..60 {
		tick(&mut s);
		assert!(position(&s)[1] <= 1.0002);
	}
	let landed = s.character_motion()[0].landed_at_tick;
	assert!(landed.is_some());
	assert!(s.character_motion()[0].grounded);
	for _ in 0..60 {
		tick(&mut s);
	}
	assert_eq!(s.character_motion()[0].landed_at_tick, landed);
	assert_eq!(s.character_motion()[0].jumped_at_tick, Some(2));
}

#[test]
fn full_speed_walk_down_treads_stays_supported_and_beyond_last_tread_is_a_fall() {
	let mut entities = vec![
		player(),
		box_at("upper", [-1.0, -0.4, 0.0], [2.0, 0.4, 1.0]),
	];
	for i in 0..12 {
		let x = 1.0 + (i as f32 + 0.5) * 0.33;
		let y = -(i as f32 + 1.0) * 0.2;
		entities.push(box_at(
			&format!("tread-{i}"),
			[x, y - 0.15, 0.0],
			[0.165, 0.15, 1.0],
		));
	}
	entities.push(box_at("lower", [10.0, -4.0, 0.0], [5.0, 0.3, 1.0]));
	let mut data = scene(entities);
	data.camera.first_person = Some(
		serde_json::from_value(serde_json::json!({"target":"player","bob_height":0,"bob_sway":0}))
			.unwrap(),
	);
	let mut s = session(data);
	tick(&mut s);
	s.set_character_input(&key("player"), [1.0, 0.0], false)
		.unwrap();
	let mut max_eye_delta = 0.0_f32;
	let mut previous_eye = s.camera().position[1];
	let mut airborne = false;
	for _ in 0..125 {
		tick(&mut s);
		let p = position(&s);
		let motion = &s.character_motion()[0];
		if p[0] < 5.24 {
			assert!(motion.grounded, "{p:?}");
			max_eye_delta = max_eye_delta.max((s.camera().position[1] - previous_eye).abs());
		} else if !motion.grounded {
			airborne = true;
		}
		previous_eye = s.camera().position[1];
	}
	assert!(airborne);
	assert!((0.01..0.09).contains(&max_eye_delta), "{max_eye_delta}");
	assert!(s.character_motion()[0].grounded);
	let replay = serde_json::to_value(s.camera_replay_state().unwrap()).unwrap();
	assert_eq!(replay["mode"], "first_person");
	assert_eq!(replay["first_person"]["target"]["key"], "player");
	assert_eq!(replay["first_person"]["grounded"], true);
	assert!(replay["orbit"].is_null());
}
