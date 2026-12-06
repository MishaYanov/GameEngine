//! An editor ray query backed by the collision heightfield's exact triangles.

use glam::{Mat4, Vec3};

use super::TerrainTile;
use crate::{Bounds3, collision::TerrainSurface};

pub struct TerrainPickSurface {
	bounds: Bounds3,
	surface: TerrainSurface,
}

impl TerrainPickSurface {
	pub fn new(tile: &TerrainTile, position: [f32; 3]) -> Result<Self, String> {
		let field = tile.heightfield(45.0, Default::default())?;
		let transform = Mat4::from_translation(Vec3::from_array(position));
		Ok(Self {
			bounds: field.local_bounds()?.transformed(transform)?,
			surface: TerrainSurface::new(&field, transform)?,
		})
	}

	/// Returns a distance along a unit ray and the outward surface normal.
	pub fn ray(&self, origin: Vec3, direction: Vec3, distance: f32) -> Option<(f32, Vec3)> {
		if !origin.is_finite()
			|| !direction.is_finite()
			|| !distance.is_finite()
			|| distance <= 0.0
			|| self
				.bounds
				.ray_distance(origin, direction, distance)
				.is_none()
		{
			return None;
		}
		let delta = direction.as_dvec3() * f64::from(distance);
		self.surface
			.sweep(origin.as_dvec3(), delta, 0.0)
			.map(|(fraction, normal)| ((fraction * f64::from(distance)) as f32, -normal))
	}
}
