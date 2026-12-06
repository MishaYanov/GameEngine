//! Authored water geometry shared by engine validation and native presentation.

use glam::DVec2;
use serde::{Deserialize, Serialize, de};

use crate::{Bounds3, asset_catalog::AssetId};

pub const WATER_RECIPE_SUFFIX: &str = ".water.json";
pub const MAX_WATER_RECIPE_BYTES: usize = 256 * 1024;
const MAX_WATER_POINTS: usize = 256;
const MAX_POSITION: f32 = 100_000.0;
const MIN_EDGE: f64 = 0.001;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WaterRecipe {
	pub schema_version: u32,
	pub shape: WaterShape,
	pub color_linear: [f32; 3],
	pub opacity: f32,
	pub surface_pattern: Option<AssetId>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WaterShape {
	River {
		#[serde(deserialize_with = "bounded_points")]
		points: Vec<RiverPoint>,
	},
	Body {
		#[serde(deserialize_with = "bounded_points")]
		boundary: Vec<[f32; 2]>,
		elevation: f32,
	},
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RiverPoint {
	pub position: [f32; 3],
	pub width: f32,
	pub speed: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaterVertex {
	pub position: [f32; 3],
	pub flow_uv: [f32; 2],
	pub speed: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WaterGeometry {
	pub vertices: Vec<WaterVertex>,
	pub indices: Vec<u32>,
	pub bounds: Bounds3,
}

impl WaterRecipe {
	pub fn from_json(bytes: &[u8]) -> Result<Self, String> {
		Self::from_json_with_geometry(bytes).map(|(recipe, _)| recipe)
	}

	/// Decode a bounded recipe and return the exact geometry used to validate it.
	pub fn from_json_with_geometry(bytes: &[u8]) -> Result<(Self, WaterGeometry), String> {
		let recipe = Self::decode_json(bytes)?;
		let geometry = recipe.geometry()?;
		Ok((recipe, geometry))
	}

	/// Decode the bounded DTO before charging geometry work. Call `geometry`
	/// before using the decoded recipe as a scene asset.
	pub fn decode_json(bytes: &[u8]) -> Result<Self, String> {
		if bytes.len() > MAX_WATER_RECIPE_BYTES {
			return Err("Water recipe exceeds 256 KiB".into());
		}
		serde_json::from_slice(bytes).map_err(|error| error.to_string())
	}

	/// Charge a bound on polygon comparisons before starting mesh generation.
	pub fn geometry_work(&self) -> Result<u64, String> {
		match &self.shape {
			WaterShape::River { points } if (2..=MAX_WATER_POINTS).contains(&points.len()) => {
				let bank_points = 2 * points.len() as u64;
				Ok(bank_points * bank_points)
			}
			WaterShape::Body { boundary, .. }
				if (3..=MAX_WATER_POINTS).contains(&boundary.len()) =>
			{
				let count = boundary.len() as u64;
				// Intersection tests and every possible ear and candidate point.
				Ok(count * count + count * (count + 1) * (2 * count + 1) / 6)
			}
			_ => Err("Water recipe needs 2–256 river points or 3–256 shoreline points".into()),
		}
	}

	pub fn geometry(&self) -> Result<WaterGeometry, String> {
		self.build_geometry(&mut || Ok(()))
	}

	/// Return `None` when scene preparation is superseded during geometry work.
	pub fn geometry_cancellable(
		&self,
		mut cancelled: impl FnMut() -> bool,
	) -> Result<Option<WaterGeometry>, String> {
		let mut stopped = false;
		let geometry = self.build_geometry(&mut || {
			stopped = cancelled();
			if stopped {
				Err("Water mesh preparation canceled".into())
			} else {
				Ok(())
			}
		});
		if stopped {
			Ok(None)
		} else {
			geometry.map(Some)
		}
	}

	fn build_geometry(
		&self,
		checkpoint: &mut dyn FnMut() -> Result<(), String>,
	) -> Result<WaterGeometry, String> {
		checkpoint()?;
		if self.schema_version != 1
			|| !self
				.color_linear
				.iter()
				.all(|value| (0.0..=1.0).contains(value))
			|| !(0.0..=1.0).contains(&self.opacity)
		{
			return Err(
				"Use a version 1 water recipe with finite color and opacity between zero and one"
					.into(),
			);
		}
		let (vertices, indices) = match &self.shape {
			WaterShape::River { points } => river_geometry(points, checkpoint)?,
			WaterShape::Body {
				boundary,
				elevation,
			} => body_geometry(boundary, *elevation, checkpoint)?,
		};
		let bounds = Bounds3::from_points(vertices.iter().map(|vertex| vertex.position))?
			.ok_or("Water geometry has no vertices")?;
		Ok(WaterGeometry {
			vertices,
			indices,
			bounds,
		})
	}
}

fn river_geometry(
	points: &[RiverPoint],
	checkpoint: &mut dyn FnMut() -> Result<(), String>,
) -> Result<(Vec<WaterVertex>, Vec<u32>), String> {
	if !(2..=MAX_WATER_POINTS).contains(&points.len())
		|| points.iter().any(|point| {
			point.position.iter().any(|&value| !valid_position(value))
				|| !(0.05..=1024.0).contains(&point.width)
				|| !(0.0..=30.0).contains(&point.speed)
		}) {
		return Err("River requires 2–256 points with finite positions, bounded widths and nonnegative flow speeds".into());
	}
	let centers: Vec<_> = points
		.iter()
		.map(|point| DVec2::new(f64::from(point.position[0]), f64::from(point.position[2])))
		.collect();
	let edges: Vec<_> = centers.windows(2).map(|pair| pair[1] - pair[0]).collect();
	if edges
		.iter()
		.any(|edge| edge.length_squared() < MIN_EDGE * MIN_EDGE)
	{
		return Err("River points must be at least 0.001 scene units apart horizontally".into());
	}
	let directions: Vec<_> = edges.iter().map(|edge| edge.normalize()).collect();
	let mut vertices = Vec::with_capacity(points.len() * 2);
	let mut length = 0.0;
	for (index, point) in points.iter().enumerate() {
		let previous = directions[index.saturating_sub(1)];
		let next = directions[index.min(directions.len() - 1)];
		let normal = (previous.perp() + next.perp())
			.try_normalize()
			.ok_or("River reverses direction at a centerline point")?;
		let fraction = normal.dot(next.perp());
		if fraction < 0.25 {
			return Err("Widen the river's turn radius to avoid a folded bank".into());
		}
		let offset = normal * (f64::from(point.width) * 0.5 / fraction);
		if index > 0 {
			length += edges[index - 1].length();
		}
		for (edge, pos) in [centers[index] - offset, centers[index] + offset]
			.into_iter()
			.enumerate()
		{
			vertices.push(WaterVertex {
				position: [pos.x as f32, point.position[1], pos.y as f32],
				flow_uv: [edge as f32, length as f32],
				speed: point.speed,
			});
		}
	}
	let bank = (0..points.len())
		.map(|i| vertices[2 * i].position)
		.chain(
			(0..points.len())
				.rev()
				.map(|i| vertices[2 * i + 1].position),
		)
		.map(|[x, _, z]| DVec2::new(f64::from(x), f64::from(z)))
		.collect::<Vec<_>>();
	validate_simple_polygon(&bank, checkpoint)?;
	let mut indices = Vec::with_capacity(edges.len() * 6);
	for edge in 0..edges.len() as u32 {
		let a = 2 * edge;
		for triangle in [[a, a + 1, a + 2], [a + 1, a + 3, a + 2]] {
			let [a, b, c] = triangle.map(|index| {
				let [x, _, z] = vertices[index as usize].position;
				DVec2::new(f64::from(x), f64::from(z))
			});
			if cross(a, b, c) >= 0.0 {
				return Err("River banks fold across the centerline. Adjust the width or add space between points.".into());
			}
			indices.extend_from_slice(&triangle);
		}
	}
	Ok((vertices, indices))
}

fn body_geometry(
	boundary: &[[f32; 2]],
	elevation: f32,
	checkpoint: &mut dyn FnMut() -> Result<(), String>,
) -> Result<(Vec<WaterVertex>, Vec<u32>), String> {
	if !(3..=MAX_WATER_POINTS).contains(&boundary.len())
		|| !valid_position(elevation)
		|| boundary
			.iter()
			.flatten()
			.any(|&value| !valid_position(value))
	{
		return Err(
			"Water body requires 3–256 bounded shoreline points and a finite elevation".into(),
		);
	}
	let points: Vec<_> = boundary
		.iter()
		.map(|point| DVec2::from_array(point.map(f64::from)))
		.collect();
	validate_simple_polygon(&points, checkpoint)?;
	let area = (0..points.len())
		.map(|i| points[i].perp_dot(points[(i + 1) % points.len()]))
		.sum::<f64>();
	if area.abs() < MIN_EDGE * MIN_EDGE {
		return Err("Water body has no usable surface area".into());
	}
	let mut ring: Vec<_> = (0..boundary.len()).collect();
	if area > 0.0 {
		ring.reverse();
	}
	let mut indices = Vec::with_capacity((ring.len() - 2) * 3);
	while ring.len() > 3 {
		checkpoint()?;
		let ear = (0..ring.len())
			.find(|&index| {
				let [a, b, c] = ring_triangle(&ring, index);
				let [pa, pb, pc] = [points[a], points[b], points[c]];
				cross(pa, pb, pc) < 0.0
					&& ring.iter().copied().all(|other| {
						[a, b, c].contains(&other) || !in_triangle([pa, pb, pc], points[other])
					})
			})
			.ok_or("Water body shoreline could not be triangulated")?;
		indices.extend_from_slice(&ring_triangle(&ring, ear).map(|vertex| vertex as u32));
		ring.remove(ear);
	}
	if cross(points[ring[0]], points[ring[1]], points[ring[2]]) >= 0.0 {
		return Err("Water body shoreline contains a degenerate terminal triangle".into());
	}
	indices.extend(ring.into_iter().map(|vertex| vertex as u32));
	let vertices = boundary
		.iter()
		.map(|&[x, z]| WaterVertex {
			position: [x, elevation, z],
			flow_uv: [x, z],
			speed: 0.0,
		})
		.collect();
	Ok((vertices, indices))
}

fn ring_triangle(ring: &[usize], index: usize) -> [usize; 3] {
	let len = ring.len();
	[
		ring[(index + len - 1) % len],
		ring[index],
		ring[(index + 1) % len],
	]
}

fn cross(a: DVec2, b: DVec2, c: DVec2) -> f64 {
	(b - a).perp_dot(c - a)
}

fn in_triangle([a, b, c]: [DVec2; 3], point: DVec2) -> bool {
	cross(a, b, point) <= 0.0 && cross(b, c, point) <= 0.0 && cross(c, a, point) <= 0.0
}

fn valid_position(value: f32) -> bool {
	(-MAX_POSITION..=MAX_POSITION).contains(&value)
}

fn bounded_points<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
	D: de::Deserializer<'de>,
	T: Deserialize<'de>,
{
	struct Points<T>(std::marker::PhantomData<T>);
	impl<'de, T: Deserialize<'de>> de::Visitor<'de> for Points<T> {
		type Value = Vec<T>;

		fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
			write!(formatter, "at most {MAX_WATER_POINTS} water points")
		}

		fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
			let mut points = Vec::with_capacity(seq.size_hint().unwrap_or(0).min(MAX_WATER_POINTS));
			while let Some(point) = seq.next_element()? {
				if points.len() == MAX_WATER_POINTS {
					return Err(de::Error::custom("Water recipe exceeds 256 points"));
				}
				points.push(point);
			}
			Ok(points)
		}
	}
	deserializer.deserialize_seq(Points(std::marker::PhantomData))
}

fn validate_simple_polygon(
	points: &[DVec2],
	checkpoint: &mut dyn FnMut() -> Result<(), String>,
) -> Result<(), String> {
	for i in 0..points.len() {
		checkpoint()?;
		let next = (i + 1) % points.len();
		let (a, b) = (points[i], points[next]);
		if a.distance_squared(b) < MIN_EDGE * MIN_EDGE {
			return Err(
				"Water boundary has duplicate points or an edge shorter than 0.001 scene units"
					.into(),
			);
		}
		for j in i + 2..points.len() {
			let right = (j + 1) % points.len();
			if right == i {
				continue;
			}
			let (c, d) = (points[j], points[right]);
			if segments_intersect(a, b, c, d) {
				return Err("Water boundary intersects itself".into());
			}
		}
	}
	Ok(())
}

fn segments_intersect(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> bool {
	let [ab_c, ab_d, cd_a, cd_b] = [
		cross(a, b, c),
		cross(a, b, d),
		cross(c, d, a),
		cross(c, d, b),
	];
	let crosses = |x: f64, y: f64| (x < 0.0 && y > 0.0) || (x > 0.0 && y < 0.0);
	let contains = |start: DVec2, end: DVec2, point: DVec2| {
		point.cmpge(start.min(end)).all() && point.cmple(start.max(end)).all()
	};
	crosses(ab_c, ab_d) && crosses(cd_a, cd_b)
		|| ab_c == 0.0 && contains(a, b, c)
		|| ab_d == 0.0 && contains(a, b, d)
		|| cd_a == 0.0 && contains(c, d, a)
		|| cd_b == 0.0 && contains(c, d, b)
}

#[cfg(test)]
mod tests {
	use super::*;

	fn recipe(shape: WaterShape) -> WaterRecipe {
		WaterRecipe {
			schema_version: 1,
			shape,
			color_linear: [0.03, 0.12, 0.2],
			opacity: 0.5,
			surface_pattern: None,
		}
	}

	#[test]
	fn river_progresses_downstream_with_per_point_width_level_and_speed() {
		let river = recipe(WaterShape::River {
			points: vec![
				RiverPoint {
					position: [0.0, 2.0, 0.0],
					width: 2.0,
					speed: 1.0,
				},
				RiverPoint {
					position: [0.0, 1.9, 4.0],
					width: 1.0,
					speed: 2.0,
				},
				RiverPoint {
					position: [2.0, 1.6, 8.0],
					width: 3.0,
					speed: 1.5,
				},
			],
		});
		let mesh = river.geometry().unwrap();
		assert_eq!(mesh.vertices[0].position, [1.0, 2.0, 0.0]);
		assert_eq!(mesh.vertices[2].flow_uv[1], 4.0);
		assert_eq!(mesh.vertices[2].speed, 2.0);
		assert_eq!(mesh.vertices[4].position[1], 1.6);
		assert_eq!(mesh.indices.len(), 12);
		assert_eq!(
			WaterRecipe::from_json(&serde_json::to_vec(&river).unwrap()).unwrap(),
			river
		);
	}

	#[test]
	fn concave_body_is_triangulated_with_zero_flow_for_both_windings() {
		let mut boundary = vec![[0., 0.], [5., 0.], [5., 2.], [2., 1.], [0., 2.]];
		for _ in 0..2 {
			let mesh = recipe(WaterShape::Body {
				boundary: boundary.clone(),
				elevation: 3.,
			})
			.geometry()
			.unwrap();
			assert!(
				mesh.vertices
					.iter()
					.all(|point| point.speed == 0. && point.position[1] == 3.)
			);
			assert_eq!(mesh.indices.len(), 9);
			let area = mesh
				.indices
				.chunks_exact(3)
				.map(|indices| {
					let point = |index: usize| {
						DVec2::from_array(boundary[indices[index] as usize].map(f64::from))
					};
					let twice_area = cross(point(0), point(1), point(2));
					assert!(twice_area < 0.0);
					-twice_area / 2.0
				})
				.sum::<f64>();
			assert_eq!(area, 7.5);
			boundary.reverse();
		}
	}

	#[test]
	fn invalid_shapes_fail_before_material_or_mesh_publication() {
		assert!(
			recipe(WaterShape::Body {
				boundary: vec![[0., 0.], [3., 3.], [0., 3.], [3., 0.]],
				elevation: 0.,
			})
			.geometry()
			.unwrap_err()
			.contains("intersects")
		);
		assert!(
			recipe(WaterShape::River {
				points: vec![
					RiverPoint {
						position: [0., 0., 0.],
						width: 1.,
						speed: 1.
					},
					RiverPoint {
						position: [0., 1., 0.],
						width: 1.,
						speed: 1.
					},
				]
			})
			.geometry()
			.unwrap_err()
			.contains("apart")
		);
	}

	#[test]
	fn too_many_points_are_rejected_while_decoding() {
		let recipe = recipe(WaterShape::Body {
			boundary: vec![[0.0, 0.0]; MAX_WATER_POINTS + 1],
			elevation: 1.0,
		});
		let encoded = serde_json::to_vec(&recipe).unwrap();
		assert!(
			WaterRecipe::from_json(&encoded)
				.unwrap_err()
				.contains("256 points")
		);
	}
}
