//! Plan a regular grid of new additive world regions against the current catalog.

use super::{ProjectData, RegionBounds, WorldRegion};
use crate::scene_catalog::{MAX_PROJECT_SCENES, SceneDescriptor, SceneId};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize)]
pub struct WorldGridDraft {
	pub world: SceneId,
	pub origin_xz: [f32; 2],
	pub cell_size_metres: f32,
	pub columns: u16,
	pub rows: u16,
	pub min_y: f32,
	pub max_y: f32,
	pub preload_distance: f32,
	pub release_distance: f32,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorldGridCell {
	pub scene_id: SceneId,
	pub asset_path: String,
	pub bounds: RegionBounds,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorldGridPreview {
	pub cells: Vec<WorldGridCell>,
	pub scene_limit: usize,
	pub remaining_scenes: usize,
	pub worst_resident_cells: usize,
}

impl WorldGridCell {
	pub fn blank_scene(&self) -> Result<crate::SceneData, String> {
		use crate::{
			EntityKey, SceneData,
			components::NO_MESH_PATH,
			scene_data::{CURRENT_SCHEMA_VERSION, EntityData},
		};
		let mut anchor = EntityData::new(
			EntityKey::new(format!("{}-anchor", self.scene_id.as_str()))?,
			"Cell Anchor",
			NO_MESH_PATH,
		);
		anchor.renderable = false;
		anchor.collision_enabled = false;
		for axis in 0..3 {
			anchor.transform.position[axis] = self.bounds.min[axis].midpoint(self.bounds.max[axis]);
		}
		Ok(SceneData {
			schema_version: CURRENT_SCHEMA_VERSION,
			bindings: Default::default(),
			entities: vec![anchor],
			camera: Default::default(),
			default_game_camera: None,
			lights: Vec::new(),
			organization: Default::default(),
			navigation: None,
			environment: Default::default(),
		})
	}
}

impl ProjectData {
	/// Validate a proposed grid without changing the catalog or any scene.
	pub fn preview_world_grid(&self, draft: &WorldGridDraft) -> Result<WorldGridPreview, String> {
		self.plan_world_grid(draft).map(|(preview, _)| preview)
	}

	pub(crate) fn plan_world_grid(
		&self,
		draft: &WorldGridDraft,
	) -> Result<(WorldGridPreview, Self), String> {
		let count = usize::from(draft.columns) * usize::from(draft.rows);
		let remaining = MAX_PROJECT_SCENES.saturating_sub(self.scenes.iter().count());
		if count == 0 || count > remaining {
			return Err(format!(
				"Grid must add between 1 and {remaining} scenes (requested {count})"
			));
		}
		if !draft.cell_size_metres.is_finite() || draft.cell_size_metres <= 0.0 {
			return Err("Grid cell size must be finite and positive".into());
		}
		let world_path = self.scene_path(&draft.world)?.replace('\\', "/");
		let (directory, _) = world_path.rsplit_once('/').unwrap_or(("", &world_path));
		let prefix = available_prefix(self, directory, draft.rows, draft.columns)?;
		let mut next = self.clone();
		let mut cells = Vec::with_capacity(count);
		for row in 0..draft.rows {
			for column in 0..draft.columns {
				let bounds = RegionBounds {
					min: [
						grid_coordinate(draft.origin_xz[0], draft.cell_size_metres, column),
						draft.min_y,
						grid_coordinate(draft.origin_xz[1], draft.cell_size_metres, row),
					],
					max: [
						grid_coordinate(draft.origin_xz[0], draft.cell_size_metres, column + 1),
						draft.max_y,
						grid_coordinate(draft.origin_xz[1], draft.cell_size_metres, row + 1),
					],
				};
				bounds.validate()?;
				if let Some(prior) = self
					.regions_for(&draft.world)
					.find(|region| overlaps(bounds, region.bounds))
				{
					return Err(format!("Grid overlaps region {}", prior.scene.as_str()));
				}
				let (scene_id, asset_path) = cell_names(&prefix, directory, row, column);
				let scene_id = SceneId::new(scene_id)?;
				next.scenes
					.insert(SceneDescriptor::new(scene_id.clone(), &asset_path)?)
					.map_err(|error| error.to_string())?;
				next.world_regions.push(WorldRegion {
					world: draft.world.clone(),
					scene: scene_id.clone(),
					bounds,
					preload_distance: draft.preload_distance,
					release_distance: draft.release_distance,
				});
				cells.push(WorldGridCell {
					scene_id,
					asset_path,
					bounds,
				});
			}
		}
		next.validate()?;
		for cell in &cells {
			cell.blank_scene()?.validate()?;
		}
		let worst_resident_cells = sampled_residency(&next, &draft.world);
		Ok((
			WorldGridPreview {
				cells,
				scene_limit: MAX_PROJECT_SCENES,
				remaining_scenes: remaining - count,
				worst_resident_cells,
			},
			next,
		))
	}
}

fn available_prefix(
	project: &ProjectData,
	directory: &str,
	rows: u16,
	columns: u16,
) -> Result<String, String> {
	// Stable IDs and paths in preview and apply, even when the project already has another grid.
	for suffix in 1..=MAX_PROJECT_SCENES {
		let prefix = format!("grid-{suffix:02}");
		let conflict = (0..rows).any(|row| {
			(0..columns).any(|column| {
				let (id, path) = cell_names(&prefix, directory, row, column);
				project.scenes.iter().any(|entry| {
					entry.id().as_str().eq_ignore_ascii_case(&id)
						|| entry
						.asset_path()
						.replace('\\', "/")
						.eq_ignore_ascii_case(&path)
				})
			})
		});
		if !conflict {
			return Ok(prefix);
		}
	}
	Err("No unused grid scene names are available".into())
}

fn cell_names(prefix: &str, directory: &str, row: u16, column: u16) -> (String, String) {
	let id = format!("{prefix}-r{:02}-c{:02}", row + 1, column + 1);
	let path = if directory.is_empty() {
		format!("{id}.json")
	} else {
		format!("{directory}/{id}.json")
	};
	(id, path)
}

fn grid_coordinate(origin: f32, spacing: f32, index: u16) -> f32 {
	(f64::from(origin) + f64::from(spacing) * f64::from(index)) as f32
}

fn overlaps(left: RegionBounds, right: RegionBounds) -> bool {
	(0..3).all(|axis| left.min[axis] < right.max[axis] && right.min[axis] < left.max[axis])
}

fn sampled_residency(project: &ProjectData, world: &SceneId) -> usize {
	let regions: Vec<_> = project.regions_for(world).collect();
	regions
		.iter()
		.flat_map(|region| {
			let [min_x, min_y, min_z] = region.bounds.min;
			let [max_x, max_y, max_z] = region.bounds.max;
			let y = min_y.midpoint(max_y);
			[min_x, min_x.midpoint(max_x), max_x]
				.into_iter()
				.flat_map(move |x| {
					[min_z, min_z.midpoint(max_z), max_z]
						.into_iter()
						.map(move |z| [x, y, z])
				})
		})
		.map(|position| {
			regions
				.iter()
				.filter(|region| region.bounds.distance_to(position) <= region.release_distance)
				.count()
		})
		.max()
		.unwrap_or(0)
}

#[cfg(test)]
mod tests {
	use super::*;

	fn project() -> ProjectData {
		let scene_id = SceneId::new("world").unwrap();
		let cell = WorldGridCell {
			scene_id: scene_id.clone(),
			asset_path: "scenes/world.json".into(),
			bounds: RegionBounds {
				min: [0.; 3],
				max: [10.; 3],
			},
		};
		ProjectData::for_scene_with_id(
			"Grid world",
			scene_id,
			cell.asset_path.clone(),
			&cell.blank_scene().unwrap(),
		)
			.unwrap()
	}

	fn draft(project: &ProjectData) -> WorldGridDraft {
		WorldGridDraft {
			world: project.startup_scene_id.clone(),
			origin_xz: [-1500., -1500.],
			cell_size_metres: 500.,
			columns: 6,
			rows: 6,
			min_y: -16.,
			max_y: 128.,
			preload_distance: 110.,
			release_distance: 185.,
		}
	}

	#[test]
	fn grid_uses_shared_cell_edges_and_keeps_room_for_the_world() {
		let project = project();
		let (preview, next) = project.plan_world_grid(&draft(&project)).unwrap();
		assert_eq!(preview.cells.len(), 36);
		assert_eq!(preview.remaining_scenes, 27);
		assert_eq!(preview.worst_resident_cells, 4);
		assert_eq!(
			preview.cells[0].bounds.max[0],
			preview.cells[1].bounds.min[0]
		);
		assert_eq!(
			preview.cells[0].bounds.max[2],
			preview.cells[6].bounds.min[2]
		);
		assert_eq!(next.world_regions.len(), 36);
		assert!(project.world_regions.is_empty());
	}

	#[test]
	fn whole_grid_has_one_undo_and_reopens_all_drafts_on_redo() {
		use crate::command::{EditorCommandDto, EditorCommandRequest};
		let project = project();
		let grid = draft(&project);
		let base = WorldGridCell {
			scene_id: project.startup_scene_id.clone(),
			asset_path: project.startup_scene_path().unwrap().into(),
			bounds: RegionBounds {
				min: [0.; 3],
				max: [10.; 3],
			},
		};
		let mut model = crate::Engine::new(base.blank_scene().unwrap(), project).unwrap();
		model.apply_world_grid(0, &grid).unwrap();
		assert_eq!(model.session().project().world_regions.len(), 36);
		let first = model.session().project().world_regions[0].scene.clone();
		assert_eq!(
			model
				.session()
				.scene_document(&first)
				.unwrap()
				.entities
				.len(),
			1
		);
		model
			.execute(EditorCommandRequest {
				expected_revision: 1,
				command: EditorCommandDto::Undo,
			})
			.unwrap();
		assert!(model.session().project().world_regions.is_empty());
		model
			.execute(EditorCommandRequest {
				expected_revision: 2,
				command: EditorCommandDto::Redo,
			})
			.unwrap();
		assert_eq!(model.session().project().world_regions.len(), 36);
		assert!(model.session().scene_document(&first).is_ok());
	}

	#[test]
	fn rejects_overlapping_grids_and_scene_catalog_overflows() {
		let project = project();
		let mut grid = draft(&project);
		grid.rows = 2;
		let (_, next) = project.plan_world_grid(&grid).unwrap();
		assert!(
			next.preview_world_grid(&grid)
				.unwrap_err()
				.contains("overlaps")
		);
		grid.rows = 11;
		assert!(project.preview_world_grid(&grid).is_err());
	}
}
