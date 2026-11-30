//! Publish a validated canopy in the persistent world through ordinary Undo and Save.
use super::EditorSession;
use crate::{
	EntityKey,
	asset_catalog::{AssetKind, PersistentAsset},
	project::{WorldCanopySource, WorldLod},
	scene_catalog::SceneId,
	scene_data::EntityData,
};

impl EditorSession {
	pub fn check_canopy_scope(
		&self,
		expected_revision: u64,
		world: &SceneId,
		cell: &SceneId,
	) -> Result<(), String> {
		self.require_edit()?;
		self.require_no_transaction()?;
		if self.revision() != expected_revision {
			return Err("The world changed while preparing its canopy".into());
		}
		if self.active_scene_id() != world {
			return Err("Open the persistent world before rebuilding its canopy".into());
		}
		if !self
			.project
			.regions_for(world)
			.any(|region| &region.scene == cell)
		{
			return Err("Choose a cell from the open streamed world".into());
		}
		Ok(())
	}

	pub(crate) fn apply_world_canopy(
		&mut self,
		expected_revision: u64,
		world: &SceneId,
		source: WorldCanopySource,
		asset: Option<&PersistentAsset>,
	) -> Result<(), String> {
		self.check_canopy_scope(expected_revision, world, &source.scene)?;
		source.validate()?;
		let region = self
			.project
			.regions_for(world)
			.find(|region| region.scene == source.scene)
			.ok_or("The canopy's cell is no longer registered")?;
		let anchor =
			std::array::from_fn(|axis| region.bounds.min[axis].midpoint(region.bounds.max[axis]));
		let distance = region.release_distance;
		let mut project = (*self.project).clone();
		let mut data = (*self.data).clone();
		let mut selection = self.selection.clone();
		let prior = project.world_lods.iter().position(|lod| {
			lod.canopy
				.as_ref()
				.is_some_and(|canopy| canopy.scene == source.scene)
		});
		let previous = prior.map(|index| project.world_lods.remove(index));
		let key = if let Some(lod) = &previous {
			lod.proxy.clone()
		} else {
			let retained = self.retained_entity_keys();
			loop {
				let key = EntityKey::generate();
				if !retained.contains(&key) {
					break key;
				}
			}
		};
		if let Some(asset) = asset {
			if asset.kind != AssetKind::Model
				|| asset.meshes.is_empty()
				|| !asset.path.starts_with("models/authored-canopies/")
			{
				return Err("The generated canopy asset has no validated mesh".into());
			}
			if previous.as_ref().and_then(|lod| lod.canopy.as_ref()) == Some(&source)
				&& data.entities.iter().any(|entity| {
				entity.key == key
					&& entity.asset_id.as_ref() == Some(&asset.id)
					&& entity.model_path == asset.path
			}) {
				return Ok(());
			}
			if let Some(entity) = data.entities.iter_mut().find(|entity| entity.key == key) {
				entity.model_path.clone_from(&asset.path);
				entity.asset_id = Some(asset.id.clone());
				entity.mesh_index = Some(0);
				entity.mesh_id = None;
			} else {
				let mut entity = EntityData::new(
					key.clone(),
					format!("Canopy · {}", source.scene.as_str()),
					asset.path.clone(),
				)
					.with_asset_id(Some(asset.id.clone()))
					.with_mesh_index(Some(0));
				entity.collision_enabled = false;
				data.entities.push(entity);
			}
			project.world_lods.push(WorldLod {
				world: world.clone(),
				detail: None,
				canopy: Some(source),
				proxy: key,
				anchor,
				detail_distance: distance,
			});
		} else if previous.is_some() {
			data.entities.retain(|entity| entity.key != key);
			data.organization.root_membership.remove(&key);
			selection.retain(|selected| selected != &key);
		} else {
			return Ok(());
		}
		self.commit_project(data, project, selection, "Rebuild distant canopy")
	}
}
