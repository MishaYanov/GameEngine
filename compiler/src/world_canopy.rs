//! Compile one cell's painted foliage into a content-addressed distant canopy.
use engine_core::{
	EntityKey, SceneData, asset_catalog::AssetCatalog, project::WorldCanopySource,
	scene_catalog::SceneId,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::HashMap;

const GENERATOR_VERSION: u32 = 1;
const TRIANGLES: [u16; 24] = [
	0, 4, 2, 4, 1, 2, 1, 5, 2, 5, 0, 2, 4, 0, 3, 1, 4, 3, 5, 1, 3, 0, 5, 3,
];

pub struct CapturedCanopy {
	pub source: WorldCanopySource,
	placements: Vec<Placement>,
}

struct Placement {
	key: EntityKey,
	center: [f32; 3],
	size: [f32; 3],
	hash: [u8; 32],
}

impl CapturedCanopy {
	pub fn capture(
		scene: &SceneId,
		document: &SceneData,
		catalog: &AssetCatalog,
	) -> Result<Self, String> {
		let mut placements = Vec::new();
		let parents: HashMap<_, _> = document
			.entities
			.iter()
			.map(|item| (&item.key, item))
			.collect();
		for (item, matrix) in document.entities.iter().zip(document.world_matrices()?) {
			if !item.renderable
				|| item.foliage_instance.is_none()
				|| !item.has_mesh_component()
				|| !std::iter::successors(Some(item), |item| {
				item.parent
					.as_ref()
					.and_then(|key| parents.get(key).copied())
			})
				.all(|item| item.active)
			{
				continue;
			}
			let mut hash = Sha256::new();
			field(&mut hash, item.key.as_str());
			field(&mut hash, &item.model_path);
			hash.update((item.mesh_index.unwrap_or(0) as u64).to_le_bytes());
			if let Some(mesh) = &item.mesh_id {
				field(&mut hash, mesh.as_str());
			}
			if let Some(id) = &item.asset_id {
				field(&mut hash, id.as_str());
			}
			if let Some(model) = item
				.asset_id
				.as_ref()
				.and_then(|id| catalog.by_id(id))
				.or_else(|| catalog.by_path(&item.model_path))
			{
				field(&mut hash, &model.fingerprint);
				hash.update(model.revision.to_le_bytes());
			}
			for scalar in matrix.to_cols_array() {
				hash.update(scalar.to_le_bytes());
			}
			let size = [
				matrix.x_axis.length(),
				matrix.y_axis.length(),
				matrix.z_axis.length(),
			]
				.map(|scale| scale.clamp(0.05, 50.));
			let center = matrix.w_axis.truncate().to_array();
			placements.push(Placement {
				key: item.key.clone(),
				center,
				size,
				hash: hash.finalize().into(),
			});
		}
		if placements.len() > 4096 {
			return Err("A canopy represents up to 4,096 painted foliage placements".into());
		}
		placements.sort_by(|a, b| a.key.as_str().cmp(b.key.as_str()));
		let mut hash = Sha256::new();
		field(&mut hash, scene.as_str());
		hash.update(GENERATOR_VERSION.to_le_bytes());
		for placement in &placements {
			hash.update(placement.hash);
		}
		Ok(Self {
			source: WorldCanopySource {
				scene: scene.clone(),
				source_sha256: format!("{:x}", hash.finalize()),
				generator_version: GENERATOR_VERSION,
			},
			placements,
		})
	}

	pub fn placement_count(&self) -> usize {
		self.placements.len()
	}

	/// Generate a single untextured mesh using six vertices per tree.
	pub fn glb(&self) -> Result<Option<Vec<u8>>, String> {
		if self.placements.is_empty() {
			return Ok(None);
		}
		let vertices = self.placements.len() * 6;
		let position_bytes = vertices * 12;
		let indices = self.placements.len() * TRIANGLES.len();
		let total_binary = position_bytes + indices * 2;
		let mut binary = Vec::with_capacity(total_binary);
		let mut min = [f32::INFINITY; 3];
		let mut max = [f32::NEG_INFINITY; 3];
		for tree in &self.placements {
			let [x, y, z] = tree.center;
			let [wide, tall, deep] = tree.size;
			let middle = y + 2.8 * tall;
			for position in [
				[x - 1.2 * wide, middle, z],
				[x + 1.2 * wide, middle, z],
				[x, y + 4.2 * tall, z],
				[x, y + 1.2 * tall, z],
				[x, middle, z - 1.2 * deep],
				[x, middle, z + 1.2 * deep],
			] {
				for (index, value) in position.into_iter().enumerate() {
					min[index] = min[index].min(value);
					max[index] = max[index].max(value);
					binary.extend(value.to_le_bytes());
				}
			}
		}
		for index in 0..self.placements.len() {
			let offset = u16::try_from(index * 6).map_err(|_| "Canopy index limit exceeded")?;
			for index in TRIANGLES {
				binary.extend((offset + index).to_le_bytes());
			}
		}
		let mut json = serde_json::to_vec(&json!({
			"asset": {"version": "2.0", "generator": "Game Engine 2 World Canopy"},
			"scene": 0, "scenes": [{"nodes": [0]}], "nodes": [{"mesh": 0}],
			"buffers": [{"byteLength": total_binary}],
			"bufferViews": [
				{"buffer": 0, "byteLength": position_bytes, "target": 34962},
				{"buffer": 0, "byteOffset": position_bytes, "byteLength": total_binary - position_bytes, "target": 34963}
			],
			"accessors": [
				{"bufferView": 0, "componentType": 5126, "count": vertices, "type": "VEC3", "min": min, "max": max},
				{"bufferView": 1, "componentType": 5123, "count": indices, "type": "SCALAR"}
			],
			"materials": [{"name": "Canopy", "doubleSided": true, "pbrMetallicRoughness": {
				"baseColorFactor": [0.075, 0.16, 0.062, 1.0], "metallicFactor": 0.0, "roughnessFactor": 1.0
			}}],
			"meshes": [{"name": "Distant canopy", "primitives": [
				{"attributes": {"POSITION": 0}, "indices": 1, "material": 0}
			]}],
			"extras": {"world_canopy": self.source}
		})).map_err(|error| error.to_string())?;
		json.resize(json.len().next_multiple_of(4), b' ');
		let size = 28 + json.len() + binary.len();
		let mut glb = Vec::with_capacity(size);
		glb.extend(b"glTF");
		glb.extend(2_u32.to_le_bytes());
		glb.extend((size as u32).to_le_bytes());
		glb.extend((json.len() as u32).to_le_bytes());
		glb.extend(b"JSON");
		glb.extend(json);
		glb.extend((binary.len() as u32).to_le_bytes());
		glb.extend(b"BIN\0");
		glb.extend(binary);
		Ok(Some(glb))
	}
}

fn field(hash: &mut Sha256, value: &str) {
	hash.update((value.len() as u64).to_le_bytes());
	hash.update(value.as_bytes());
}

#[cfg(test)]
mod tests {
	use super::*;
	use engine_core::{
		project::{RegionBounds, WorldGridCell},
		scene_data::{EntityData, FoliageInstance},
	};

	#[test]
	fn canopy_uses_stable_placement_order_and_only_the_edited_cell_becomes_stale() {
		let document = |name| {
			let cell = WorldGridCell {
				scene_id: SceneId::new(name).unwrap(),
				asset_path: "scene.json".into(),
				bounds: RegionBounds {
					min: [0.; 3],
					max: [40.; 3],
				},
			};
			let mut data = cell.blank_scene().unwrap();
			for key in ["oak-a", "oak-b"] {
				let mut tree =
					EntityData::new(EntityKey::new(key).unwrap(), "Oak", "models/oak.glb");
				tree.foliage_instance = Some(FoliageInstance { seed: 9 });
				data.entities.push(tree);
			}
			(cell.scene_id, data)
		};
		let (west_id, mut west) = document("west");
		let (east_id, east) = document("east");
		let catalog = AssetCatalog::default();
		let before = CapturedCanopy::capture(&west_id, &west, &catalog).unwrap();
		let east_before = CapturedCanopy::capture(&east_id, &east, &catalog).unwrap();
		assert_eq!(before.placement_count(), 2);
		let bytes = before.glb().unwrap().unwrap();
		let mesh = gltf::Gltf::from_slice(&bytes).unwrap();
		assert_eq!(
			mesh.meshes()
				.next()
				.unwrap()
				.primitives()
				.next()
				.unwrap()
				.indices()
				.unwrap()
				.count(),
			48
		);

		west.entities.swap(1, 2);
		let reordered = CapturedCanopy::capture(&west_id, &west, &catalog).unwrap();
		assert_eq!(before.source.status_against(&reordered.source), "current");
		assert_eq!(reordered.glb().unwrap().unwrap(), bytes);
		west.entities.pop();
		let after = CapturedCanopy::capture(&west_id, &west, &catalog).unwrap();
		assert_eq!(before.source.status_against(&after.source), "stale");
		assert_eq!(after.placement_count(), 1);
		assert_eq!(
			east_before.source.status_against(
				&CapturedCanopy::capture(&east_id, &east, &catalog)
					.unwrap()
					.source
			),
			"current"
		);
		west.entities.pop();
		assert!(
			CapturedCanopy::capture(&west_id, &west, &catalog)
				.unwrap()
				.glb()
				.unwrap()
				.is_none()
		);
	}
}
