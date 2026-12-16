//! Deterministic median-split acceleration for closest-hit and shadow rays.

use glam::DVec3;

use super::{ProbeBakeTriangle, check_cancelled, vector};

const TRIANGLES_PER_LEAF: usize = 8;
const MAX_TRAVERSAL_VISITS: usize = 64_000_000;
const CANCELLATION_INTERVAL: usize = 4096;

#[derive(Clone, Copy)]
pub(super) struct BakeRay {
	pub origin: DVec3,
	pub direction: DVec3,
	min_distance: f64,
	max_distance: f64,
}

impl BakeRay {
	pub(super) fn new(origin: DVec3, direction: DVec3, max_distance: f64) -> Self {
		Self {
			origin,
			direction,
			min_distance: (8.0 * f64::EPSILON * origin.abs().max_element()).max(1.0e-6),
			max_distance,
		}
	}
}

pub(super) struct Hit {
	pub distance: f64,
	pub triangle: usize,
	pub normal: DVec3,
	pub albedo: DVec3,
}

pub(super) struct RayBudget<'a> {
	remaining: usize,
	cancelled: &'a mut dyn FnMut() -> bool,
}

impl<'a> RayBudget<'a> {
	pub(super) fn new(cancelled: &'a mut impl FnMut() -> bool) -> Self {
		Self {
			remaining: MAX_TRAVERSAL_VISITS,
			cancelled,
		}
	}

	pub(super) fn check_cancelled(&mut self) -> Result<(), String> {
		if (self.cancelled)() {
			Err("Probe bake canceled".into())
		} else {
			Ok(())
		}
	}

	fn visit(&mut self) -> Result<(), String> {
		self.remaining = self.remaining.checked_sub(1).ok_or(
			"Probe bake exceeded its ray-traversal budget. Use a smaller grid or simpler geometry.",
		)?;
		if self.remaining.is_multiple_of(CANCELLATION_INTERVAL) {
			self.check_cancelled()?;
		}
		Ok(())
	}
}

pub(super) struct BakeGeometry {
	triangles: Vec<Triangle>,
	nodes: Vec<Node>,
	root: Option<usize>,
}

impl BakeGeometry {
	pub(super) fn new(
		source: &[ProbeBakeTriangle],
		cancelled: &mut impl FnMut() -> bool,
	) -> Result<Self, String> {
		let mut triangles = Vec::with_capacity(source.len());
		for (index, face) in source.iter().enumerate() {
			if index % 256 == 0 {
				check_cancelled(cancelled)?;
			}
			if let Some(triangle) = Triangle::new(index, face) {
				triangles.push(triangle);
			}
		}
		let mut nodes = Vec::new();
		let root = if triangles.is_empty() {
			None
		} else {
			Some(Node::build(&mut triangles, 0, &mut nodes, cancelled)?)
		};
		Ok(Self {
			triangles,
			nodes,
			root,
		})
	}

	pub(super) fn trace(
		&self,
		ray: BakeRay,
		ignore_face: Option<usize>,
		budget: &mut RayBudget<'_>,
	) -> Result<Option<Hit>, String> {
		self.run(ray, ignore_face, false, budget)
	}

	pub(super) fn occluded(
		&self,
		ray: BakeRay,
		ignore_face: usize,
		budget: &mut RayBudget<'_>,
	) -> Result<bool, String> {
		Ok(self.run(ray, Some(ignore_face), true, budget)?.is_some())
	}

	fn run(
		&self,
		ray: BakeRay,
		ignore_face: Option<usize>,
		stop_at_any: bool,
		budget: &mut RayBudget<'_>,
	) -> Result<Option<Hit>, String> {
		if let Some(root) = self.root.filter(|_| ray.min_distance < ray.max_distance) {
			let mut trace = Trace {
				ray,
				ignore_face,
				stop_at_any,
				hit: None,
			};
			self.visit(root, &mut trace, budget)?;
			Ok(trace.hit)
		} else {
			Ok(None)
		}
	}

