//! Upload and reuse GPU models derived from immutable terrain and water recipes.

use super::*;
use crate::{Bounds3, assets::TerrainRenderData};
use engine_core::water::{WaterGeometry, WaterRecipe};
use glam::Vec3;

impl AssetManager {
	pub(crate) fn load_terrain_model(
		&mut self,
		renderer: &WindowRenderer,
		key: String,
		build: impl FnOnce() -> Result<TerrainRenderData, String>,
	) -> Result<Arc<Model>, String> {
		if let Some(model) = self.surface_models.get(&key).and_then(Weak::upgrade) {
			return Ok(model);
		}

		let data = build()?;
		self.install_surface(renderer, key, &data.mesh, &data.material, data.bounds, None)
	}

	pub(crate) fn load_water_model(
		&mut self,
		renderer: &WindowRenderer,
		key: String,
		recipe: &WaterRecipe,
		geometry: &WaterGeometry,
		pattern: Option<ImageAsset>,
	) -> Result<Arc<Model>, String> {
		if let Some(model) = self.surface_models.get(&key).and_then(Weak::upgrade) {
			return Ok(model);
		}
		let mut normals = vec![Vec3::ZERO; geometry.vertices.len()];
		for triangle in geometry.indices.as_chunks::<3>().0 {
			let [a, b, c] =
				triangle.map(|index| Vec3::from_array(geometry.vertices[index as usize].position));
			let normal = (b - a).cross(c - a);
			for &index in triangle {
				normals[index as usize] += normal;
			}
		}
		let vertices = geometry
			.vertices
			.iter()
			.zip(normals)
			.map(|(vertex, normal)| {
				let normal = normal.try_normalize().unwrap_or(Vec3::Y).to_array();
				Vertex::water(vertex.position, vertex.flow_uv, vertex.speed, normal)
			})
			.collect();
		let mesh = MeshData::new(vertices, geometry.indices.clone());
		let [red, green, blue] = recipe.color_linear;
		let material = MaterialData {
			base_color_image: pattern,
			base_color_factor: [red, green, blue, recipe.opacity],
			double_sided: true,
		};
		let center = (Vec3::from_array(geometry.bounds.min())
			+ Vec3::from_array(geometry.bounds.max()))
			* 0.5;
		let flowing =
			recipe.opacity > 0.0 && geometry.vertices.iter().any(|vertex| vertex.speed > 0.0);
		self.install_surface(
			renderer,
			key,
			&mesh,
			&material,
			geometry.bounds,
			Some((center.to_array(), flowing)),
		)
	}

	fn install_surface(
		&mut self,
		renderer: &WindowRenderer,
		key: String,
		mesh: &MeshData,
		material: &MaterialData,
		bounds: Bounds3,
		water: Option<([f32; 3], bool)>,
	) -> Result<Arc<Model>, String> {
		let image_id = material
			.base_color_image
			.as_ref()
			.map(|image| format!("surface-albedo:{}", image.content_digest()));
		let mesh = self
			.load_mesh(renderer, &key, mesh)
			.map_err(|error| error.to_string())?;
		let material = self
			.load_material(renderer, image_id.as_deref().unwrap_or(""), material)
			.map_err(|error| error.to_string())?;
		let (material, flowing) = match water {
			Some((center, flowing)) => (material.with_water_surface(center), flowing),
			None => (material, false),
		};
		let model = Arc::new(
			Model::with_bounds(vec![ModelPart::new(mesh, material)], Some(bounds))
				.with_flowing_water(flowing),
		);
		self.surface_models
			.retain(|_, model| model.strong_count() != 0);
		self.surface_models.insert(key, Arc::downgrade(&model));
		Ok(model)
	}
}
