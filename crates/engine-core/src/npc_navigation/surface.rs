//! Planar footprints for navigation cells derived from the collision surface.

use glam::{DVec2, DVec3};

pub(super) const MAX_VERTICES: usize = 8;
pub(super) const POSITION_EPSILON: f64 = 1.0e-6;
const HEIGHT_EPSILON: f64 = 1.0e-4;

pub(super) fn xz(point: [f32; 3]) -> DVec2 {
	DVec2::new(f64::from(point[0]), f64::from(point[2]))
}

fn world(point: [f32; 3]) -> DVec3 {
	DVec3::from_array(point.map(f64::from))
}

pub(super) fn edges<T: Copy>(points: &[T]) -> impl Iterator<Item = (T, T)> + '_ {
	points
		.iter()
		.copied()
		.zip(points.iter().copied().cycle().skip(1))
}

fn plane(points: &[[f32; 3]]) -> DVec3 {
	let origin = world(points[0]);
	(world(points[1]) - origin).cross(world(points[2]) - origin)
}

pub(super) fn walkable(points: &[[f32; 3]], max_slope_degrees: f32) -> bool {
	let normal = plane(points);
	normal.is_finite()
		&& normal.y.abs() > 0.0
		&& normal.y.abs() / normal.length() + 1e-6
			>= f64::from(max_slope_degrees).to_radians().cos()
}

pub(super) fn height(points: &[[f32; 3]], position: DVec2) -> f32 {
	let normal = plane(points);
	let base = world(points[0]);
	(base.y - (normal.x * (position.x - base.x) + normal.z * (position.y - base.z)) / normal.y)
		as f32
}

pub(super) fn valid_outline(points: &[[f32; 3]]) -> bool {
	if !(3..=MAX_VERTICES).contains(&points.len()) || !walkable(points, 89.0) {
		return false;
	}
	let projected: Vec<_> = points.iter().copied().map(xz).collect();
	edges(&projected).all(|(a, b)| {
		let edge = b - a;
		edge.length_squared() > POSITION_EPSILON.powi(2)
			&& projected
				.iter()
				.all(|&point| edge.perp_dot(point - a) >= -POSITION_EPSILON)
	}) && points.iter().all(|&point| {
		(f64::from(height(points, xz(point))) - f64::from(point[1])).abs() <= HEIGHT_EPSILON
	})
}

pub(super) fn orient(points: &mut [[f32; 3]]) {
	if (xz(points[1]) - xz(points[0])).perp_dot(xz(points[2]) - xz(points[0])) < 0.0 {
		points.reverse();
	}
}

pub(super) fn overlap(left: &[[f32; 3]], right: &[[f32; 3]]) -> bool {
	for (a, b) in edges(left).chain(edges(right)) {
		let axis = (xz(b) - xz(a)).perp().normalize();
		let interval = |points: &[[f32; 3]]| {
			points
				.iter()
				.fold([f64::INFINITY, f64::NEG_INFINITY], |[low, high], &point| {
					let dot = xz(point).dot(axis);
					[low.min(dot), high.max(dot)]
				})
		};
		let [a, b] = interval(left);
		let [c, d] = interval(right);
		if b.min(d) - a.max(c) <= POSITION_EPSILON {
			return false;
		}
	}
	true
}

pub(super) fn shared_edge(left: &[[f32; 3]], right: &[[f32; 3]]) -> Option<[[f32; 2]; 2]> {
	for (a, b) in edges(left).map(|(a, b)| (xz(a), xz(b))) {
		let span = b - a;
		let length = span.length();
		let direction = span / length;
		for (c, d) in edges(right).map(|(c, d)| (xz(c), xz(d))) {
			if direction.dot(d - c) >= 0.0
				|| direction.perp_dot(c - a).abs() > POSITION_EPSILON
				|| direction.perp_dot(d - a).abs() > POSITION_EPSILON
			{
				continue;
			}
			let low = (d - a).dot(direction).max(0.0);
			let high = (c - a).dot(direction).min(length);
			if high - low > POSITION_EPSILON {
				return Some([low, high].map(|along| (a + direction * along).as_vec2().to_array()));
			}
		}
	}
	None
}

pub(super) fn inset(points: &[[f32; 3]], point: DVec2, radius: f64) -> Option<DVec2> {
	let mut polygon: Vec<_> = points.iter().copied().map(xz).collect();
	for (a, b) in edges(points).map(|(a, b)| (xz(a), xz(b))) {
		let normal = (b - a).perp().normalize();
		let distance = |sample: DVec2| normal.dot(sample - a) - radius;
		polygon = clip(&polygon, distance, |left, right, t| left.lerp(right, t));
		if polygon.is_empty() {
			return None;
		}
	}
	let area_twice = edges(&polygon).map(|(a, b)| a.perp_dot(b)).sum::<f64>();
	if area_twice > POSITION_EPSILON.powi(2)
		&& edges(&polygon).all(|(a, b)| (b - a).perp_dot(point - a) >= 0.0)
	{
		return Some(point);
	}
	edges(&polygon)
		.map(|(a, b)| {
			let edge = b - a;
			let length = edge.length_squared();
			if length == 0.0 {
				return a;
			}
			a + edge * ((point - a).dot(edge) / length).clamp(0.0, 1.0)
		})
		.min_by(|a, b| {
			a.distance_squared(point)
				.total_cmp(&b.distance_squared(point))
		})
}

pub(super) fn fits_edge(
	points: &[[f32; 3]],
	center: DVec2,
	shared: [DVec2; 2],
	radius: f64,
) -> bool {
	edges(points).all(|(a, b)| {
		let a = xz(a);
		let inward = (xz(b) - a).perp().normalize();
		let distance = |point| inward.dot(point - a);
		shared
			.into_iter()
			.all(|point| distance(point).abs() <= POSITION_EPSILON)
			|| distance(center) + POSITION_EPSILON >= radius
	})
}

pub(super) fn trim(
	points: &[[f32; 3]],
	axis: usize,
	coordinate: f32,
	keep_low: bool,
) -> Vec<[f32; 3]> {
	let dimension = axis * 2;
	let sign = if keep_low { -1.0 } else { 1.0 };
	let distance = |point: [f32; 3]| f64::from(point[dimension] - coordinate) * sign;
	let mut result = clip(points, distance, |a, b, t| {
		let mut point = world(a).lerp(world(b), t).as_vec3().to_array();
		point[dimension] = coordinate;
		point
	});
	result.dedup();
	if result.first() == result.last() {
		result.pop();
	}
	let mut index = 0;
	while result.len() > 3 && index < result.len() {
		let prior = xz(result[(index + result.len() - 1) % result.len()]);
		let point = xz(result[index]);
		let next = xz(result[(index + 1) % result.len()]);
		if (point - prior).perp_dot(next - point).abs() <= POSITION_EPSILON {
			result.remove(index);
		} else {
			index += 1;
		}
	}
	result
}

fn clip<T: Copy>(
	points: &[T],
	distance: impl Fn(T) -> f64,
	lerp: impl Fn(T, T, f64) -> T,
) -> Vec<T> {
	let mut result = Vec::with_capacity(points.len() + 1);
	for (a, b) in edges(points) {
		let left = distance(a);
		let right = distance(b);
		if left >= 0.0 {
			result.push(a);
		}
		if (left < 0.0 && right > 0.0) || (left > 0.0 && right < 0.0) {
			result.push(lerp(a, b, left / (left - right)));
		}
	}
	result
}
