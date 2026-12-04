//! Cached median-split tree for segment tests against two-sided authored triangles.
use crate::{Bounds3, collider::ParticleSurfaceData};
use glam::{DVec3, Mat4, Vec3};

pub(super) struct ParticleTriangleSurface {
	inverse: Mat4,
	root: Node,
}

impl ParticleTriangleSurface {
	pub(super) fn new(source: &ParticleSurfaceData, world: Mat4) -> Result<Self, String> {
		let local_to_world = world * Mat4::from_translation(Vec3::from_array(source.offset));
		if !local_to_world.is_finite() || local_to_world.determinant() == 0.0 {
			return Err("Particle surface requires a finite, invertible world transform".into());
		}
		let inverse = local_to_world.inverse();
		if !inverse.is_finite() {
			return Err("Particle surface inverse transform exceeds finite limits".into());
		}
		let mut triangles = Vec::with_capacity(source.indices.len() / 3);
		for indices in source.indices.chunks_exact(3) {
			let points = [indices[0], indices[1], indices[2]]
				.map(|i| Vec3::from_array(source.vertices[i as usize]));
			let min = points[0].min(points[1]).min(points[2]);
			let max = points[0].max(points[1]).max(points[2]);
			triangles.push(Triangle {
				points,
				bounds: Bounds3::new(min.to_array(), max.to_array())?,
			});
		}
		Ok(Self {
			inverse,
			root: Node::build(&mut triangles),
		})
	}

	pub(super) fn segment_hit(&self, start: Vec3, end: Vec3) -> bool {
		let origin = self.inverse.transform_point3(start);
		let delta = self.inverse.transform_vector3(end - start);
		origin.is_finite() && delta.is_finite() && self.root.hit(origin, delta)
	}
}

#[derive(Clone)]
struct Triangle {
	points: [Vec3; 3],
	bounds: Bounds3,
}

impl Triangle {
	fn hit(&self, origin: DVec3, delta: DVec3) -> bool {
		let [a, b, c] = self.points.map(|v| v.as_dvec3());
		let first = b - a;
		let second = c - a;
		let p = delta.cross(second);
		let det = first.dot(p);
		if det.abs() <= f64::EPSILON * first.length() * p.length() {
			return false;
		}
		let from_a = origin - a;
		let u = from_a.dot(p) / det;
		let q = from_a.cross(first);
		let v = delta.dot(q) / det;
		let t = second.dot(q) / det;
		const EDGE_TOLERANCE: f64 = 1.0e-9;
		u >= -EDGE_TOLERANCE
			&& v >= -EDGE_TOLERANCE
			&& u + v <= 1.0 + EDGE_TOLERANCE
			&& (0.0..=1.0).contains(&t)
	}
}

struct Node {
	bounds: Bounds3,
	contents: Contents,
}

enum Contents {
	Leaf(Box<[Triangle]>),
	Branches(Box<[Node; 2]>),
}

impl Node {
	fn build(triangles: &mut [Triangle]) -> Self {
		let bounds = triangles
			.iter()
			.skip(1)
			.fold(triangles[0].bounds, |b, t| b.union(t.bounds));
		let contents = if triangles.len() <= 8 {
			Contents::Leaf(triangles.to_vec().into_boxed_slice())
		} else {
			let span = Vec3::from_array(bounds.max()).as_dvec3()
				- Vec3::from_array(bounds.min()).as_dvec3();
			let axis = span.max_position();
			let mid = triangles.len() / 2;
			let center =
				|t: &Triangle| f64::from(t.bounds.min()[axis]) + f64::from(t.bounds.max()[axis]);
			triangles.select_nth_unstable_by(mid, |a, b| center(a).total_cmp(&center(b)));
			let (left, right) = triangles.split_at_mut(mid);
			Contents::Branches(Box::new([Self::build(left), Self::build(right)]))
		};
		Self { bounds, contents }
	}

	fn hit(&self, origin: Vec3, delta: Vec3) -> bool {
		if self.bounds.ray_distance(origin, delta, 1.0).is_none() {
			return false;
		}
		match &self.contents {
			Contents::Leaf(triangles) => triangles
				.iter()
				.any(|triangle| triangle.hit(origin.as_dvec3(), delta.as_dvec3())),
			Contents::Branches(children) => children.iter().any(|child| child.hit(origin, delta)),
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use glam::Quat;

	fn roof() -> ParticleSurfaceData {
		ParticleSurfaceData {
			vertices: vec![[0., 0., 0.], [2., 1., 0.], [0., 0., 2.], [2., 1., 2.]].into(),
			indices: vec![0, 1, 2].into(),
			offset: [0., 3., 0.],
			interaction: Default::default(),
		}
	}

	#[test]
	fn tests_roof_face_in_both_directions_and_preserves_open_half() {
		let source = roof();
		let world = Mat4::from_scale_rotation_translation(
			Vec3::new(-2., 3., 0.5),
			Quat::from_rotation_y(0.6),
			Vec3::new(20., 2., -6.),
		);
		let roof = ParticleTriangleSurface::new(&source, world).unwrap();
		let point = |x: f32, y: f32, z: f32| world.transform_point3(Vec3::new(x, y + 3., z));
		assert!(roof.segment_hit(point(0.5, 2., 0.5), point(0.5, -1., 0.5)));
		assert!(roof.segment_hit(point(0.5, -1., 0.5), point(0.5, 2., 0.5)));
		assert!(!roof.segment_hit(point(1.75, 2., 1.75), point(1.75, -1., 1.75)));
		assert!(!roof.segment_hit(point(0.5, -0.3, 0.5), point(0.5, -1., 0.5)));
	}

	#[test]
	fn indexed_tree_preserves_narrow_gaps_and_enforces_limits() {
		let mut s = roof();
		s.offset = [0.; 3];
		s.vertices = (0..24)
			.flat_map(|x| {
				[
					[2. * x as f32, 0., 0.],
					[2. * x as f32 + 1., 0., 0.],
					[2. * x as f32, 0., 1.],
				]
			})
			.collect();
		s.indices = (0..72).collect();
		s.validate().unwrap();
		let tree = ParticleTriangleSurface::new(&s, Mat4::IDENTITY).unwrap();
		for i in 0..24 {
			let p = Vec3::new(i as f32 * 2. + 0.25, -1., 0.25);
			assert!(tree.segment_hit(p, p + 3. * Vec3::Y));
			assert!(!tree.segment_hit(p + Vec3::X, p + Vec3::X + 3. * Vec3::Y));
		}
		s.indices = vec![0, 1, 72].into();
		assert!(s.validate().is_err());
		s.indices = vec![0, 1].into();
		assert!(s.validate().is_err());
	}
}
