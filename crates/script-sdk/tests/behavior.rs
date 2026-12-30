use engine_script_sdk::behavior::{
	Awareness, Blueprint, Intent, MAX_WAYPOINTS, Sphere, reachable, route,
};

const SENSOR: Blueprint = Blueprint {
	awareness: 4.,
	chase: 7.,
	near: 1.,
	view_cos: 0.5,
	memory: 3,
};

#[test]
fn contact_checks_height_and_radius_including_tangency() {
	let sensor = Sphere {
		center: [0.; 3],
		radius: 1.,
	};
	let other = Sphere {
		center: [0., 1.5, 0.],
		radius: 0.5,
	};
	assert!(sensor.overlaps(other));
	assert!(other.overlaps(sensor));
	assert!(!sensor.contains(other.center));
	assert!(!sensor.contains([0., f32::NAN, 0.]));
	assert!(!sensor.overlaps(Sphere {
		radius: -0.5,
		..sensor
	}));
	assert!(!sensor.overlaps(Sphere {
		radius: f32::INFINITY,
		..sensor
	}));
}

#[test]
fn tracking_increases_range_without_sight_through_walls_or_behind() {
	let eye = [0.; 3];
	let front = [0., 0., 6.];
	assert!(!SENSOR.visible(eye, 0., front, false, true));
	assert!(SENSOR.visible(eye, 0., front, true, true));
	assert!(!SENSOR.visible(eye, 0., [0., 0., -2.], true, true));
	assert!(SENSOR.visible(eye, 0., [0., 0., -1.], false, true));
	assert!(!SENSOR.visible(eye, 0., [0., 0., -1.], false, false));
	assert!(!SENSOR.visible(eye, 0., [0., 4., 2.], false, true));
	assert!(SENSOR.visible(eye, std::f32::consts::FRAC_PI_2, [3., 0., 0.], false, true));
	assert!(!SENSOR.visible(eye, 0., [f32::NAN; 3], false, true));
	assert!(
		!Blueprint {
			chase: 1.,
			..SENSOR
		}
		.visible(eye, 0., eye, false, true)
	);
}

#[test]
fn a_noise_does_not_extend_tracking_and_search_is_edge_triggered() {
	let mut actor = Awareness::default();
	assert_eq!(
		SENSOR.decide(&mut actor, false, true, false, true),
		Intent::Investigate
	);
	assert!(!actor.tracking);
	assert_eq!(
		SENSOR.decide(&mut actor, true, false, false, true),
		Intent::Pursue
	);
	for lost in 1..SENSOR.memory {
		assert_eq!(
			SENSOR.decide(&mut actor, false, true, false, true),
			Intent::Pursue
		);
		assert_eq!(actor.lost, lost);
	}
	assert_eq!(
		SENSOR.decide(&mut actor, false, false, false, true),
		Intent::Search
	);
	assert_eq!(actor, Awareness::default());
	assert_eq!(
		SENSOR.decide(&mut actor, false, false, false, true),
		Intent::Patrol
	);
}

#[test]
fn a_hit_can_alert_from_behind_and_an_escape_ends_memory_immediately() {
	let mut actor = Awareness::default();
	assert_eq!(
		SENSOR.decide(&mut actor, false, false, true, true),
		Intent::Pursue
	);
	assert_eq!(
		SENSOR.decide(&mut actor, false, false, false, true),
		Intent::Pursue
	);
	assert_eq!(
		SENSOR.decide(&mut actor, true, false, false, true),
		Intent::Pursue
	);
	assert_eq!(actor.lost, 0);
	assert_eq!(
		SENSOR.decide(&mut actor, false, true, false, false),
		Intent::Investigate
	);
	assert!(!actor.tracking);
}

#[test]
fn projection_finds_a_walkable_edge_but_does_not_guarantee_a_clear_segment() {
	let start = [0., 0.];
	let goal = [8., 0.];
	let allowed = |x: f32, _: f32| x <= 2.17 && !(1. ..1.5).contains(&x);
	let edge = reachable(start, goal, allowed);
	assert!((2.15..=2.17).contains(&edge[0]));
	assert_eq!(edge[1], 0.);
	assert_eq!(reachable(start, edge, allowed), edge);
	assert_eq!(
		route(start, edge, &[], |a, b| a[0] > 1.5 || b[0] < 1.),
		None
	);
	assert_eq!(reachable(start, goal, |_, _| false), start);
}

#[test]
fn route_selects_the_shorter_clear_detour_even_when_it_has_more_hops() {
	let start = [0., 0.];
	let goal = [6., 0.];
	let points = [start, [3., 5.], [2., -1.], [4., -1.], goal];
	let clear = |a: [f32; 2], b: [f32; 2]| a[1] == 5. || b[1] == 5. || (a[0] - b[0]).abs() <= 2.;
	assert_eq!(route(start, goal, &points, clear), Some(points[2]));
	assert_eq!(route(points[2], goal, &points, clear), Some(points[3]));
	assert_eq!(route(points[3], goal, &points, clear), Some(goal));
	assert_eq!(route(start, goal, &points, |_, _| false), None);
}

#[test]
fn routing_bounds_work_before_calling_collision_code() {
	let count = std::cell::Cell::new(0);
	let clear = |_: [f32; 2], _: [f32; 2]| {
		count.set(count.get() + 1);
		true
	};
	let start = [0.; 2];
	let goal = [2.; 2];
	assert_eq!(route(start, goal, &[start; MAX_WAYPOINTS + 1], clear), None);
	assert_eq!(route(start, goal, &[[f32::INFINITY, 0.]], clear), None);
	assert_eq!(count.get(), 0);
	assert_eq!(route(start, goal, &[[0.5; 2]], clear), Some(goal));
	assert_eq!(count.get(), 1);
}
