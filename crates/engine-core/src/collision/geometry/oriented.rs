//! Geometric contacts for an opt-in box under an orthogonal world transform.

use crate::{Bounds3, scene_data::ColliderData};
use glam::{DVec3, Mat4, Vec3};

const AXES: [DVec3; 3] = [DVec3::X, DVec3::Y, DVec3::Z];
const MIN_SAT_AXIS_LENGTH_SQUARED: f64 = 1.0e-24;

#[derive(Clone, Copy)]
pub(in crate::collision) struct OrientedBox {
	center: DVec3,
	axes: [DVec3; 3],
	half: DVec3,
}

/// Prepared surface for repeated vertical queries against an authored oriented box.
pub struct OrientedBoxSurface {
	shape: OrientedBox,
	bounds: Bounds3,
}

impl OrientedBoxSurface {
	pub fn new(collider: &ColliderData, matrix: Mat4) -> Result<Self, String> {
		let ColliderData::OrientedBox {
			half_extents,
			offset,
			..
		} = collider
		else {
			return Err("Oriented box surface requires an oriented box collider".into());
		};
		collider.validate()?;
		let shape = OrientedBox::new(matrix, *offset, *half_extents)?;
		Ok(Self {
			shape,
			bounds: shape.bounds()?,
		})
	}

	/// Highest intersection at the given world X/Z and its slope in degrees.
	pub fn height_and_slope(&self, x: f32, z: f32) -> Option<(f32, f32)> {
		let (height, normal) = self.shape.top_surface(self.bounds, x, z)?;
		Some((height, normal.y.clamp(0.0, 1.0).acos().to_degrees()))
	}
}

impl OrientedBox {
	pub(super) fn query_parts(self) -> (DVec3, [DVec3; 3], DVec3) {
		(self.center, self.axes, self.half)
	}

	pub(super) fn new(matrix: Mat4, offset: [f32; 3], half: [f32; 3]) -> Result<Self, String> {
		if !matrix.is_finite()
			|| [
				matrix.x_axis.w,
				matrix.y_axis.w,
				matrix.z_axis.w,
				matrix.w_axis.w,
			] != [0.0, 0.0, 0.0, 1.0]
		{
			return Err("Oriented box needs a finite affine world transform".into());
		}
		let columns =
			[matrix.x_axis, matrix.y_axis, matrix.z_axis].map(|axis| axis.truncate().as_dvec3());
		let scale = columns.map(DVec3::length);
		if scale
			.iter()
			.any(|scale| !scale.is_finite() || *scale == 0.0)
		{
			return Err("Oriented box needs a finite nonzero world scale".into());
		}
		let [x, y, z] = std::array::from_fn(|i| columns[i] / scale[i]);
		if x.dot(y).abs().max(x.dot(z).abs()).max(y.dot(z).abs()) > 1.0e-5 {
			return Err("Oriented box world transform cannot be sheared".into());
		}
		// Reconstruct exactly orthogonal axes after accepting ordinary f32 TRS rounding.
		let y = (y - x * x.dot(y)).normalize();
		let cross = x.cross(y);
		let z = cross * cross.dot(z).signum();
		let offset = offset.map(f64::from);
		let center = matrix.w_axis.truncate().as_dvec3()
			+ columns[0] * offset[0]
			+ columns[1] * offset[1]
			+ columns[2] * offset[2];
		Ok(Self {
			center,
			axes: [x, y, z],
			half: DVec3::from_array(half.map(f64::from)) * DVec3::from_array(scale),
		})
	}

	pub(in crate::collision) fn from_bounds(bounds: Bounds3) -> Self {
		let min = Vec3::from_array(bounds.min()).as_dvec3();
		let max = Vec3::from_array(bounds.max()).as_dvec3();
		Self {
			center: (min + max) * 0.5,
			axes: AXES,
			half: (max - min) * 0.5,
		}
	}

	pub(super) fn bounds(self) -> Result<Bounds3, String> {
		let radius = DVec3::from_array(AXES.map(|axis| self.radius(axis)));
		// Round outwards so the f32 broad phase cannot lose a real face of the box.
		let min = (self.center - radius).to_array().map(|value| {
			let rounded = value as f32;
			if f64::from(rounded) > value {
				rounded.next_down()
			} else {
				rounded
			}
		});
		let max = (self.center + radius).to_array().map(|value| {
			let rounded = value as f32;
			if f64::from(rounded) < value {
				rounded.next_up()
			} else {
				rounded
			}
		});
		Bounds3::new(min, max)
	}

