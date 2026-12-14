//! Terrain draft lifetimes and revision-checked asset and scene publication.

use std::{
	collections::{HashMap, HashSet},
	sync::Arc,
};

use bridge::{
	editor::EditorSnapshotDto,
	terrain_asset::{prepare_scene, prepare_scene_with, PreparedTerrainTile},
	viewport::{TerrainBrushPhase, TerrainBrushStateDto},
};
use runtime::{
	asset_catalog::{AssetId, PersistentAsset},
	assets::project_assets::prepare_terrain_revisions,
	components::TerrainTileSettings,
	editor::{TerrainTilePlacement, TerrainTileRevision},
	scene_catalog::SceneId,
	terrain::{
		stamp, TerrainBrush, TerrainBrushOperation, TerrainPickSurface, TerrainStamp, TerrainTile,
	},
	EntityKey, SceneData,
};
use serde::Deserialize;

use super::EditorWorkspace;

const TERRAIN_PLACEMENT_UNITS: f32 = 128.0;
const TERRAIN_COORDINATE_LIMIT: f32 = 100_000.0;
const MAX_STROKE_STAMPS: usize = 64;
const MAX_STAMPS_PER_MOVE: usize = 4;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateTerrainTileRequest {
	pub scene_id: SceneId,
	pub expected_generation: u64,
	pub expected_revision: u64,
	pub origin: Option<[f32; 3]>,
	pub columns: Option<u32>,
	pub rows: Option<u32>,
	pub cell_size: Option<[f32; 2]>,
	pub layers: Option<Vec<AssetId>>,
	pub max_walkable_slope_degrees: f32,
	pub neighbor: Option<NeighborTile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NeighborTile {
	entity_key: EntityKey,
	edge: TileEdge,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum TileEdge {
	West,
	East,
	North,
	South,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommitTerrainStrokeRequest {
	pub scene_id: SceneId,
	pub expected_generation: u64,
	pub expected_revision: u64,
	pub draft_id: AssetId,
}

pub(crate) struct TerrainBrushDraft {
	pub id: AssetId,
	scene: SceneId,
	generation: u64,
	revision: u64,
	pub brush: TerrainBrush,
	pub tiles: Vec<PreparedTerrainTile>,
	pub surfaces: Vec<TerrainPickSurface>,
	pub surface_keys: HashSet<String>,
	pub preview: Option<TerrainStamp>,
	pub preview_extent: Option<[[f32; 2]; 2]>,
	pub error: Option<String>,
	drag: Option<TerrainDrag>,
}

#[derive(Default)]
struct TerrainDrag {
	last_stamp: Option<[f32; 2]>,
	stamps: usize,
}

impl TerrainDrag {
	fn points(&mut self, target: [f32; 2], spacing: f32) -> impl Iterator<Item = [f32; 2]> {
		let origin = self.last_stamp.unwrap_or(target);
		let delta = [target[0] - origin[0], target[1] - origin[1]];
		let distance = delta[0].hypot(delta[1]);
		let steps = (distance / spacing).floor() as usize;
		// A ray miss or a large pointer jump starts a new segment. Bridging
		// these gaps would paint across surfaces the pointer never hit.
		let restart = self.last_stamp.is_none() || steps > MAX_STAMPS_PER_MOVE;
		let count = (MAX_STROKE_STAMPS - self.stamps).min(if restart { 1 } else { steps });
		let points = (1..=count).map(move |step| {
			if restart {
				target
			} else {
				let fraction = step as f32 * spacing / distance;
				[
					origin[0] + delta[0] * fraction,
					origin[1] + delta[1] * fraction,
				]
			}
		});
		self.last_stamp = points.clone().last().or(self.last_stamp);
		self.stamps += count;
		points
	}
}

impl TerrainBrushDraft {
	pub fn state(&self) -> TerrainBrushStateDto {
		TerrainBrushStateDto {
			draft_id: self.id.as_str().to_owned(),
			scene_id: self.scene.clone(),
			revision: self.revision,
			phase: if self.drag.is_some() {
				TerrainBrushPhase::Drawing
			} else if self.preview.is_some() {
				TerrainBrushPhase::Ready
			} else {
				TerrainBrushPhase::Aiming
			},
			affected_tiles: self
				.preview
				.as_ref()
				.map_or(0, |preview| preview.tiles.len()),
			affected_samples: self.preview.as_ref().map_or(0, |preview| preview.samples),
			error: self.error.clone(),
		}
	}

	pub fn belongs_to(&self, workspace: &EditorWorkspace) -> bool {
		workspace
			.check_terrain_scope(self.generation, &self.scene, self.revision)
			.is_ok()
	}

	pub fn begin_drag(&mut self, point: [f32; 3]) -> bool {
		if self.preview.is_some() || self.drag.is_some() {
			return false;
		}
		self.drag = Some(TerrainDrag::default());
		self.drag_to(point)
	}

	pub fn is_drawing(&self) -> bool {
		self.drag.is_some()
	}

	pub fn end_drag(&mut self) {
		self.drag = None;
	}

	pub fn break_drag(&mut self) {
		if let Some(drag) = &mut self.drag {
			drag.last_stamp = None;
		}
	}

	pub fn drag_to(&mut self, world: [f32; 3]) -> bool {
		let Some(mut drag) = self.drag.take() else {
			return false;
		};
		let spacing = self.brush.radius * 0.35;
		let mut changed = false;
		for point in drag.points([world[0], world[2]], spacing) {
			match self.stage(point) {
				Ok(true) => {
					changed = true;
					self.error = None;
				}
				Ok(false) if self.preview.is_none() => {
					self.error = Some("The brush would not change any terrain samples".into());
				}
				Ok(false) => {}
				Err(error) => {
					self.error = Some(error);
					break;
				}
			}
		}
		if drag.stamps == MAX_STROKE_STAMPS && self.preview.is_some() {
			self.error =
				Some("The stroke reached its preview limit. Commit or cancel to continue.".into());
		}
		self.drag = Some(drag);
		changed
	}

	fn stage(&mut self, world: [f32; 2]) -> Result<bool, String> {
		let anchor = &self.tiles[0];
		let center = [0, 1].map(|axis| {
			(f64::from(world[axis]) - f64::from(anchor.position[axis * 2]))
				/ f64::from(anchor.tile.cell_size[axis])
		});
		let tiles: Vec<_> = self
			.tiles
			.iter()
			.enumerate()
			.map(|(index, record)| {
				self.preview
					.as_ref()
					.and_then(|preview| {
						preview
							.tiles
							.binary_search_by_key(&index, |(index, _)| *index)
							.ok()
							.map(|slot| &preview.tiles[slot].1)
					})
					.unwrap_or(record.tile.as_ref())
			})
			.collect();
		let stamp = stamp(&tiles, center, anchor.position[1], &self.brush)?;
		if stamp.samples == 0 {
			return Ok(false);
		}
		if let Some(preview) = &mut self.preview {
			preview.samples += stamp.samples;
			for (index, tile) in stamp.tiles {
				match preview
					.tiles
					.binary_search_by_key(&index, |(index, _)| *index)
				{
					Ok(slot) => preview.tiles[slot].1 = tile,
					Err(slot) => preview.tiles.insert(slot, (index, tile)),
				}
			}
		} else {
			self.preview = Some(stamp);
		}
		let extent = self.preview_extent.get_or_insert([world, world]);
		for axis in 0..2 {
			extent[0][axis] = extent[0][axis].min(world[axis]);
			extent[1][axis] = extent[1][axis].max(world[axis]);
		}
		Ok(true)
	}
}

impl EditorWorkspace {
	pub(super) fn check_terrain_scope(
		&self,
		generation: u64,
		scene: &SceneId,
		revision: u64,
	) -> Result<(), String> {
		let session = self.backend.session();
		if generation != self.generation || session.active_scene_id() != scene {
			return Err("Terrain edit belongs to a closed project or an inactive Scene".into());
		}
		self.check_revision(revision)?;
		if session.is_playing()
			|| session.has_transaction()
			|| self.prop_preview_active()
			|| self.active_camera_preview().is_some()
		{
			return Err("Stop Play and finish the current edit before editing terrain".into());
		}
		Ok(())
	}

	pub(crate) fn begin_terrain_stroke(
		&mut self,
		generation: u64,
		scene: SceneId,
		revision: u64,
		key: EntityKey,
		brush: TerrainBrush,
	) -> Result<(), String> {
		self.check_terrain_scope(generation, &scene, revision)?;
		if self.has_watershed_preview() {
			return Err(
				"Finish the current watershed preview before starting a terrain brush".into(),
			);
		}
		brush.validate()?;
		let document = self.backend.session().authored_document();
		let active_tiles = document
			.entities
			.iter()
			.filter(|entity| {
				entity.active
					&& entity
						.terrain_tile
						.as_ref()
						.is_some_and(|tile| tile.enabled)
			})
			.map(|entity| &entity.key)
			.collect::<std::collections::HashSet<_>>();
		let mut tiles = prepare_scene(&self.asset_root, &document)?;
		let index = tiles
			.iter()
			.position(|record| {
				record.entity_key == key && active_tiles.contains(&record.entity_key)
			})
			.ok_or("Select an active Terrain Tile before starting a brush")?;
		tiles.swap(0, index);
		let anchor = &tiles[0].tile;
		if let TerrainBrushOperation::Paint { asset_id } = &brush.operation {
			if !anchor.layers.contains(asset_id) {
				return Err("Choose a texture layer assigned to this terrain".into());
			}
		}
		let terrain_id = anchor.terrain_id.clone();
		// Include hidden neighbors in the seam transaction. Only active tiles
		// appear in the pick targets.
		tiles.retain(|record| record.tile.terrain_id == terrain_id);
		let active: Vec<_> = tiles
			.iter()
			.filter(|tile| active_tiles.contains(&tile.entity_key))
			.collect();
		let surfaces = active
			.iter()
			.map(|tile| TerrainPickSurface::new(&tile.tile, tile.position))
			.collect::<Result<_, _>>()?;
		let surface_keys = active
			.into_iter()
			.map(|tile| tile.entity_key.as_str().to_owned())
			.collect();
		self.terrain_brush = Some(TerrainBrushDraft {
			id: AssetId::generate(),
			scene,
			generation,
			revision,
			brush,
			tiles,
			surfaces,
			surface_keys,
			preview: None,
			preview_extent: None,
			error: None,
			drag: None,
		});
		Ok(())
	}

	pub(crate) fn create_terrain_tile(
		&mut self,
		request: CreateTerrainTileRequest,
	) -> Result<EditorSnapshotDto, String> {
		self.check_terrain_scope(
			request.expected_generation,
			&request.scene_id,
			request.expected_revision,
		)?;
		if self.terrain_brush.is_some() {
			return Err("Finish the terrain brush before creating a tile".into());
		}
		if self.has_watershed_preview() {
			return Err("Finish the watershed preview before creating a tile".into());
		}
		let existing = prepare_scene(
			&self.asset_root,
			&self.backend.session().authored_document(),
		)?;
		let (position, tile) = make_tile(&request, &existing)?;
		let prepared = prepare_terrain_revisions(&self.asset_root, std::slice::from_ref(&tile))?;
		let asset = prepared
			.entries()
			.next()
			.ok_or("Terrain revision is unavailable")?
			.clone();
		let placement = TerrainTilePlacement {
			key: EntityKey::generate(),
			name: format!("Terrain Tile {}, {}", tile.grid[0], tile.grid[1]),
			position,
			settings: TerrainTileSettings {
				asset_id: asset.id.clone(),
				max_walkable_slope_degrees: request.max_walkable_slope_degrees,
				interaction: Default::default(),
			},
		};
		self.backend
			.publish_terrain_tiles(
				&request.scene_id,
				request.expected_revision,
				vec![placement],
				vec![],
				|candidate| {
					validate_candidate(candidate, existing, [(asset, tile)])?;
					prepared.publish().map(|_| ())
				},
			)
			.map_err(|error| error.to_string())?;
		self.scene_warming.invalidate_assets();
		self.backend.snapshot().map_err(|error| error.to_string())
	}

	pub(crate) fn commit_terrain_stroke(
		&mut self,
		request: CommitTerrainStrokeRequest,
	) -> Result<EditorSnapshotDto, String> {
		self.check_terrain_scope(
			request.expected_generation,
			&request.scene_id,
			request.expected_revision,
		)?;
		let draft = self
			.terrain_brush
			.as_ref()
			.filter(|draft| draft.id == request.draft_id && draft.belongs_to(self))
			.ok_or("Terrain brush preview expired")?;
		if draft.is_drawing() {
			return Err("Release the pointer before committing the terrain stroke".into());
		}
		let preview = draft
			.preview
			.as_ref()
			.ok_or("Click terrain to stage a brush preview")?;
		let current = prepare_scene(
			&self.asset_root,
			&self.backend.session().authored_document(),
		)?;
		let revisions_by_key: HashMap<_, _> = current
			.iter()
			.map(|tile| (&tile.entity_key, &tile.asset))
			.collect();
		if draft.tiles.iter().any(|tile| {
			revisions_by_key
				.get(&tile.entity_key)
				.is_none_or(|current| **current != tile.asset)
		}) {
			return Err("Terrain asset revisions changed while the brush was active".into());
		}
		let tiles: Vec<_> = preview.tiles.iter().map(|(_, tile)| tile.clone()).collect();
		let prepared = prepare_terrain_revisions(&self.asset_root, &tiles)?;
		let revisions = preview
			.tiles
			.iter()
			.zip(prepared.entries())
			.map(|((index, _), entry)| {
				let previous = &draft.tiles[*index];
				TerrainTileRevision {
					key: previous.entity_key.clone(),
					previous_asset_id: previous.asset.id.clone(),
					asset_id: entry.id.clone(),
				}
			})
			.collect();
		let pending: Vec<_> = prepared.entries().cloned().zip(tiles).collect();
		self.backend
			.publish_terrain_tiles(
				&request.scene_id,
				request.expected_revision,
				vec![],
				revisions,
				|candidate| {
					validate_candidate(candidate, current, pending)?;
					prepared.publish().map(|_| ())
				},
			)
			.map_err(|error| error.to_string())?;
		self.terrain_brush = None;
		self.scene_warming.invalidate_assets();
		self.backend.snapshot().map_err(|error| error.to_string())
	}
}

pub(super) fn validate_candidate(
	candidate: &SceneData,
	existing: Vec<PreparedTerrainTile>,
	pending: impl IntoIterator<Item = (PersistentAsset, TerrainTile)>,
) -> Result<(), String> {
	let mut terrain: HashMap<_, _> = existing
		.into_iter()
		.map(|record| (record.asset.id.clone(), (record.asset, record.tile)))
		.chain(
			pending
				.into_iter()
				.map(|(entry, tile)| (entry.id.clone(), (entry, Arc::new(tile)))),
		)
		.collect();
	prepare_scene_with(candidate, |id| {
		terrain
			.remove(id)
			.map(|(entry, tile)| (entry, (*tile).clone()))
			.ok_or_else(|| {
				format!(
					"Terrain Tile revision {:?} is unavailable for this edit",
					id.as_str()
				)
			})
	})?;
	Ok(())
}

fn make_tile(
	request: &CreateTerrainTileRequest,
	existing: &[PreparedTerrainTile],
) -> Result<([f32; 3], TerrainTile), String> {
	if let Some(neighbor) = &request.neighbor {
		if request.origin.is_some()
			|| request.columns.is_some()
			|| request.rows.is_some()
			|| request.cell_size.is_some()
			|| request.layers.is_some()
		{
			return Err("An adjacent tile inherits its neighbor's grid and layers".into());
		}
		let source = existing
			.iter()
			.find(|record| record.entity_key == neighbor.entity_key)
			.ok_or("Choose a Terrain Tile in the current Scene for adjacency")?;
		return adjacent_tile(source, &neighbor.edge, existing);
	}
	let mut position = request.origin.ok_or("Set a Terrain Tile origin")?;
	let columns = request.columns.ok_or("Set the number of terrain columns")?;
	let rows = request.rows.ok_or("Set the number of terrain rows")?;
	let mut cell_size = request.cell_size.ok_or("Set the terrain sample spacing")?;
	if !position
		.iter()
		.all(|value| value.is_finite() && value.abs() <= TERRAIN_COORDINATE_LIMIT)
		|| !(2..=129).contains(&columns)
		|| !(2..=129).contains(&rows)
		|| !cell_size.iter().all(|value| (0.125..=16.0).contains(value))
	{
		return Err(
			"Use finite terrain coordinates, 2–129 samples per axis, and spacing 0.125–16".into(),
		);
	}
	// Binary increments remain exact at either side of a seam in this range.
	let snap = |value: f32| (value * TERRAIN_PLACEMENT_UNITS).round() / TERRAIN_PLACEMENT_UNITS;
	position[0] = snap(position[0]);
	position[2] = snap(position[2]);
	cell_size = cell_size.map(snap);
	let samples = (columns * rows) as usize;
	let tile = TerrainTile {
		terrain_id: AssetId::generate(),
		grid: [0, 0],
		columns,
		rows,
		cell_size,
		layers: request.layers.clone().unwrap_or_default(),
		heights: vec![0.0; samples].into(),
		diagonals: vec![0; ((columns - 1) * (rows - 1)) as usize].into(),
		weights: vec![[255, 0, 0, 0]; samples].into(),
	};
	tile.validate()?;
	Ok((position, tile))
}

fn adjacent_tile(
	source: &PreparedTerrainTile,
	edge: &TileEdge,
	existing: &[PreparedTerrainTile],
) -> Result<([f32; 3], TerrainTile), String> {
	let mut tile = source.tile.as_ref().clone();
	let dimensions = [tile.columns - 1, tile.rows - 1];
	let delta = match edge {
		TileEdge::West => [-1, 0],
		TileEdge::East => [1, 0],
		TileEdge::North => [0, -1],
		TileEdge::South => [0, 1],
	};
	for (coordinate, step) in tile.grid.iter_mut().zip(delta) {
		*coordinate = coordinate
			.checked_add(step)
			.ok_or("Terrain grid is exhausted")?;
	}
	if existing
		.iter()
		.any(|record| record.tile.terrain_id == tile.terrain_id && record.tile.grid == tile.grid)
	{
		return Err("That terrain grid coordinate is already occupied".into());
	}
	let mut position = source.position;
	for (axis, coordinate) in [0, 2].into_iter().enumerate() {
		position[coordinate] += dimensions[axis] as f32 * tile.cell_size[axis] * delta[axis] as f32;
		if position[coordinate].abs() > TERRAIN_COORDINATE_LIMIT {
			return Err("Adjacent tile would exceed the terrain placement range".into());
		}
	}
	let mut heights = vec![0.0; tile.heights.len()];
	let mut weights = vec![[255, 0, 0, 0]; tile.weights.len()];
	for neighbor in existing.iter().filter(|record| {
		record.tile.terrain_id == tile.terrain_id
			&& (0..2).all(|axis| record.tile.grid[axis].abs_diff(tile.grid[axis]) <= 1)
	}) {
		let offset = [0, 1].map(|axis| {
			(i64::from(neighbor.tile.grid[axis]) - i64::from(tile.grid[axis]))
				* i64::from(dimensions[axis])
		});
		for z in 0..=i64::from(dimensions[1]) {
			let neighbor_z = z - offset[1];
			if !(0..=i64::from(dimensions[1])).contains(&neighbor_z) {
				continue;
			}
			for x in 0..=i64::from(dimensions[0]) {
				let neighbor_x = x - offset[0];
				if !(0..=i64::from(dimensions[0])).contains(&neighbor_x) {
					continue;
				}
				let dst = (z * i64::from(tile.columns) + x) as usize;
				let src = (neighbor_z * i64::from(tile.columns) + neighbor_x) as usize;
				heights[dst] = neighbor.tile.heights[src];
				weights[dst] = neighbor.tile.weights[src];
			}
		}
	}
	tile.heights = heights.into();
	tile.weights = weights.into();
	tile.diagonals = vec![0; tile.diagonals.len()].into();
	Ok((position, tile))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn stroke_points_bridge_short_moves_at_brush_spacing() {
		let mut drag = TerrainDrag::default();
		assert_eq!(
			drag.points([0.0, 0.0], 1.0).collect::<Vec<_>>(),
			[[0.0, 0.0]]
		);
		assert_eq!(drag.points([0.9, 0.0], 1.0).count(), 0);
		assert_eq!(
			drag.points([3.25, 0.0], 1.0).collect::<Vec<_>>(),
			[[1.0, 0.0], [2.0, 0.0], [3.0, 0.0]],
		);
		assert_eq!(
			drag.points([99.0, 0.0], 1.0).collect::<Vec<_>>(),
			[[99.0, 0.0]]
		);
	}

	#[test]
	fn stroke_point_limit_applies_even_when_the_path_restarts() {
		let mut drag = TerrainDrag {
			last_stamp: None,
			stamps: MAX_STROKE_STAMPS - 1,
		};
		assert_eq!(drag.points([99.0, 0.0], 1.0).count(), 1);
		drag.last_stamp = None;
		assert_eq!(drag.points([100.0, 0.0], 1.0).count(), 0);
	}
}
