//! Portable static layouts carry geometry and local parent indices only.
//! No executable component or scene-specific binding can be imported through this path.
use super::*;
use crate::{
	asset_catalog::MeshSubassetId,
	components::NO_MESH_PATH,
	scene_data::{MaterialOverrideData, TransformData, validate_model_path},
};
use glam::Mat4;

const MAX_OBJECTS: usize = 4096;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapturedObject {
	pub name: String,
	pub model_path: String,
	pub asset_id: Option<AssetId>,
	pub mesh_index: Option<usize>,
	pub mesh_id: Option<MeshSubassetId>,
	pub parent: Option<usize>,
	pub transform: TransformData,
	pub material: Option<MaterialOverrideData>,
	pub collider: Option<ColliderData>,
	pub renderable: bool,
	pub active: bool,
	pub collision_enabled: bool,
}

impl EditorSession {
	pub fn capture_game_builder_layout(&self) -> Result<Vec<CapturedObject>, String> {
		self.require_edit()?;
		self.require_no_transaction()?;
		let selected = operations::selected_layout(&self.data, &self.selection)?;
		if selected.len() > MAX_OBJECTS {
			return Err("Capture at most 4096 objects at once".into());
		}
		let world = self.data.world_matrices()?;
		let lookup: HashMap<_, _> = selected
			.iter()
			.enumerate()
			.map(|(slot, i)| (&self.data.entities[*i].key, slot))
			.collect();
		let first = selected
			.iter()
			.find(|&&i| {
				self.data.entities[i]
					.parent
					.as_ref()
					.is_none_or(|parent| !lookup.contains_key(parent))
			})
			.ok_or("Select a root for capture")?;
		let offset = Mat4::from_translation(-world[*first].w_axis.truncate());
		let mut objects = Vec::with_capacity(selected.len());
		for i in selected {
			let entity = &self.data.entities[i];
			if !static_layout_part(entity) {
				return Err(format!(
					"{} contains gameplay or linked data. Capture independent static geometry and use setup steps for gameplay",
					entity.name
				));
			}
			let parent = entity
				.parent
				.as_ref()
				.and_then(|key| lookup.get(key).copied());
			let transform = if parent.is_some() {
				entity.transform.clone()
			} else {
				TransformData::from_matrix(offset * world[i])?
			};
			objects.push(CapturedObject {
				name: entity.name.clone(),
				model_path: entity.model_path.clone(),
				asset_id: entity.asset_id.clone(),
				mesh_index: entity.mesh_index,
				mesh_id: entity.mesh_id.clone(),
				parent,
				transform,
				material: entity.material.clone(),
				collider: entity.collider.clone(),
				renderable: entity.renderable,
				active: entity.active,
				collision_enabled: entity.collision_enabled,
			});
		}
		validate_objects(&objects)?;
		Ok(objects)
	}
}

pub(super) fn static_layout_part(entity: &EntityData) -> bool {
	entity.linked_prefab.is_none()
		&& entity.biome_provenance.is_none()
		&& entity.foliage_instance.is_none()
		&& entity.component_records().len()
			== usize::from(entity.has_mesh_component()) + usize::from(entity.collider.is_some())
}

pub(super) fn validate_objects(objects: &[CapturedObject]) -> Result<(), String> {
	if objects.len() > MAX_OBJECTS {
		return Err("A captured layout supports at most 4096 objects".into());
	}
	let mut visited = vec![0; objects.len()];
	for (i, object) in objects.iter().enumerate() {
		validate_model_path(&object.model_path)?;
		if object.name.trim().is_empty()
			|| object.name.len() > 1024
			|| object.name.chars().any(char::is_control)
			|| !object.transform.matrix().is_finite()
			|| object.mesh_index.is_some_and(|i| i > 1_000_000)
		{
			return Err("Invalid captured object name, transform or mesh index".into());
		}
		if object.model_path == NO_MESH_PATH
			&& (object.renderable
				|| object.asset_id.is_some()
				|| object.mesh_id.is_some()
				|| object.mesh_index.is_some())
		{
			return Err("A layout group cannot reference mesh assets".into());
		}
		if object.model_path == BUILDER_CUBE_PATH && object.mesh_index.is_some_and(|i| i != 0) {
			return Err("The built-in cube contains only mesh 0".into());
		}
		if let Some(material) = &object.material {
			material.validate()?;
			if material
				.pbr
				.as_ref()
				.is_some_and(|p| p.weathering.is_some())
			{
				return Err(
					"Remove project-specific weathering masks before capturing geometry".into(),
				);
			}
		}
		if let Some(collider) = &object.collider {
			collider.validate()?;
		}
		if visited[i] != 0 {
			continue;
		}
		let mut current = Some(i);
		while let Some(index) = current {
			let entry = visited
				.get_mut(index)
				.ok_or("Layout refers to an unknown parent")?;
			if *entry == i + 1 {
				return Err("Layout has a parent cycle".into());
			}
			if *entry != 0 {
				break;
			}
			*entry = i + 1;
			current = objects[index].parent;
		}
	}
	Ok(())
}

impl CapturedObject {
	pub(super) fn instantiate(
		&self,
		index: usize,
		keys: &[EntityKey],
		root: &EntityKey,
		cube: Option<&AssetId>,
	) -> EntityData {
		let parent = self.parent.map_or(root, |slot| &keys[slot]);
		let built_in = self.model_path == BUILDER_CUBE_PATH;
		let mut entity = EntityData::new(
			keys[index].clone(),
			self.name.clone(),
			self.model_path.clone(),
		)
		.with_parent(Some(parent.clone()))
		.with_asset_id(if built_in {
			cube.cloned()
		} else {
			self.asset_id.clone()
		})
		.with_mesh_index(self.mesh_index)
		.with_mesh_id(if built_in { None } else { self.mesh_id.clone() })
		.with_renderable(self.renderable)
		.with_transform(self.transform.clone())
		.with_material(self.material.clone())
		.with_collider(self.collider.clone());
		entity.collision_enabled = self.collision_enabled;
		entity.active = self.active;
		entity
	}
}
