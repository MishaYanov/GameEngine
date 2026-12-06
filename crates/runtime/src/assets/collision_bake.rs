//! Build a local-space collider from a project mesh addressed by stable asset identity.

use super::{gltf_loader, project_assets};
use engine_core::{
	asset_registry::AssetRef,
	collider::{ColliderData, ConvexHullData, StaticTriMeshData},
};
use serde::Deserialize;
use std::{collections::HashMap, path::Path};

const MAX_BAKE_VERTICES: usize = StaticTriMeshData::MAX_VERTICES;
const MAX_BAKE_TRIANGLES: usize = StaticTriMeshData::MAX_TRIANGLES;

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CollisionBakeKind {
	ConvexHull,
	StaticTriMesh,
}

pub fn bake_mesh_collider(
	root: &Path,
	reference: &AssetRef,
	kind: CollisionBakeKind,
) -> Result<ColliderData, String> {
	let (resolved, expected_source) =
		project_assets::resolve_asset_with_model(root, reference, &mut None, |asset| {
			asset.map(|asset| asset.fingerprint.clone())
		})?;
	let path = project_assets::asset_path(root, &resolved.path, true)?;
	let resources =
		gltf_loader::load_resources_in_root(&path, root).map_err(|error| error.to_string())?;
	if expected_source.is_some_and(|expected| expected != resources.source_fingerprint) {
		return Err(
			"The source mesh changed on disk. Reimport the asset before baking its collider."
				.into(),
		);
	}
	let (document, buffers) = resources.geometry();
	let index = resolved.mesh_index.unwrap_or(0);
	gltf_loader::preflight_meshes(document, [index]).map_err(|error| error.to_string())?;
	let mesh = document
		.meshes()
		.nth(index)
		.ok_or("The collision source mesh is missing")?;
	let mut vertices = Vec::new();
	let mut lookup = HashMap::new();
	let mut indices = Vec::new();
	for primitive in mesh.primitives() {
		if primitive.mode() != gltf::mesh::Mode::Triangles
			|| primitive.morph_targets().len() != 0
			|| primitive.get(&gltf::Semantic::Joints(0)).is_some()
		{
			return Err(
				"Collision baking requires a static triangle mesh without joints or morph targets"
					.into(),
			);
		}
		gltf_loader::validate_collision_geometry_accessors(&primitive, buffers)
			.map_err(|error| error.to_string())?;
		let reader = primitive.reader(|buffer| {
			buffers
				.get(buffer.index())
				.map(|buffer| buffer.0.as_slice())
		});
		let positions = reader
			.read_positions()
			.ok_or("Collision mesh positions are unreadable")?;
		// The indexable reader avoids collecting attributes unused by this mesh.
		// Limit source work as well as the resulting welded collider.
		if positions.len() > MAX_BAKE_VERTICES * 4 {
			return Err("Collision bake input exceeds 16,384 positions in one primitive. Use a collision proxy mesh.".into());
		}
		let positions: Vec<_> = positions.collect();
		match reader.read_indices() {
			Some(source) => collect_triangles(
				source.into_u32(),
				&positions,
				&mut vertices,
				&mut lookup,
				&mut indices,
			)?,
			None if primitive.indices().is_none() => collect_triangles(
				0..positions.len() as u32,
				&positions,
				&mut vertices,
				&mut lookup,
				&mut indices,
			)?,
			None => return Err("Collision mesh indices are unreadable".into()),
		}
	}
	match kind {
		CollisionBakeKind::ConvexHull => Ok(ColliderData::ConvexHull(Box::new(
			ConvexHullData::new(vertices)?,
		))),
		CollisionBakeKind::StaticTriMesh => Ok(ColliderData::StaticTriMesh(Box::new(
			StaticTriMeshData::new(vertices, indices)?,
		))),
	}
}

