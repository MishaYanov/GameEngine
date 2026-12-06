//! Validated collision pins for authored terrain revisions in a running world.
use std::{collections::HashMap, sync::Arc};

use crate::{
	Bounds3, EntityKey,
	asset_catalog::AssetId,
	collider::HeightfieldData,
	scene_catalog::SceneId,
	scene_data::{ColliderData, EntityData, SceneData},
};

/// Host boundary for loading a scene's immutable terrain revisions.
pub type TerrainColliderResolver =
	Arc<dyn Fn(&SceneId, &SceneData) -> Result<PreparedTerrainColliders, String> + Send + Sync>;

/// Prepared local heightfields live alongside the authored scene. Cloning this
/// sidecar keeps their immutable samples available during world rebuilds.
#[derive(Clone, Default)]
pub struct PreparedTerrainColliders {
	entries: Arc<HashMap<EntityKey, PreparedTerrainCollider>>,
}

impl PreparedTerrainColliders {
	pub(crate) fn resolve(
		resolver: Option<&TerrainColliderResolver>,
		scene: &SceneId,
		document: &SceneData,
	) -> Result<Self, String> {
		resolver.map_or_else(|| Ok(Self::default()), |resolve| resolve(scene, document))
	}

	/// Accept the local heightfield prepared for each authored tile entity and
	/// its exact immutable catalog revision.
	pub fn new(
		colliders: impl IntoIterator<Item = (EntityKey, AssetId, HeightfieldData)>,
	) -> Result<Self, String> {
		let mut entries = HashMap::new();
		for (key, asset_id, heightfield) in colliders {
			heightfield.validate()?;
			if heightfield.offset != [0.0; 3] {
				return Err("Prepared terrain offset belongs to its scene entity".into());
			}
			let cell_count = (heightfield.columns - 1) as usize * (heightfield.rows - 1) as usize;
			if heightfield.diagonals.len() != cell_count {
				return Err("Prepared terrain requires explicit cell diagonals".into());
			}
			let bounds = heightfield.local_bounds()?;
			if entries.len() >= crate::scene_data::MAX_SCENE_ENTITIES {
				return Err("Prepared terrain exceeds the scene entity limit".into());
			}
			let collider = PreparedTerrainCollider {
				asset_id,
				collider: ColliderData::Heightfield(Box::new(heightfield)),
				bounds,
			};
			if entries.insert(key, collider).is_some() {
				return Err("A terrain entity has more than one prepared collider".into());
			}
		}
		Ok(Self {
			entries: Arc::new(entries),
		})
	}

	/// Require every active tile to have its selected revision and matching
	/// collision settings. Reject extra entries for entities outside the scene.
	pub(crate) fn validate_for_scene(&self, scene: &SceneData) -> Result<(), String> {
		let mut matched = 0;
		for entity in &scene.entities {
			let Some(tile) = &entity.terrain_tile else {
				continue;
			};
			let Some(prepared) = self.entries.get(&entity.key) else {
				if entity.active && tile.enabled {
					return Err(format!(
						"Terrain tile {} requires prepared collision data",
						entity.key.as_str()
					));
				}
				continue;
			};
			let ColliderData::Heightfield(field) = &prepared.collider else {
				return Err("Prepared terrain collider must be a heightfield".into());
			};
			if prepared.asset_id != tile.settings.asset_id
				|| field.max_walkable_slope_degrees != tile.settings.max_walkable_slope_degrees
				|| field.interaction != tile.settings.interaction
			{
				return Err(format!(
					"Prepared collider for terrain tile {} does not match its authored revision and settings",
					entity.key.as_str()
				));
			}
			matched += 1;
		}
		if matched != self.entries.len() {
			return Err("Prepared terrain collider does not belong to an authored terrain tile in this scene".into());
		}
		Ok(())
	}

	/// Resolve an entity against this sidecar. Callers choose whether to include
	/// objects whose collision flag is disabled.
	pub fn collider_for_entity<'a>(&'a self, entity: &'a EntityData) -> Option<&'a ColliderData> {
		self.collider_and_bounds(entity)
			.map(|(collider, _)| collider)
	}

	pub(crate) fn collider_and_bounds<'a>(
		&'a self,
		entity: &'a EntityData,
	) -> Option<(&'a ColliderData, Option<Bounds3>)> {
		match &entity.terrain_tile {
			Some(tile) if entity.active && tile.enabled => self
				.entries
				.get(&entity.key)
				.filter(|entry| entry.asset_id == tile.settings.asset_id)
				.map(|entry| (&entry.collider, Some(entry.bounds))),
			Some(_) => None,
			None => entity.collider.as_ref().map(|collider| (collider, None)),
		}
	}
}

struct PreparedTerrainCollider {
	asset_id: AssetId,
	collider: ColliderData,
	bounds: Bounds3,
}
