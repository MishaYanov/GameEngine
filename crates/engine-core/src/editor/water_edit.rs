//! Dedicated Water Surface authoring through checked scene and asset publication.

use super::EditorSession;
use crate::{
	EntityKey,
	asset_catalog::AssetId,
	components::{ComponentId, NO_MESH_PATH, WaterSurfaceComponent, WaterSurfaceSettings},
	scene_catalog::SceneId,
	scene_data::{EntityData, SceneData, TransformData},
};

pub enum WaterSurfaceEdit {
	Place {
		key: EntityKey,
		name: String,
		position: [f32; 3],
		settings: WaterSurfaceSettings,
	},
	Replace {
		key: EntityKey,
		previous_asset_id: AssetId,
		asset_id: AssetId,
	},
}

impl EditorSession {
	/// Validate the candidate scene and Undo budget before publishing the water
	/// recipe. The host verifies the asset and its transformed bounds in publish.
	pub fn publish_water_surface(
		&mut self,
		scene: &SceneId,
		expected_revision: u64,
		edit: WaterSurfaceEdit,
		publish: impl FnOnce(&SceneData) -> Result<(), String>,
	) -> Result<(), String> {
		self.require_edit()?;
		self.require_no_transaction()?;
		if self.revision() != expected_revision || self.active_scene_id() != scene {
			return Err("Water edit belongs to a previous Scene revision".into());
		}
		let mut next = self.data.as_ref().clone();
		let (label, selection) = match edit {
			WaterSurfaceEdit::Place {
				key,
				name,
				position,
				settings,
			} => {
				if next.entities.iter().any(|entity| entity.key == key) {
					return Err("Water placement repeats an object key".into());
				}
				let mut entity = EntityData::new(key.clone(), name, NO_MESH_PATH)
					.with_renderable(false)
					.with_transform(TransformData {
						position,
						..Default::default()
					});
				entity.water_surface = Some(Box::new(WaterSurfaceComponent {
					id: ComponentId::new("water-surface")?,
					enabled: true,
					settings,
				}));
				next.entities.push(entity);
				("Place water surface", vec![key])
			}
			WaterSurfaceEdit::Replace {
				key,
				previous_asset_id,
				asset_id,
			} => {
				if previous_asset_id == asset_id {
					return Err("A water edit needs a different recipe revision".into());
				}
				let surface = next
					.entities
					.iter_mut()
					.find(|entity| entity.key == key)
					.and_then(|entity| entity.water_surface.as_mut())
					.filter(|surface| surface.settings.asset_id == previous_asset_id)
					.ok_or("Water revision no longer matches its active surface")?;
				surface.settings.asset_id = asset_id;
				("Edit water surface", self.selection.clone())
			}
		};
		self.commit_project_after(
			next,
			self.project.as_ref().clone(),
			selection,
			label,
			publish,
		)
	}
}