fn collect_triangles(
	source: impl Iterator<Item = u32>,
	positions: &[[f32; 3]],
	vertices: &mut Vec<[f32; 3]>,
	lookup: &mut HashMap<[u32; 3], u32>,
	indices: &mut Vec<u32>,
) -> Result<(), String> {
	let start = indices.len();
	for index in source {
		if indices.len() == MAX_BAKE_TRIANGLES * 3 {
			return Err(
				"Collision bake exceeds 4,096 triangles. Use a collision proxy mesh.".into(),
			);
		}
		let position = *positions
			.get(index as usize)
			.ok_or("Collision triangle index is out of bounds")?;
		if !position.iter().all(|coordinate| coordinate.is_finite()) {
			return Err("Collision mesh contains a non-finite coordinate".into());
		}
		let key = position.map(|coordinate| {
			if coordinate == 0.0 {
				0
			} else {
				coordinate.to_bits()
			}
		});
		let index = match lookup.entry(key) {
			std::collections::hash_map::Entry::Occupied(entry) => *entry.get(),
			std::collections::hash_map::Entry::Vacant(entry) => {
				if vertices.len() == MAX_BAKE_VERTICES {
					return Err(
						"Collision bake exceeds 4,096 welded vertices. Use a collision proxy mesh."
							.into(),
					);
				}
				let index = vertices.len() as u32;
				vertices.push(position);
				*entry.insert(index)
			}
		};
		indices.push(index);
	}
	if (indices.len() - start) % 3 != 0 {
		return Err("Collision mesh contains an incomplete triangle".into());
	}
	Ok(())
}

#[cfg(test)]
mod tests {
	use super::*;
	use serde_json::json;
	use std::fs;

	#[test]
	fn bakes_authored_gltf_positions_in_local_space_for_both_collider_types() {
		let root = Path::new(env!("CARGO_MANIFEST_DIR"))
			.join("../../target")
			.join(format!("qa-collider-bake-{}", std::process::id()));
		fs::create_dir(&root).unwrap();
		struct Cleanup(std::path::PathBuf);
		impl Drop for Cleanup {
			fn drop(&mut self) {
				let _ = fs::remove_file(self.0.join("proxy.gltf"));
				let _ = fs::remove_file(self.0.join("proxy.bin"));
				let _ = fs::remove_dir(&self.0);
			}
		}
		let _cleanup = Cleanup(root.clone());
		let positions: [[f32; 3]; 4] = [
			[1.0, 0.0, 0.0],
			[3.0, 0.0, 0.0],
			[1.0, 2.0, 0.0],
			[1.0, 0.0, 2.0],
		];
		let indices: [u16; 12] = [0, 2, 1, 0, 1, 3, 1, 2, 3, 0, 3, 2];
		let data: Vec<u8> = positions
			.into_iter()
			.flatten()
			.flat_map(f32::to_le_bytes)
			.chain(indices.into_iter().flat_map(u16::to_le_bytes))
			.collect();
		fs::write(root.join("proxy.bin"), data).unwrap();
		let source = json!({
			"asset":{"version":"2.0"}, "buffers":[{"uri":"proxy.bin","byteLength":72}],
			"bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":48},{"buffer":0,"byteOffset":48,"byteLength":24}],
			"accessors":[{"bufferView":0,"componentType":5126,"count":4,"type":"VEC3","min":[1,0,0],"max":[3,2,2]},
						 {"bufferView":1,"componentType":5123,"count":12,"type":"SCALAR"}],
			"meshes":[{"primitives":[{"attributes":{"POSITION":0},"indices":1}]}],
			"nodes":[{"mesh":0,"translation":[123,0,0]}],"scenes":[{"nodes":[0]}],"scene":0
		});
		fs::write(root.join("proxy.gltf"), source.to_string()).unwrap();
		let reference = AssetRef::new("proxy.gltf", Some(0)).unwrap();
		let ColliderData::ConvexHull(hull) =
			bake_mesh_collider(&root, &reference, CollisionBakeKind::ConvexHull).unwrap()
		else {
			panic!("Expected hull")
		};
		let ColliderData::StaticTriMesh(mesh) =
			bake_mesh_collider(&root, &reference, CollisionBakeKind::StaticTriMesh).unwrap()
		else {
			panic!("Expected static mesh")
		};
		assert_eq!(hull.vertices.len(), 4);
		assert_eq!(hull.local_bounds().unwrap(), mesh.local_bounds().unwrap());
		assert_eq!(mesh.local_bounds().unwrap().min(), [1.0, 0.0, 0.0]);
		assert_eq!(mesh.indices.len(), 12);
	}
}
