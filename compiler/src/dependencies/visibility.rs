//! Resolve all stable mesh visibility dependencies before export.

use std::{
	collections::{HashMap, HashSet},
	path::Path,
};

use engine_core::{
	asset_catalog::AssetKind,
	visibility::{LodMesh, VisibilitySettings},
};

use super::Closure;

impl Closure<'_> {
	pub(super) fn record_visibility(
		&mut self,
		settings: &VisibilitySettings,
	) -> Result<(), String> {
		let occluders: HashSet<_> = settings.occluders.iter().collect();
		let mut inspected = HashMap::new();
		let mut inspect = |mesh: &LodMesh| -> Result<usize, String> {
			if let Some(evidence) = inspected.get(mesh) {
				return Ok(*evidence);
			}
			let evidence = self.record_visibility_mesh(mesh, occluders.contains(mesh))?;
			inspected.insert(mesh.clone(), evidence);
			Ok(evidence)
		};
		for chain in &settings.mesh_lods {
			let mut previous = inspect(&chain.base)?;
			for variant in &chain.variants {
				let next = inspect(&variant.source)?;
				if next >= previous {
					return Err(
						"Each mesh LOD must have fewer triangles than the previous level".into(),
					);
				}
				previous = next;
			}
		}
		for occluder in &settings.occluders {
			inspect(occluder)?;
		}
		Ok(())
	}

	fn record_visibility_mesh(
		&mut self,
		source: &LodMesh,
		occluder: bool,
	) -> Result<usize, String> {
		let asset = self
			.catalog
			.by_id(&source.model)
			.filter(|asset| asset.kind == AssetKind::Model)
			.ok_or_else(|| format!("Visibility model {} is unavailable", source.model.as_str()))?;
		let mesh = asset.mesh_by_id(&source.mesh).ok_or_else(|| {
			format!(
				"Visibility mesh {} is missing from {}",
				source.mesh.as_str(),
				asset.path
			)
		})?;
		let index = mesh.index;
		let relative = asset.path.clone();
		self.record_expected(&source.model, AssetKind::Model)?;
		let bytes = self.file(Path::new(&relative))?;
		if occluder {
			return bridge::visibility_asset::decode_opaque_mesh(&bytes, index)
				.map(|parts| parts.iter().map(|part| part.indices.len() / 3).sum())
				.map_err(|error| format!("Invalid occlusion mesh {index} in {relative}: {error}"));
		}
		let document = bridge::gltf_document::parse(&bytes)
			.map_err(|error| format!("Invalid visibility model {relative}: {error}"))?;
		let mesh = document
			.meshes()
			.nth(index)
			.filter(|_| document.skins().len() == 0)
			.ok_or_else(|| format!("Visibility mesh {index} in {relative} must be static"))?;
		let mut triangle_count = 0usize;
		for primitive in mesh.primitives() {
			if primitive.mode() != gltf::mesh::Mode::Triangles
				|| primitive.morph_targets().len() != 0
			{
				return Err(format!(
					"Visibility mesh {index} in {relative} requires static triangles"
				));
			}
			let count = primitive
				.indices()
				.or_else(|| primitive.get(&gltf::Semantic::Positions))
				.map(|accessor| accessor.count())
				.filter(|count| *count > 0 && count % 3 == 0)
				.ok_or("Visibility geometry requires complete triangles")?;
			triangle_count = triangle_count
				.checked_add(count / 3)
				.ok_or("Visibility triangle count overflow")?;
		}
		if triangle_count == 0 {
			return Err("Visibility mesh must contain triangles".into());
		}
		Ok(triangle_count)
	}
}