	pub(in crate::collision) fn corners(self) -> [[f32; 3]; 8] {
		std::array::from_fn(|corner| {
			let local = DVec3::from_array(std::array::from_fn(|axis| {
				if corner & (1 << axis) == 0 {
					-self.half[axis]
				} else {
					self.half[axis]
				}
			}));
			(self.center + self.world_direction(local))
				.as_vec3()
				.to_array()
		})
	}

	pub(super) fn translated(self, delta: DVec3) -> Self {
		Self {
			center: self.center + delta,
			..self
		}
	}

	pub(super) fn box_contact(self, other: Self) -> Option<(Vec3, f32)> {
		let relative = other.center - self.center;
		let mut closest: Option<(DVec3, f64)> = None;
		for axis in self.separating_axes(other) {
			let side = relative.dot(axis);
			let depth = self.radius(axis) + other.radius(axis) - side.abs();
			if depth < 0.0 {
				return None;
			}
			if closest.is_none_or(|(_, old)| depth < old) {
				closest = Some((if side < 0.0 { -axis } else { axis }, depth));
			}
		}
		closest.map(|(normal, depth)| (normal.as_vec3(), depth as f32))
	}

	/// Intersect overlap intervals along each SAT axis for a box translated linearly.
	pub(super) fn sweep_box(self, obstacle: Self, delta: Vec3) -> Option<(f64, Vec3)> {
		let movement = delta.as_dvec3();
		let relative = self.center - obstacle.center;
		let mut near = f64::NEG_INFINITY;
		let mut far = 1.0_f64;
		let mut normal = DVec3::ZERO;
		for axis in self.separating_axes(obstacle) {
			let start = relative.dot(axis);
			let speed = movement.dot(axis);
			let limit = self.radius(axis) + obstacle.radius(axis);
			if speed == 0.0 {
				if start.abs() >= limit {
					return None;
				}
				continue;
			}
			let first = (-limit - start) / speed;
			let last = (limit - start) / speed;
			let enter = first.min(last);
			if enter > near {
				near = enter;
				normal = axis * speed.signum();
			}
			far = far.min(first.max(last));
			if near > far || far <= 0.0 {
				return None;
			}
		}
		if near >= 0.0 {
			return (near <= 1.0).then(|| (near, normal.as_vec3()));
		}
		let (normal, _) = self.box_contact(obstacle)?;
		(movement.dot(normal.as_dvec3()) > 0.0).then_some((0.0, normal))
	}

	/// Outward normal and penetration for an overlapping sphere.
	pub(super) fn sphere_contact(self, center: Vec3, radius: f32) -> Option<(Vec3, f32)> {
		self.local_sphere_contact(self.local_point(center.as_dvec3()), f64::from(radius))
			.map(|(normal, depth)| (self.world_direction(normal).as_vec3(), depth as f32))
	}

	/// Cast against the exact rounded distance field. Each interval has a fixed
	/// set of axes outside the box, so squared distance is a quadratic there.
	pub(in crate::collision) fn sweep_sphere(
		self,
		center: DVec3,
		radius: f64,
		delta: DVec3,
	) -> Option<(f64, Vec3)> {
		let from = self.local_point(center);
		let movement = self.local_direction(delta);
		if let Some((outward, _)) = self.local_sphere_contact(from, radius) {
			return (movement.dot(outward) < 0.0)
				.then(|| (0.0, self.world_direction(outward).as_vec3()));
		}
		let mut boundaries = [1.0_f64; 8];
		boundaries[0] = 0.0;
		let mut next = 1;
		for axis in 0..3 {
			if movement[axis] == 0.0 {
				continue;
			}
			for face in [-self.half[axis], self.half[axis]] {
				let time = (face - from[axis]) / movement[axis];
				if 0.0 < time && time < 1.0 {
					boundaries[next] = time;
					next += 1;
				}
			}
		}
		let boundaries = &mut boundaries[..=next];
		boundaries.sort_unstable_by(f64::total_cmp);
		for interval in boundaries.windows(2) {
			let [begin, end] = [interval[0], interval[1]];
			if end <= begin {
				continue;
			}
			let middle = from + movement * ((begin + end) * 0.5);
			let origin = from + movement * begin;
			let mut displacement = DVec3::ZERO;
			let mut velocity = DVec3::ZERO;
			for axis in 0..3 {
				if middle[axis].abs() > self.half[axis] {
					displacement[axis] = origin[axis] - middle[axis].signum() * self.half[axis];
					velocity[axis] = movement[axis];
				}
			}
			let distance = displacement.length_squared() - radius * radius;
			let derivative = displacement.dot(velocity);
			let discriminant = derivative * derivative - velocity.length_squared() * distance;
			if derivative >= 0.0 || discriminant < 0.0 {
				continue;
			}
			let local_time = distance.max(0.0) / (-derivative + discriminant.sqrt());
			if local_time <= end - begin {
				let normal = (displacement + velocity * local_time).try_normalize()?;
				return Some((begin + local_time, self.world_direction(normal).as_vec3()));
			}
		}
		None
	}

