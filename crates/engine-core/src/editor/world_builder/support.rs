//! Scene floor extraction shared by the projection and routing passes.
use super::GenerationInput;
use crate::{
	collider::{ColliderData, StaticTriMeshData},
	scene_data::EntityData,
};
use glam::{Mat4, Vec2, Vec3, Vec3Swizzles};

pub(super) fn walkable_box(half: [f32; 3], world: Mat4) -> bool {
	let extent = Vec3::from(half)
		* Vec3::new(
			world.x_axis.truncate().length(),
			world.y_axis.truncate().length(),
			world.z_axis.truncate().length(),
		);
	let narrow = extent.x.min(extent.z);
	narrow >= 0.5
		&& extent.y <= narrow * 0.5
		&& world.y_axis.truncate().normalize_or_zero().y.abs() >= std::f32::consts::FRAC_1_SQRT_2
}

pub(super) fn box_top([x, y, z]: [f32; 3], offset: [f32; 3], world: Mat4) -> [[f32; 3]; 4] {
	let up = y * world.y_axis.y.signum();
	[[-x, up, -z], [-x, up, z], [x, up, z], [x, up, -z]]
		.map(|p| (Vec3::from(p) + Vec3::from(offset)).to_array())
}

fn normal([a, b, c]: [[f32; 3]; 3]) -> Vec3 {
	let normal = (Vec3::from(b) - Vec3::from(a))
		.cross(Vec3::from(c) - Vec3::from(a))
		.normalize_or_zero();
	normal * normal.y.signum()
}

pub(super) fn project(pt: Vec2, face: [[f32; 3]; 3]) -> Option<(f32, Vec3)> {
	let [a, b, c] = face.map(Vec3::from);
	let (ab, ac, delta) = ((b - a).xz(), (c - a).xz(), pt - a.xz());
	let det = ab.perp_dot(ac);
	let u = delta.perp_dot(ac) / det;
	let v = ab.perp_dot(delta) / det;
	(u >= -1e-6 && v >= -1e-6 && u + v <= 1. + 1e-6)
		.then(|| (a.y + (b.y - a.y) * u + (c.y - a.y) * v, normal(face)))
}

impl GenerationInput {
	/// Recognize supported static ground in the authored world. Return false
	/// for obstacles so the caller can reserve their footprint separately.
	pub fn add_floor(&mut self, e: &EntityData, world: Mat4) -> Result<bool, String> {
		if !e.active
			|| !e.collision_enabled
			|| e.character_controller.is_some()
			|| e.foliage_instance.is_some()
		{
			return Ok(false);
		}
		let Some(collider) = e.collider.as_ref() else {
			return Ok(false);
		};
		let interaction = collider.interaction();
		if interaction.sensor || interaction.layers == 0 || interaction.mask == 0 {
			return Ok(false);
		}
		let before = self.faces.len();
		let mut insert = |face: [[f32; 3]; 3]| -> Result<(), String> {
			let face = face.map(|point| world.transform_point3(point.into()).to_array());
			if normal(face).y + 1e-6
				>= StaticTriMeshData::MAX_WALKABLE_SLOPE_DEGREES
					.to_radians()
					.cos()
			{
				if self.faces.len() >= 180_000 {
					return Err("World preview exceeds 180,000 walkable triangles".into());
				}
				self.faces.push(face);
			}
			Ok(())
		};
		match collider {
			ColliderData::Box {
				half_extents,
				offset,
				..
			}
			| ColliderData::OrientedBox {
				half_extents,
				offset,
				..
			} if walkable_box(*half_extents, world) => {
				let [a, b, c, d] = box_top(*half_extents, *offset, world);
				insert([a, b, c])?;
				insert([a, c, d])?;
			}
			ColliderData::StaticTriMesh(mesh) => {
				mesh.validate()?;
				for f in mesh.indices.chunks_exact(3) {
					let tri = [f[0], f[1], f[2]].map(|index| {
						(Vec3::from(mesh.vertices[index as usize]) + Vec3::from(mesh.offset))
							.to_array()
					});
					insert(tri)?;
				}
			}
			_ => {}
		}
		Ok(self.faces.len() > before)
	}
}
