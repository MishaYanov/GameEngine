use super::{
	MAX_POSITION, RigidBodyKind, RigidBodyPose, RigidBodySettings, Vector, checked_range,
	checked_vector, encode_interaction,
};
use crate::collider::ColliderInteraction;
use rapier3d::prelude::{
	ActiveHooks, Collider, ColliderBuilder, Group, InteractionGroups, InteractionTestMode,
};
use serde::{Deserialize, Serialize};

const MAX_BODY_SHAPES: usize = 64;
const MAX_WORLD_SHAPES: usize = 8_192;
const MAX_HULL_VERTICES: usize = 128;
const MAX_MESH_VERTICES: usize = 32_768;
const MAX_MESH_TRIANGLES: usize = 32_768;
const MAX_WORLD_VERTICES: usize = 262_144;
const MAX_WORLD_TRIANGLES: usize = 262_144;
const MIN_DIMENSION: f32 = 0.001;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RigidShape {
	#[serde(default)]
	pub pose: RigidBodyPose,
	#[serde(default)]
	pub interaction: ColliderInteraction,
	pub geometry: RigidGeometry,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RigidGeometry {
	Box {
		half_extents: [f32; 3],
	},
	Sphere {
		radius: f32,
	},
	CapsuleY {
		half_height: f32,
		radius: f32,
	},
	ConvexHull {
		vertices: Vec<[f32; 3]>,
	},
	/// Concave collision for immovable scenery.
	StaticTriMesh {
		vertices: Vec<[f32; 3]>,
		triangles: Vec<[u32; 3]>,
	},
}

#[derive(Clone, Copy, Default)]
pub(super) struct ShapeBudget {
	shapes: usize,
	vertices: usize,
	triangles: usize,
}

impl ShapeBudget {
	pub(super) fn for_body(shapes: &[RigidShape]) -> Result<Self, String> {
		if shapes.len() > MAX_BODY_SHAPES {
			return Err(format!(
				"A rigid body supports up to {MAX_BODY_SHAPES} shapes"
			));
		}
		let mut budget = Self {
			shapes: shapes.len(),
			..Self::default()
		};
		for shape in shapes {
			match &shape.geometry {
				RigidGeometry::ConvexHull { vertices } => {
					if !(4..=MAX_HULL_VERTICES).contains(&vertices.len()) {
						return Err(format!(
							"A convex hull requires 4 to {MAX_HULL_VERTICES} vertices"
						));
					}
					budget.vertices += vertices.len();
				}
				RigidGeometry::StaticTriMesh {
					vertices,
					triangles,
				} => {
					if !(3..=MAX_MESH_VERTICES).contains(&vertices.len())
						|| !(1..=MAX_MESH_TRIANGLES).contains(&triangles.len())
					{
						return Err(format!(
							"A static mesh requires 3 to {MAX_MESH_VERTICES} vertices and 1 to {MAX_MESH_TRIANGLES} triangles"
						));
					}
					budget.vertices += vertices.len();
					budget.triangles += triangles.len();
				}
				_ => {}
			}
		}
		Ok(budget)
	}

	pub(super) fn check_room(self, extra: Self) -> Result<(), String> {
		if self.shapes + extra.shapes > MAX_WORLD_SHAPES
			|| self.vertices + extra.vertices > MAX_WORLD_VERTICES
			|| self.triangles + extra.triangles > MAX_WORLD_TRIANGLES
		{
			return Err(format!(
				"Rigid collision scene budget is {MAX_WORLD_SHAPES} shapes, {MAX_WORLD_VERTICES} vertices and {MAX_WORLD_TRIANGLES} triangles"
			));
		}
		Ok(())
	}

	pub(super) fn add(&mut self, other: Self) {
		self.shapes += other.shapes;
		self.vertices += other.vertices;
		self.triangles += other.triangles;
	}

	pub(super) fn remove(&mut self, other: Self) {
		self.shapes -= other.shapes;
		self.vertices -= other.vertices;
		self.triangles -= other.triangles;
	}
}

impl RigidGeometry {
	fn into_builder(self, body_type: RigidBodyKind) -> Result<ColliderBuilder, String> {
		Ok(match self {
			Self::Box { half_extents } => {
				let [x, y, z] = half_extents;
				for extent in half_extents {
					checked_range("box half extent", extent, MIN_DIMENSION, MAX_POSITION)?;
				}
				ColliderBuilder::cuboid(x, y, z)
			}
			Self::Sphere { radius } => {
				checked_range("sphere radius", radius, MIN_DIMENSION, MAX_POSITION)?;
				ColliderBuilder::ball(radius)
			}
			Self::CapsuleY {
				half_height,
				radius,
			} => {
				checked_range(
					"capsule half height",
					half_height,
					MIN_DIMENSION,
					MAX_POSITION,
				)?;
				checked_range("capsule radius", radius, MIN_DIMENSION, MAX_POSITION)?;
				ColliderBuilder::capsule_y(half_height, radius)
			}
			Self::ConvexHull { vertices } => {
				let vertices = checked_vertices(vertices)?;
				ColliderBuilder::convex_hull(&vertices)
					.ok_or("A convex collider requires nondegenerate 3D vertices")?
			}
			Self::StaticTriMesh {
				vertices,
				triangles,
			} => {
				if body_type != RigidBodyKind::Fixed {
					return Err("Concave triangle meshes require a fixed rigid body".into());
				}
				let vertices = checked_vertices(vertices)?;
				validate_triangles(&vertices, &triangles)?;
				ColliderBuilder::trimesh(vertices, triangles)
					.map_err(|error| format!("Invalid rigid triangle mesh: {error}"))?
			}
		})
	}
}

pub(super) fn build_shapes(
	shapes: Vec<RigidShape>,
	settings: RigidBodySettings,
	use_project_filter: bool,
) -> Result<Vec<Collider>, String> {
	let colliders = shapes
		.into_iter()
		.map(|shape| {
			let pose = shape.pose.checked()?;
			let builder = shape.geometry.into_builder(settings.body_type)?;
			let volume =
				if settings.body_type == RigidBodyKind::Dynamic && !shape.interaction.sensor {
					builder.shape.mass_properties(1.0).mass()
				} else {
					0.0
				};
			let interaction = shape.interaction;
			let groups = InteractionGroups::new(
				Group::from_bits_retain(interaction.layers),
				Group::from_bits_retain(interaction.mask),
				InteractionTestMode::And,
			);
			let mut builder = builder
				.position(pose)
				.friction(settings.friction)
				.restitution(settings.restitution)
				.sensor(interaction.sensor)
				.collision_groups(groups);
			if use_project_filter {
				builder = builder
					.active_hooks(
						ActiveHooks::FILTER_CONTACT_PAIRS | ActiveHooks::FILTER_INTERSECTION_PAIR,
					)
					.user_data(encode_interaction(interaction));
			}
			Ok((builder, volume))
		})
		.collect::<Result<Vec<_>, String>>()?;
	let volume: f32 = colliders.iter().map(|(_, volume)| volume).sum();
	if settings.body_type == RigidBodyKind::Dynamic && (!volume.is_finite() || volume <= 0.0) {
		return Err("Dynamic bodies require at least one solid shape with usable volume".into());
	}
	Ok(colliders
		.into_iter()
		.map(|(collider, shape_volume)| {
			let mass = if shape_volume > 0.0 {
				settings.mass * (shape_volume / volume)
			} else {
				0.0
			};
			collider.mass(mass).build()
		})
		.collect())
}

fn checked_vertices(vertices: Vec<[f32; 3]>) -> Result<Vec<Vector>, String> {
	vertices
		.into_iter()
		.map(|point| checked_vector("collider vertex", point, MAX_POSITION))
		.collect()
}

fn validate_triangles(vertices: &[Vector], triangles: &[[u32; 3]]) -> Result<(), String> {
	for &[first, second, third] in triangles {
		let [Some(a), Some(b), Some(c)] =
			[first, second, third].map(|index| vertices.get(index as usize))
		else {
			return Err("A static collision triangle references a missing vertex".into());
		};
		if (*b - *a).cross(*c - *a).length_squared() <= 1.0e-16 {
			return Err("A static collision triangle has no usable area".into());
		}
	}
	Ok(())
}
