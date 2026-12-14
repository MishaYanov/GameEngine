//! Authored cells in one persistent simulating world.

use super::ProjectData;
use crate::{EntityKey, SceneData, animation::AnimationPlayback, scene_catalog::SceneId};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const MAX_REGIONS: usize = 256;
const MAX_CELL_ENTITIES: usize = 4_096;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldResidency {
	pub world: SceneId,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub max_resident_cells: Option<usize>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub max_retained_cpu_bytes: Option<usize>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub max_live_gpu_bytes: Option<usize>,
}

impl WorldResidency {
	pub fn limits(&self) -> WorldResidencyLimits {
		WorldResidencyLimits {
			max_resident_cells: self.max_resident_cells,
			max_retained_cpu_bytes: self.max_retained_cpu_bytes,
			max_live_gpu_bytes: self.max_live_gpu_bytes,
		}
	}
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WorldResidencyLimits {
	pub max_resident_cells: Option<usize>,
	pub max_retained_cpu_bytes: Option<usize>,
	pub max_live_gpu_bytes: Option<usize>,
}

impl WorldResidencyLimits {
	pub const MAX_RESIDENT_CELLS: usize = 8;
	pub const MAX_RETAINED_CPU_BYTES: usize = 544 * 1024 * 1024;
	pub const MAX_LIVE_GPU_BYTES: usize = 512 * 1024 * 1024;

	pub fn resident_cells(self) -> usize {
		self.max_resident_cells.unwrap_or(Self::MAX_RESIDENT_CELLS)
	}

	pub fn is_configured(self) -> bool {
		self.max_resident_cells.is_some()
			|| self.max_retained_cpu_bytes.is_some()
			|| self.max_live_gpu_bytes.is_some()
	}

	fn validate(self) -> Result<(), String> {
		for (value, upper, label) in [
			(
				self.max_resident_cells,
				Self::MAX_RESIDENT_CELLS,
				"resident cells",
			),
			(
				self.max_retained_cpu_bytes,
				Self::MAX_RETAINED_CPU_BYTES,
				"retained CPU bytes",
			),
			(
				self.max_live_gpu_bytes,
				Self::MAX_LIVE_GPU_BYTES,
				"live GPU bytes",
			),
		] {
			if value.is_some_and(|value| !(1..=upper).contains(&value)) {
				return Err(format!(
					"World residency {label} must be between 1 and {upper}"
				));
			}
		}
		Ok(())
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegionBounds {
	pub min: [f32; 3],
	pub max: [f32; 3],
}

impl RegionBounds {
	pub fn validate(self) -> Result<(), String> {
		if self
			.min
			.into_iter()
			.zip(self.max)
			.any(|(min, max)| !min.is_finite() || !max.is_finite() || min >= max)
		{
			return Err("Region bounds must be finite and have positive dimensions".into());
		}
		Ok(())
	}

	pub fn distance_to(self, position: [f32; 3]) -> f32 {
		let offset = std::array::from_fn(|index| {
			(self.min[index] - position[index])
				.max(0.0)
				.max(position[index] - self.max[index])
		});
		glam::Vec3::from_array(offset).length()
	}
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldRegion {
	pub world: SceneId,
	pub scene: SceneId,
	pub bounds: RegionBounds,
	pub preload_distance: f32,
	pub release_distance: f32,
}

/// Explicit gameplay input for an optional additive scene. It starts unloaded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegionControl {
	pub scene: SceneId,
	pub load_action: String,
	pub unload_action: String,
}

impl WorldRegion {
	pub const MAX_ENTITIES: usize = MAX_CELL_ENTITIES;

	fn validate(&self) -> Result<(), String> {
		self.bounds.validate()?;
		if !self.preload_distance.is_finite()
			|| !self.release_distance.is_finite()
			|| self.preload_distance <= 0.0
			|| self.release_distance <= self.preload_distance
		{
			return Err("Region release distance must exceed its positive preload distance".into());
		}
		Ok(())
	}

	pub fn validate_content(&self, scene: &SceneData) -> Result<(), String> {
		if scene.entities.is_empty() || scene.entities.len() > MAX_CELL_ENTITIES {
			return Err(format!(
				"Region {} must have 1–{MAX_CELL_ENTITIES} entities",
				self.scene.as_str()
			));
		}
		if !scene.bindings.is_empty()
			|| scene.default_game_camera.is_some()
			|| !scene.lights.is_empty()
			|| scene
				.entities
				.iter()
				.any(|entity| entity.camera.is_some() || entity.player_controller.is_some())
		{
			return Err(format!(
				"Region {} must leave the active camera, player, global lights, and bindings in its world",
				self.scene.as_str()
			));
		}
		self.validate_lifecycle_content(scene)
	}

	fn validate_lifecycle_content(&self, scene: &SceneData) -> Result<(), String> {
		for entity in &scene.entities {
			Self::validate_entity_key(&entity.key)?;
			if entity.terrain_tile.is_some() {
				return Err(format!(
					"Region {} cannot contain Terrain Tile {:?}; author tiles in its persistent world",
					self.scene.as_str(),
					entity.key.as_str()
				));
			}
			if entity.water_surface.is_some() {
				return Err(format!(
					"Region {} cannot contain Water Surface {:?}; author water in its persistent world",
					self.scene.as_str(),
					entity.key.as_str()
				));
			}
			if let Some(animation) = &entity.animation {
				animation.settings.validate()?;
				if !animation.enabled
					|| !entity.has_mesh_component()
					|| !matches!(
						animation.settings.playback,
						AnimationPlayback::SingleClip { looping: true, .. }
					) || entity
					.asset_id
					.as_ref()
					.is_some_and(|id| *id != animation.settings.source.asset_id)
				{
					return Err(format!(
						"Region {} object {:?} needs an enabled single-clip Animation loop on its source mesh",
						self.scene.as_str(),
						entity.key.as_str()
					));
				}
			}
			if entity.character_controller.is_some()
				|| entity.animator.is_some()
				|| entity.sky.is_some()
				|| entity.light.is_some()
				|| entity.audio_source.is_some()
				|| entity.particle_emitter.is_some()
				|| !entity.native_behaviors.is_empty()
				|| !entity.scripts.is_empty()
			{
				return Err(format!(
					"Region {} object {:?} must be a static prop, collider, or local animation loop; keep other active components in the persistent world",
					self.scene.as_str(),
					entity.key.as_str()
				));
			}
		}
		Ok(())
	}

	pub(crate) fn validate_entity_key(key: &EntityKey) -> Result<(), String> {
		key.validate()?;
		if key.as_str().len() > 256 || key.as_str().chars().any(char::is_control) {
			return Err("Region entity key exceeds its limit".into());
		}
		Ok(())
	}
}

/// A decorative proxy in the persistent world takes over a detail mesh at
/// distance, and covers it while its containing region is unloaded.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldLod {
	pub world: SceneId,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub detail: Option<EntityKey>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub canopy: Option<WorldCanopySource>,
	pub proxy: EntityKey,
	pub anchor: [f32; 3],
	pub detail_distance: f32,
}

/// Provenance for a generated whole-region canopy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldCanopySource {
	pub scene: SceneId,
	pub source_sha256: String,
	pub generator_version: u32,
}

impl WorldCanopySource {
	pub fn status_against(&self, candidate: &Self) -> &'static str {
		if self == candidate {
			"current"
		} else {
			"stale"
		}
	}

