//! Drawing geometry in horizontal metre coordinates. Rings are implicitly
//! closed, and an edge retains the identity of its first control point.
use super::{ControlPoint, Drawing};
use glam::{DVec2, Vec2};

impl ControlPoint {
	pub(super) fn xz(&self) -> Vec2 {
		Vec2::new(self.x, self.z)
	}
}

pub(super) fn segments(
	points: &[ControlPoint],
	closed: bool,
) -> impl Iterator<Item = (&ControlPoint, &ControlPoint)> {
	points.iter().zip(
		points
			.iter()
			.skip(1)
			.chain(points.first().filter(|_| closed)),
	)
}

pub(super) fn segment_distance(pt: Vec2, a: Vec2, b: Vec2) -> f32 {
	let ab = b - a;
	let along = ((pt - a).dot(ab) / ab.length_squared()).clamp(0., 1.);
	pt.distance(a + ab * along)
}

fn inside(points: &[ControlPoint], pt: Vec2) -> bool {
	segments(points, true).fold(false, |odd, (a, b)| {
		odd ^ ((a.z > pt.y) != (b.z > pt.y)
			&& pt.x < (b.x - a.x) * (pt.y - a.z) / (b.z - a.z) + a.x)
	})
}

fn boundary(points: &[ControlPoint], pt: Vec2, closed: bool) -> f32 {
	if points.len() == 1 {
		return points[0].xz().distance(pt);
	}
	segments(points, closed)
		.map(|(a, b)| segment_distance(pt, a.xz(), b.xz()))
		.fold(f32::INFINITY, f32::min)
}

impl Drawing {
	pub(super) fn bounds(&self) -> (Vec2, Vec2) {
		let mut min = Vec2::splat(f32::INFINITY);
		let mut max = Vec2::splat(f32::NEG_INFINITY);
		for p in &self.points {
			min = min.min(p.xz());
			max = max.max(p.xz());
		}
		let pad = Vec2::splat(if self.kind == "area" {
			0.
		} else {
			self.width / 2.
		});
		(min - pad, max + pad)
	}

	/// Positive distances are inside the fill, negative are outside it.
	pub(super) fn coverage(&self, pt: Vec2) -> f32 {
		if self.kind != "area" {
			return self.width / 2. - boundary(&self.points, pt, false);
		}
		let mut distance = boundary(&self.points, pt, true);
		if !inside(&self.points, pt) {
			return -distance;
		}
		for hole in &self.holes {
			let edge = boundary(hole, pt, true);
			if inside(hole, pt) {
				return -edge;
			}
			distance = distance.min(edge);
		}
		distance
	}

	pub(super) fn edge_count(&self) -> usize {
		self.points.len() + self.holes.iter().map(Vec::len).sum::<usize>()
	}
}

pub(super) fn crosses(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> bool {
	let orient = |a: DVec2, b: DVec2, c: DVec2| (b - a).perp_dot(c - a);
	let side = |a: DVec2, b: DVec2, c: DVec2, d: DVec2| orient(a, b, c) * orient(a, b, d) <= 0.;
	a.min(b).cmple(c.max(d)).all()
		&& c.min(d).cmple(a.max(b)).all()
		&& side(a, b, c, d)
		&& side(c, d, a, b)
}

pub(super) fn check_area(d: &Drawing) -> Result<(), String> {
	let rings: Vec<&[ControlPoint]> = std::iter::once(d.points.as_slice())
		.chain(d.holes.iter().map(Vec::as_slice))
		.collect();
	for (r, ring) in rings.iter().enumerate() {
		let mut twice_area = 0.;
		for (i, (a, b)) in segments(ring, true).enumerate() {
			let x = a.xz().as_dvec2();
			let y = b.xz().as_dvec2();
			let next = ring[(i + 2) % ring.len()].xz().as_dvec2();
			if (x - y).perp_dot(next - y) == 0. && (x - y).dot(next - y) > 0. {
				return Err(format!("{} doubles back at {}", d.id, b.id));
			}
			twice_area += x.perp_dot(y);
			for (j, (c, e)) in segments(ring, true).enumerate().skip(i + 2) {
				if i == 0 && j + 1 == ring.len() {
					continue;
				}
				if crosses(x, y, c.xz().as_dvec2(), e.xz().as_dvec2()) {
					return Err(format!(
						"{} crosses itself at segments {} and {}",
						d.id, a.id, c.id
					));
				}
			}
			for other in &rings[..r] {
				for (c, e) in segments(other, true) {
					if crosses(x, y, c.xz().as_dvec2(), e.xz().as_dvec2()) {
						return Err(format!(
							"{} has intersecting rings at {} and {}",
							d.id, a.id, c.id
						));
					}
				}
			}
		}
		if twice_area.abs() < 1e-6 {
			return Err(format!("{} has a zero-area ring at {}", d.id, ring[0].id));
		}
		if r != 0
			&& (!inside(&d.points, ring[0].xz())
				|| rings[1..r]
					.iter()
					.any(|other| inside(other, ring[0].xz()) || inside(ring, other[0].xz())))
		{
			return Err(format!(
				"{} has a nested or exterior hole at {}",
				d.id, ring[0].id
			));
		}
	}
	Ok(())
}
