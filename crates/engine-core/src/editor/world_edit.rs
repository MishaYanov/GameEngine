//! Preview and apply a bounded foliage clearance across the cells of one world.
use super::{EditorSession, foliage::FoliageRemoval, operations};
use crate::{
	EntityKey, SceneData, asset_catalog::AssetId, command::EditorCommandDto, scene_catalog::SceneId,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const MAX_POINTS: usize = 128;
const MAX_KEEP_ASSETS: usize = 32;
const MAX_RETIRED_INSTANCES: usize = 2_000;
const MAX_COORDINATE_METRES: f32 = 10_000_000.;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorldClearDraft {
	pub world: SceneId,
	pub points_xz: Vec<[f32; 2]>,
	pub width_metres: f32,
	#[serde(default)]
	pub cell_ids: Option<Vec<SceneId>>,
	#[serde(default)]
	pub keep_asset_ids: Vec<AssetId>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorldClearPlan {
	pub cells: Vec<CellClear>,
	pub protected: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct CellClear {
	pub scene_id: SceneId,
	pub removals: Vec<FoliageRemoval>,
}

impl WorldClearDraft {
	fn validate(&self) -> Result<(), String> {
		if !(2..=MAX_POINTS).contains(&self.points_xz.len())
			|| !(0.1..=128.).contains(&self.width_metres)
			|| self
			.points_xz
			.iter()
			.flatten()
			.any(|x| x.abs() > MAX_COORDINATE_METRES || !x.is_finite())
			|| self.points_xz.windows(2).any(|pair| pair[0] == pair[1])
		{
			return Err("Draw the clearance with 2–128 finite, distinct consecutive points and a width of 0.1–128 m".into());
		}
		if self.keep_asset_ids.len() > MAX_KEEP_ASSETS
			|| self.keep_asset_ids.iter().collect::<HashSet<_>>().len() != self.keep_asset_ids.len()
		{
			return Err("Keep up to 32 distinct foliage asset IDs".into());
		}
		Ok(())
	}
}

impl EditorSession {
	pub fn preview_world_clear(
		&self,
		expected_revision: u64,
		draft: &WorldClearDraft,
	) -> Result<WorldClearPlan, String> {
		self.require_edit()?;
		self.require_no_transaction()?;
		if self.revision() != expected_revision {
			return Err("The project changed before previewing cross-cell clearance".into());
		}
		draft.validate()?;
		let mut regions: Vec<_> = self.project.regions_for(&draft.world).collect();
		if regions.is_empty() {
			return Err("Choose a registered streamed world".into());
		}
		if let Some(cells) = &draft.cell_ids {
			let scope: HashSet<_> = cells.iter().collect();
			if scope.is_empty() || scope.len() != cells.len() || scope.len() > regions.len() {
				return Err("Select distinct cells from this streamed world".into());
			}
			regions.retain(|region| scope.contains(&region.scene));
			if regions.len() != scope.len() {
				return Err("Every selected cell must belong to this streamed world".into());
			}
		}
		let keep_assets: HashSet<_> = draft.keep_asset_ids.iter().collect();
		let detail_objects: HashSet<_> = self
			.project
			.world_lods
			.iter()
			.filter(|lod| lod.world == draft.world)
			.flat_map(|lod| lod.detail.iter().chain(std::iter::once(&lod.proxy)))
			.collect();
		let radius = draft.width_metres / 2.;
		let points = &draft.points_xz;
		let mut plan = WorldClearPlan {
			cells: Vec::new(),
			protected: 0,
		};
		let mut count = 0;
		for region in regions {
			let intersects = points.windows(2).any(|pair| {
				[0, 2].into_iter().enumerate().all(|(axis, world_axis)| {
					pair[0][axis].max(pair[1][axis]) + radius >= region.bounds.min[world_axis]
						&& pair[0][axis].min(pair[1][axis]) - radius
						<= region.bounds.max[world_axis]
				})
			});
			if !intersects {
				continue;
			}
			let data = self.scene_document(&region.scene)?;
			let protected = protected_entities(&data);
			let mut removals = Vec::new();
			for (entity, matrix) in data.entities.iter().zip(data.world_matrices()?) {
				if entity.foliage_instance.is_none() {
					continue;
				}
				let position = matrix.w_axis.truncate().to_array();
				if !points.windows(2).any(|pair| {
					distance_squared([position[0], position[2]], pair[0], pair[1])
						<= radius * radius
				}) {
					continue;
				}
				if protected.contains(&entity.key)
					|| detail_objects.contains(&entity.key)
					|| entity
					.asset_id
					.as_ref()
					.is_some_and(|id| keep_assets.contains(id))
				{
					plan.protected += 1;
					continue;
				}
				count += 1;
				if count > MAX_RETIRED_INSTANCES {
					return Err("Clear up to 2,000 foliage objects per edit. Shorten or narrow the clearance.".into());
				}
				removals.push(FoliageRemoval {
					position,
					object_key: entity.key.clone(),
					display_name: entity.name.clone(),
				});
			}
			if !removals.is_empty() {
				plan.cells.push(CellClear {
					scene_id: region.scene.clone(),
					removals,
				});
			}
		}
		Ok(plan)
	}

	pub(crate) fn apply_world_clear(
		&mut self,
		expected_revision: u64,
		draft: &WorldClearDraft,
	) -> Result<(), String> {
		let plan = self.preview_world_clear(expected_revision, draft)?;
		let mut replacements = Vec::with_capacity(plan.cells.len());
		for cell in plan.cells {
			let (mut scene, mut selection) = self.batch_source(&cell.scene_id)?;
			let mut remove: Vec<_> = cell
				.removals
				.into_iter()
				.map(|object| object.object_key)
				.collect();
			selection.retain(|key| !remove.contains(key));
			operations::apply(
				&mut scene,
				&mut remove,
				&self.snap,
				&self.bounds,
				EditorCommandDto::DeleteSelection,
			)?;
			replacements.push((cell.scene_id, scene, selection));
		}
		self.commit_scene_batch(replacements, "Clear foliage across cells")
	}
}

pub(super) fn protected_entities(data: &SceneData) -> HashSet<&EntityKey> {
	data.bindings
		.values()
		.chain(data.entities.iter().flat_map(|entity| {
			entity.parent.iter().chain(
				entity
					.linked_prefab
					.iter()
					.flat_map(|link| std::iter::once(&entity.key).chain(link.entity_map.values())),
			)
		}))
		.collect()
}

fn distance_squared(point: [f32; 2], start: [f32; 2], end: [f32; 2]) -> f32 {
	let point = glam::Vec2::from_array(point);
	let start = glam::Vec2::from_array(start);
	let direction = glam::Vec2::from_array(end) - start;
	let closest = ((point - start).dot(direction) / direction.length_squared()).clamp(0., 1.);
	point.distance_squared(start + closest * direction)
}