	pub fn validate(&self) -> Result<(), String> {
		if self.generator_version == 0
			|| self.source_sha256.len() != 64
			|| !self
				.source_sha256
				.bytes()
				.all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
		{
			return Err(
				"World canopy provenance must use a version and lowercase SHA-256 hash".into(),
			);
		}
		Ok(())
	}
}

impl WorldLod {
	/// Cell proxies stay visible until their owning region is resident.
	pub fn canopy_hidden(&self, resident_regions: &[SceneId]) -> bool {
		self.canopy
			.as_ref()
			.is_some_and(|source| resident_regions.contains(&source.scene))
	}

	pub fn prefer_detail(&self, eye: [f32; 3]) -> bool {
		let offset = glam::Vec3::from_array(eye) - glam::Vec3::from_array(self.anchor);
		offset.length_squared() <= self.detail_distance * self.detail_distance
	}
}

impl ProjectData {
	pub(crate) fn validate_world_lods(&self) -> Result<(), String> {
		if self.world_lods.len() > 256 {
			return Err("Project exceeds 256 world detail pairs".into());
		}
		let mut seen = HashSet::new();
		let mut canopy_cells = HashSet::new();
		for lod in &self.world_lods {
			if self.regions_for(&lod.world).next().is_none() {
				return Err("World detail requires a registered streamed world".into());
			}
			match (&lod.detail, &lod.canopy) {
				(Some(detail), None) => {
					detail.validate()?;
					if !seen.insert((&lod.world, detail)) {
						return Err("World detail entity keys must be distinct".into());
					}
				}
				(None, Some(source)) => {
					source.validate()?;
					if !self
						.regions_for(&lod.world)
						.any(|region| region.scene == source.scene)
						|| !canopy_cells.insert(&source.scene)
					{
						return Err(
							"A canopy must have one unique cell in its persistent world".into()
						);
					}
				}
				_ => {
					return Err(
						"A world proxy needs exactly one detail object or one canopy cell".into(),
					);
				}
			}
			lod.proxy.validate()?;
			if !lod.anchor.into_iter().all(f32::is_finite)
				|| !lod.detail_distance.is_finite()
				|| lod.detail_distance <= 0.
				|| lod.detail_distance > 1.0e7
				|| !seen.insert((&lod.world, &lod.proxy))
			{
				return Err("World detail needs distinct entity keys, a finite anchor, and a positive distance".into());
			}
		}
		Ok(())
	}

	pub fn validate_world_lod_proxies(&self, id: &SceneId, data: &SceneData) -> Result<(), String> {
		for lod in self.world_lods.iter().filter(|lod| &lod.world == id) {
			if !data.entities.iter().any(|entity| {
				entity.key == lod.proxy
					&& entity.renderable
					&& entity.has_mesh_component()
					&& entity.collider.is_none()
			}) {
				return Err(format!(
					"World proxy {} must be a renderable, non-colliding mesh in the persistent world",
					lod.proxy.as_str()
				));
			}
		}
		Ok(())
	}

