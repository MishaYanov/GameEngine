//! Dedicated terrain publication with the normal scene budget and Undo history.

use std::collections::{HashMap, HashSet};

use super::EditorSession;
use crate::{
	EntityKey,
	asset_catalog::AssetId,
	components::{ComponentId, NO_MESH_PATH, TerrainTileComponent, TerrainTileSettings},
	scene_catalog::SceneId,
	scene_data::{EntityData, SceneData, TransformData},
};

pub struct TerrainTilePlacement {
	pub key: EntityKey,
	pub name: String,
	pub position: [f32; 3],
	pub settings: TerrainTileSettings,
}

pub struct TerrainTileRevision {
	pub key: EntityKey,
	pub previous_asset_id: AssetId,
	pub asset_id: AssetId,
}

impl EditorSession {
	/// Validate the scene edit and Undo budget before publishing its immutable assets.
	/// If publication fails, the authored scene, selection, and history are preserved.
	pub fn publish_terrain_tiles(
		&mut self,
		scene: &SceneId,
		expected_revision: u64,
		placements: Vec<TerrainTilePlacement>,
		revisions: Vec<TerrainTileRevision>,
		publish: impl FnOnce(&SceneData) -> Result<(), String>,
	) -> Result<(), String> {
		self.require_edit()?;
		if self.has_transaction()
			|| self.revision() != expected_revision
			|| self.active_scene_id() != scene
		{
			return Err(
				"Terrain edit belongs to a previous Scene revision or an active transaction".into(),
			);
		}
		if placements.is_empty() && revisions.is_empty() {
			return Err("Terrain edit has no changed tiles".into());
		}
		let mut next = self.data.as_ref().clone();
		let indices: HashMap<_, _> = next
			.entities
			.iter()
			.enumerate()
			.map(|(index, entity)| (entity.key.clone(), index))
			.collect();
		let mut used = HashSet::new();
		let mut selection = self.selection.clone();
		for revision in revisions {
			if !used.insert(revision.key.clone()) || revision.asset_id == revision.previous_asset_id
			{
				return Err("Terrain edit repeats a tile or revision identity".into());
			}
			let component = indices
				.get(&revision.key)
				.and_then(|index| next.entities[*index].terrain_tile.as_mut())
				.filter(|component| component.settings.asset_id == revision.previous_asset_id)
				.ok_or("Terrain revision no longer matches its active tile")?;
			component.settings.asset_id = revision.asset_id;
		}
		if let Some(first) = placements.first() {
			selection = vec![first.key.clone()];
		}
		for placement in placements {
			if indices.contains_key(&placement.key) || !used.insert(placement.key.clone()) {
				return Err("Terrain placement repeats an object key".into());
			}
			let mut entity = EntityData::new(placement.key, placement.name, NO_MESH_PATH)
				.with_renderable(false)
				.with_transform(TransformData {
					position: placement.position,
					..Default::default()
				});
			entity.terrain_tile = Some(Box::new(TerrainTileComponent {
				id: ComponentId::new("terrain-tile")?,
				enabled: true,
				settings: placement.settings,
			}));
			next.entities.push(entity);
		}
		self.commit_project_after(
			next,
			self.project.as_ref().clone(),
			selection,
			"Edit terrain",
			publish,
		)
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::command::{EditorCommandDto, EditorCommandRequest};

	#[test]
	fn failed_publication_preserves_scene_and_success_is_undoable() {
		let mut editor = EditorSession::new(SceneData {
			schema_version: crate::scene_data::CURRENT_SCHEMA_VERSION,
			bindings: Default::default(),
			entities: Vec::new(),
			camera: Default::default(),
			default_game_camera: None,
			environment: Default::default(),
			lights: Vec::new(),
			organization: Default::default(),
			navigation: None,
		})
		.unwrap();
		let scene = editor.active_scene_id().clone();
		let placement = || TerrainTilePlacement {
			key: EntityKey::new("terrain-test").unwrap(),
			name: "Terrain".into(),
			position: [0.0; 3],
			settings: TerrainTileSettings {
				asset_id: AssetId::generate(),
				max_walkable_slope_degrees: 45.0,
				interaction: Default::default(),
			},
		};
		let before = editor.authored_document();
		assert!(
			editor
				.publish_terrain_tiles(&scene, 0, vec![placement()], vec![], |_| {
					Err("simulated catalog failure".into())
				})
				.is_err()
		);
		assert_eq!(editor.revision(), 0);
		assert_eq!(editor.authored_document(), before);
		editor
			.publish_terrain_tiles(&scene, 0, vec![placement()], vec![], |scene| {
				assert_eq!(scene.entities.len(), 1);
				Ok(())
			})
			.unwrap();
		assert_eq!(editor.authored_document().entities.len(), 1);
		editor
			.execute_command(EditorCommandRequest {
				expected_revision: editor.revision(),
				command: EditorCommandDto::Undo,
			})
			.unwrap();
		assert_eq!(editor.authored_document(), before);
	}
}