	/// Segment through the actual box.
	/// The returned normal is outward. With `closed`, endpoint and tangent contact count.
	pub(in crate::collision) fn segment(
		self,
		from: DVec3,
		delta: DVec3,
		closed: bool,
	) -> Option<(f64, Vec3)> {
		let start = self.local_point(from);
		let delta = self.local_direction(delta);
		let half = self.half;
		let mut near = f64::NEG_INFINITY;
		let mut far = 1.0_f64;
		let mut normal = DVec3::ZERO;
		for axis in 0..3 {
			if delta[axis] == 0.0 {
				if start[axis].abs() > half[axis] {
					return None;
				}
				continue;
			}
			let first = (-half[axis] - start[axis]) / delta[axis];
			let last = (half[axis] - start[axis]) / delta[axis];
			if first.min(last) > near {
				near = first.min(last);
				normal = AXES[axis] * -delta[axis].signum();
			}
			far = far.min(first.max(last));
			if near > far || (closed && far < 0.0) || (!closed && far <= 0.0) {
				return None;
			}
		}
		if near < 0.0 {
			normal = Self::escape_face(start, half).0;
		}
		Some((near.max(0.0), self.world_direction(normal).as_vec3()))
	}

	pub(in crate::collision) fn penetrates_sphere(self, center: DVec3, radius: f64) -> bool {
		self.local_sphere_contact(self.local_point(center), radius)
			.is_some_and(|(_, depth)| depth > 0.0)
	}

	pub(in crate::collision) fn top_surface(
		self,
		bounds: Bounds3,
		x: f32,
		z: f32,
	) -> Option<(f32, Vec3)> {
		let min = bounds.min();
		let max = bounds.max();
		if !(min[0]..=max[0]).contains(&x) || !(min[2]..=max[2]).contains(&z) {
			return None;
		}
		let top = f64::from(max[1]);
		let bottom = f64::from(min[1]);
		let padding = (top - bottom).max(1.0);
		let from = DVec3::new(f64::from(x), top + padding, f64::from(z));
		let delta = DVec3::NEG_Y * (top - bottom + 2.0 * padding);
		let (fraction, normal) = self.segment(from, delta, true)?;
		Some(((from.y + fraction * delta.y) as f32, normal))
	}

	pub(in crate::collision) fn has_horizontal_face(self) -> bool {
		self.axes
			.iter()
			.any(|axis| axis.x.abs().max(axis.z.abs()) <= 1.0e-5)
	}

	fn separating_axes(self, other: Self) -> impl Iterator<Item = DVec3> {
		self.axes
			.into_iter()
			.chain(other.axes)
			.chain(self.axes.into_iter().flat_map(move |a| {
				other.axes.into_iter().filter_map(move |b| {
					let cross = a.cross(b);
					(cross.length_squared() > MIN_SAT_AXIS_LENGTH_SQUARED)
						.then(|| cross.normalize())
				})
			}))
	}

	fn radius(self, axis: DVec3) -> f64 {
		self.local_direction(axis).abs().dot(self.half)
	}

	fn local_point(self, point: DVec3) -> DVec3 {
		self.local_direction(point - self.center)
	}

	fn local_direction(self, direction: DVec3) -> DVec3 {
		DVec3::from_array(self.axes.map(|axis| axis.dot(direction)))
	}

	fn world_direction(self, local: DVec3) -> DVec3 {
		self.axes[0] * local.x + self.axes[1] * local.y + self.axes[2] * local.z
	}

	fn local_sphere_contact(self, center: DVec3, radius: f64) -> Option<(DVec3, f64)> {
		let displacement = center - center.clamp(-self.half, self.half);
		let distance = displacement.length();
		if distance > 0.0 {
			return (distance <= radius).then(|| (displacement / distance, radius - distance));
		}
		let (normal, depth) = Self::escape_face(center, self.half);
		Some((normal, radius + depth))
	}

	fn escape_face(point: DVec3, half: DVec3) -> (DVec3, f64) {
		let depth = half - point.abs();
		let axis = if depth.x <= depth.y && depth.x <= depth.z {
			0
		} else if depth.y <= depth.z {
			1
		} else {
			2
		};
		(
			AXES[axis] * if point[axis] < 0.0 { -1.0 } else { 1.0 },
			depth[axis],
		)
	}
}
