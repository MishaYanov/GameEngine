use super::*;
use engine_core::collider::HeightfieldData;

fn strip(values: &[f32], slope: f32) -> EntityData {
	let mut heights = values.to_vec();
	heights.extend_from_slice(values);
	entity("field", [-1., 0., -2.]).with_collider(Some(ColliderData::Heightfield(Box::new(
		HeightfieldData {
			columns: values.len() as u32,
			rows: 2,
			heights: heights.into(),
			diagonals: Default::default(),
			offset: [0.; 3],
			cell_size: [1., 4.],
			max_walkable_slope_degrees: slope,
			interaction: Default::default(),
		},
	))))
}

#[test]
fn controller_slope_limit_only_tightens_the_surface_and_reports_the_support_angle() {
	for (cap, surface, passes) in [(25., 45., false), (45., 25., false), (45., 45., true)] {
		let mut actor = player();
		actor
			.character_controller
			.as_mut()
			.unwrap()
			.settings
			.max_slope_degrees = Some(cap);
		let land = strip(&[0., 0., 0., 0.5, 1., 1.5, 2., 2.], surface);
		let mut run = session(scene(vec![actor, land]));
		run.set_character_input(&key("player"), [1., 0.], false)
			.unwrap();
		for _ in 0..44 {
			tick(&mut run);
		}
		let motion = &run.character_motion()[0];
		if passes {
			assert!(position(&run)[0] > 2.);
			assert_eq!(motion.support, Some(key("field")));
			assert!((motion.support_slope_degrees.unwrap() - 26.565).abs() < 0.01);
			assert!(motion.support_normal.unwrap()[1] > 0.89);
			run.set_character_input(&key("player"), [0., 0.], true)
				.unwrap();
			tick(&mut run);
			assert_eq!(run.character_motion()[0].support_normal, None);
		} else {
			assert!(position(&run)[0] <= 1.02);
			assert_eq!(motion.blocked_by, Some(key("field")));
		}
	}
}

#[test]
fn controller_slope_defaults_to_surface_and_rejects_invalid_angles() {
	let mut settings = CharacterControllerSettings::default();
	assert!(
		serde_json::to_value(&settings)
			.unwrap()
			.get("max_slope_degrees")
			.is_none()
	);
	for angle in [-1., 90., f32::NAN] {
		settings.max_slope_degrees = Some(angle);
		assert!(settings.validate().is_err());
	}
}

#[test]
fn terrain_follows_triangles_in_both_directions_and_supports_jumping() {
	let land = strip(&[0., 0., 0., 0.5, 1., 1.5, 2., 2., 2., 2.], 45.);
	let mut session = session(scene(vec![player(), land]));
	for _ in 0..5 {
		tick(&mut session);
	}
	for direction in [1., -1.] {
		session
			.set_character_input(&key("player"), [direction, 0.], false)
			.unwrap();
		for _ in 0..80 {
			tick(&mut session);
			let [x, y, _] = position(&session);
			let floor = ((x - 1.) * 0.5).clamp(0., 2.);
			assert!(
				(y - 0.9 - floor).abs() < 0.002,
				"x {x}, y {y}, ground {floor}"
			);
			assert!(session.character_motion()[0].grounded, "ground lost at {x}");
		}
	}
	session
		.set_character_input(&key("player"), [0., 0.], true)
		.unwrap();
	tick(&mut session);
	assert!(session.character_motion()[0].vertical_speed > 0.);
	for _ in 0..90 {
		tick(&mut session);
	}
	assert!(session.character_motion()[0].grounded);
}

#[test]
fn terrain_walk_limit_rejects_steep_hills_and_enforces_solid_walls() {
	for (rise, slope, passes) in [(1., 45., true), (1., 44., false), (1.4, 45., false)] {
		let land = strip(&[0., 0., 0., rise, 2. * rise, 3. * rise, 4. * rise], slope);
		let wall = box_at("wall", [4.4, 4., 0.], [0.1, 4., 1.]);
		let mut session = session(scene(vec![player(), land, wall]));
		session
			.set_character_input(&key("player"), [1., 0.], false)
			.unwrap();
		for _ in 0..125 {
			tick(&mut session);
		}
		let p = position(&session);
		if passes {
			assert!((p[0] - 4.).abs() < 0.002, "{p:?}");
		} else {
			assert!((p[0] - 1.).abs() < 0.02, "{p:?}");
		}
	}
}

#[test]
fn buried_passage_is_not_projected_onto_the_terrain_roof() {
	let mut session = session(room(vec![strip(&[4., 4., 4., 4., 4., 4.], 45.)]));
	session
		.set_character_input(&key("player"), [1., 0.], false)
		.unwrap();
	for _ in 0..45 {
		tick(&mut session);
	}
	assert!((position(&session)[1] - 0.9).abs() < 0.001);
	assert!(position(&session)[0] > 2.);
}