	pub fn regions_for(&self, world: &SceneId) -> impl Iterator<Item = &WorldRegion> {
		self.world_regions
			.iter()
			.filter(move |region| &region.world == world)
	}

	pub fn has_region_control(&self, scene: &SceneId) -> bool {
		self.region_controls.iter().any(|control| &control.scene == scene)
	}

	pub fn proximity_regions_for(&self, world: &SceneId) -> impl Iterator<Item = &WorldRegion> {
		self.regions_for(world)
			.filter(|region| !self.has_region_control(&region.scene))
	}

	pub(crate) fn validate_world_regions(&self) -> Result<(), String> {
		if self.world_regions.len() > MAX_REGIONS {
			return Err(format!("Project exceeds {MAX_REGIONS} world regions"));
		}
		let mut cells = HashSet::new();
		for region in &self.world_regions {
			region
				.validate()
				.map_err(|error| format!("Region {}: {error}", region.scene.as_str()))?;
			self.scene_path(&region.world)?;
			self.scene_path(&region.scene)?;
			if region.scene == self.startup_scene_id || !cells.insert(&region.scene) {
				return Err(
					"Region scenes must be distinct and cannot be the startup world".into(),
				);
			}
		}
		if self
			.world_regions
			.iter()
			.any(|region| cells.contains(&region.world))
			|| self
				.scene_routes
				.iter()
				.any(|route| cells.contains(&route.from) || cells.contains(&route.to))
		{
			return Err("Streamed region scenes cannot be worlds or full scene routes".into());
		}
		if self.world_residency.len() > MAX_REGIONS {
			return Err("Project exceeds 256 world residency entries".into());
		}
		if self.region_controls.len() > MAX_REGIONS {
			return Err(format!("Project exceeds {MAX_REGIONS} region controls"));
		}
		let mut controlled = HashSet::new();
		for control in &self.region_controls {
			if !cells.contains(&control.scene) || !controlled.insert(&control.scene) {
				return Err("Region controls require distinct registered region scenes".into());
			}
			if control.load_action == control.unload_action
				|| !crate::input::valid_game_action_id(&control.load_action)
				|| !crate::input::valid_game_action_id(&control.unload_action)
			{
				return Err("Region controls require different valid load and unload action IDs".into());
			}
		}
		let worlds: HashSet<_> = self
			.world_regions
			.iter()
			.map(|region| &region.world)
			.collect();
		let mut configured = HashSet::new();
		for residency in &self.world_residency {
			if !worlds.contains(&residency.world) || !configured.insert(&residency.world) {
				return Err(
					"World residency needs one entry per persistent world with regions".into(),
				);
			}
			residency.limits().validate()?;
		}
		Ok(())
	}

	pub fn residency_for(&self, world: &SceneId) -> WorldResidencyLimits {
		self.world_residency
			.iter()
			.find(|record| &record.world == world)
			.map_or_else(WorldResidencyLimits::default, WorldResidency::limits)
	}

	pub fn validate_region_document(&self, id: &SceneId, scene: &SceneData) -> Result<(), String> {
		if let Some(region) = self.world_regions.iter().find(|region| &region.scene == id) {
			region.validate_content(scene)?;
		}
		Ok(())
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn canopy_visibility_uses_cell_residency_without_a_designated_tree() {
		let legacy: WorldLod = serde_json::from_value(serde_json::json!({
			"world": "forest", "detail": "tree", "proxy": "silhouette",
			"anchor": [0, 0, 0], "detail_distance": 128
		}))
		.unwrap();
		assert_eq!(legacy.detail.as_ref().unwrap().as_str(), "tree");
		assert!(legacy.canopy.is_none());

		let cell = SceneId::new("west").unwrap();
		let proxy = WorldLod {
			detail: None,
			canopy: Some(WorldCanopySource {
				scene: cell.clone(),
				source_sha256: "a".repeat(64),
				generator_version: 1,
			}),
			..legacy
		};
		assert!(!proxy.canopy_hidden(&[]));
		assert!(!proxy.canopy_hidden(&[SceneId::new("east").unwrap()]));
		assert!(proxy.canopy_hidden(&[cell]));
		let json = serde_json::to_value(&proxy).unwrap();
		assert!(json.get("detail").is_none());
		assert_eq!(serde_json::from_value::<WorldLod>(json).unwrap(), proxy);
	}

	#[test]
	fn distance_measures_the_nearest_face_in_world_coordinates() {
		let bounds = RegionBounds {
			min: [0.0; 3],
			max: [10.0; 3],
		};
		assert_eq!(bounds.distance_to([5.0; 3]), 0.0);
		assert_eq!(bounds.distance_to([13.0, 14.0, 5.0]), 5.0);
		assert!(
			RegionBounds {
				min: [0.0; 3],
				max: [0.0; 3]
			}
			.validate()
			.is_err()
		);
	}
}