	fn visit(
		&self,
		index: usize,
		trace: &mut Trace,
		budget: &mut RayBudget<'_>,
	) -> Result<bool, String> {
		budget.visit()?;
		let node = &self.nodes[index];
		if !node.bounds.intersects(trace.ray, trace.max_distance()) {
			return Ok(false);
		}
		match node.contents {
			NodeContents::Leaf { start, end } => {
				for face in &self.triangles[start..end] {
					budget.visit()?;
					if trace.ignore_face == Some(face.index) {
						continue;
					}
					let Some(distance) = face.intersection(trace.ray, trace.max_distance()) else {
						continue;
					};
					let best = trace.hit.as_ref();
					if best.is_none_or(|hit| {
						distance < hit.distance
							|| (distance == hit.distance && face.index < hit.triangle)
					}) {
						trace.hit = Some(Hit {
							distance,
							triangle: face.index,
							normal: face.normal,
							albedo: face.albedo,
						});
					}
					if trace.stop_at_any {
						return Ok(true);
					}
				}
				Ok(false)
			}
			NodeContents::Branch { axis, left, right } => {
				let (near, far) = if trace.ray.direction[axis] >= 0.0 {
					(left, right)
				} else {
					(right, left)
				};
				Ok(self.visit(near, trace, budget)? || self.visit(far, trace, budget)?)
			}
		}
	}
}

struct Trace {
	ray: BakeRay,
	ignore_face: Option<usize>,
	stop_at_any: bool,
	hit: Option<Hit>,
}

impl Trace {
	fn max_distance(&self) -> f64 {
		self.hit
			.as_ref()
			.map_or(self.ray.max_distance, |hit| hit.distance)
	}
}

struct Triangle {
	index: usize,
	origin: DVec3,
	edge1: DVec3,
	edge2: DVec3,
	determinant_epsilon: f64,
	normal: DVec3,
	albedo: DVec3,
	bounds: Aabb,
}

impl Triangle {
	fn new(index: usize, face: &ProbeBakeTriangle) -> Option<Self> {
		let [a, b, c] = face.vertices.map(vector);
		let edge1 = b - a;
		let edge2 = c - a;
		let normal = edge1.cross(edge2).try_normalize()?;
		Some(Self {
			index,
			origin: a,
			edge1,
			edge2,
			determinant_epsilon: f64::EPSILON * edge1.length() * edge2.length(),
			normal,
			albedo: vector(face.albedo),
			bounds: Aabb {
				min: a.min(b).min(c),
				max: a.max(b).max(c),
			},
		})
	}

	fn intersection(&self, ray: BakeRay, closest_distance: f64) -> Option<f64> {
		let p = ray.direction.cross(self.edge2);
		let det = self.edge1.dot(p);
		if det.abs() <= self.determinant_epsilon {
			return None;
		}
		let inverse = det.recip();
		let from_origin = ray.origin - self.origin;
		let u = from_origin.dot(p) * inverse;
		let q = from_origin.cross(self.edge1);
		let v = ray.direction.dot(q) * inverse;
		let t = self.edge2.dot(q) * inverse;
		const EDGE_TOLERANCE: f64 = 1.0e-9;
		(u >= -EDGE_TOLERANCE
			&& v >= -EDGE_TOLERANCE
			&& u + v <= 1.0 + EDGE_TOLERANCE
			&& t > ray.min_distance
			&& t < ray.max_distance
			&& t <= closest_distance)
			.then_some(t)
	}
}

struct Node {
	bounds: Aabb,
	contents: NodeContents,
}

enum NodeContents {
	Leaf {
		start: usize,
		end: usize,
	},
	Branch {
		axis: usize,
		left: usize,
		right: usize,
	},
}

impl Node {
	fn build(
		triangles: &mut [Triangle],
		start: usize,
		nodes: &mut Vec<Self>,
		cancelled: &mut impl FnMut() -> bool,
	) -> Result<usize, String> {
		check_cancelled(cancelled)?;
		let bounds = triangles
			.iter()
			.skip(1)
			.fold(triangles[0].bounds, |bounds, face| {
				bounds.union(face.bounds)
			});
		let contents = if triangles.len() <= TRIANGLES_PER_LEAF {
			NodeContents::Leaf {
				start,
				end: start + triangles.len(),
			}
		} else {
			let axis = (bounds.max - bounds.min).max_position();
			let middle = triangles.len() / 2;
			let center = |face: &Triangle| face.bounds.min[axis] + face.bounds.max[axis];
			triangles.select_nth_unstable_by(middle, |a, b| {
				center(a).total_cmp(&center(b)).then(a.index.cmp(&b.index))
			});
			let (left, right) = triangles.split_at_mut(middle);
			let left = Self::build(left, start, nodes, cancelled)?;
			let right = Self::build(right, start + middle, nodes, cancelled)?;
			NodeContents::Branch { axis, left, right }
		};
		let index = nodes.len();
		nodes.push(Self { bounds, contents });
		Ok(index)
	}
}

#[derive(Clone, Copy)]
struct Aabb {
	min: DVec3,
	max: DVec3,
}

impl Aabb {
	fn union(self, other: Self) -> Self {
		Self {
			min: self.min.min(other.min),
			max: self.max.max(other.max),
		}
	}

	fn intersects(self, ray: BakeRay, max_distance: f64) -> bool {
		let mut near = ray.min_distance;
		let mut far = max_distance;
		for axis in 0..3 {
			let origin = ray.origin[axis];
			let direction = ray.direction[axis];
			if direction == 0.0 {
				if origin < self.min[axis] || origin > self.max[axis] {
					return false;
				}
			} else {
				let a = (self.min[axis] - origin) / direction;
				let b = (self.max[axis] - origin) / direction;
				near = near.max(a.min(b));
				far = far.min(a.max(b));
				if near > far {
					return false;
				}
			}
		}
		true
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn closest_face_is_deterministic_across_tree_leaves() {
		let face = |depth: f32| ProbeBakeTriangle {
			vertices: [[-1.0, -1.0, depth], [0.0, 1.0, depth], [1.0, -1.0, depth]],
			albedo: [0.5; 3],
		};
		let mut input: Vec<_> = (0..104)
			.map(|index| face(100.0 - (index % 70) as f32))
			.collect();
		input[22] = face(1.0);
		input[69] = face(1.0);
		let geom = BakeGeometry::new(&input, &mut || false).unwrap();
		let mut stop = || false;
		let mut budget = RayBudget::new(&mut stop);
		let ray = BakeRay::new(DVec3::ZERO, DVec3::Z, f64::INFINITY);
		let closest = geom.trace(ray, None, &mut budget).unwrap().unwrap();
		assert_eq!(closest.triangle, 22);
		assert_eq!(closest.distance, 1.0);
		assert!(geom.occluded(ray, 22, &mut budget).unwrap());
		let near_only = BakeRay::new(DVec3::ZERO, DVec3::Z, 0.9);
		assert!(!geom.occluded(near_only, 22, &mut budget).unwrap());
	}

	#[test]
	fn budget_failure_does_not_return_partial_hit() {
		let input = [ProbeBakeTriangle {
			vertices: [[-1.0, -1.0, 1.0], [0.0, 1.0, 1.0], [1.0, -1.0, 1.0]],
			albedo: [1.0; 3],
		}];
		let geom = BakeGeometry::new(&input, &mut || false).unwrap();
		let mut stop = || false;
		let mut budget = RayBudget {
			remaining: 1,
			cancelled: &mut stop,
		};
		let ray = BakeRay::new(DVec3::ZERO, DVec3::Z, f64::INFINITY);
		assert!(
			matches!(geom.trace(ray, None, &mut budget), Err(error) if error.contains("budget"))
		);
	}
}
