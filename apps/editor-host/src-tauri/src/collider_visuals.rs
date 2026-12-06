//! Selected collision outlines, independent of model bounds and renderer state.
#[path = "collider_visuals/terrain.rs"]
mod terrain;

use std::collections::HashMap;

use glam::{Mat4, Vec3};
use renderer::{EditorLine, EditorVisuals, MAX_EDITOR_LINES};
use runtime::{
	collision::{debug_shape, DebugShape},
	scene_data::ColliderData,
	EntityKey, SceneData,
};

use crate::editor::EditorWorkspace;

const MAX_SELECTED: usize = 64;
const MAX_LINES: usize = MAX_EDITOR_LINES / 8;
const MAX_PARENT_VISITS: usize = 8192;
const RING_SEGMENTS: usize = 32;
const COLOR: [f32; 4] = [0.2, 0.95, 0.95, 1.0];
const SENSOR_COLOR: [f32; 4] = [1.0, 0.55, 0.95, 1.0];

#[derive(Default)]
pub(super) struct ColliderVisuals {
	key: Option<(u64, u64)>,
	selection: Vec<EntityKey>,
	indices: HashMap<EntityKey, usize>,
	lines: Vec<EditorLine>,
	terrain: Vec<terrain::TerrainOutline>,
	error: Option<String>,
	#[cfg(test)]
	pub(super) rebuilds: usize,
	#[cfg(test)]
	pub(super) index_builds: usize,
}

impl ColliderVisuals {
	pub fn error(&self) -> Option<&str> {
		self.error.as_deref()
	}

	pub fn sync(&mut self, workspace: &EditorWorkspace, enabled: bool) -> bool {
		if !enabled {
			self.key = None;
			self.lines.clear();
			self.terrain.clear();
			return self.error.take().is_some();
		}
		let session = workspace.backend.session();
		let key = (workspace.generation, session.scene_revision());
		if self.key == Some(key) && self.selection == session.selection() {
			return false;
		}
		let document = session.render_document();
		if self.key.is_none_or(|previous| previous.0 != key.0) {
			self.reindex(&document);
		}
		self.key = Some(key);
		self.selection = session.selection().to_vec();
		self.lines.clear();
		self.terrain.clear();
		let previous_error = self.error.take();
		#[cfg(test)]
		{
			self.rebuilds += 1;
		}
		let mut matrices = HashMap::new();
		let mut visits = MAX_PARENT_VISITS;
		let mut omitted = 0;
		let mut colliders = 0;
		let mut edit_terrain = None;
		for selected in 0..self.selection.len() {
			let entity = self.selection[selected].clone();
			let shape = (|| -> Result<Option<(DebugShape, bool)>, String> {
				let index = self.index(&document, &entity)?;
				let object = &document.entities[index];
				if object.active
					&& object.collision_enabled
					&& object.terrain_tile.as_ref().is_some_and(|tile| tile.enabled)
				{
					if colliders == MAX_SELECTED {
						omitted += 1;
						return Ok(None);
					}
					let collider = if let Some(world) = session.render_world() {
						world.effective_collider(index)
					} else {
						edit_terrain
							.get_or_insert_with(|| {
								bridge::terrain_asset::prepare_colliders(
									&workspace.asset_root,
									&document,
								)
							})
							.as_ref()
							.map_err(Clone::clone)?
							.collider_for_entity(object)
					};
					let Some(ColliderData::Heightfield(field)) = collider else {
						return Err("Terrain collider is unavailable".into());
					};
					colliders += 1;
					self.terrain.push(terrain::TerrainOutline {
						origin: Vec3::from_array(object.transform.position)
							+ Vec3::from_array(field.offset),
						scale: Vec3::ONE,
						field: field.as_ref().clone(),
					});
					return Ok(None);
				}
				let Some(collider) = object.collider.as_ref() else {
					return Ok(None);
				};
				if colliders == MAX_SELECTED {
					omitted += 1;
					return Ok(None);
				}
				colliders += 1;
				let matrix = self.world_matrix(&document, &entity, &mut matrices, &mut visits)?;
				let shape = debug_shape(&entity, collider, matrix)?;
				if let ColliderData::Heightfield(field) = collider {
					// debug_shape validates the positive, axis-aligned transform used by physics.
					self.terrain.push(terrain::TerrainOutline {
						origin: matrix.transform_point3(Vec3::from_array(field.offset)),
						scale: Vec3::new(matrix.x_axis.x, matrix.y_axis.y, matrix.z_axis.z),
						field: field.as_ref().clone(),
					});
					return Ok(None);
				}
				Ok(Some((shape, collider.interaction().sensor)))
			})();
			match shape {
				Ok(Some((shape, sensor))) => {
					let count = line_count(&shape, sensor);
					if self.lines.len() + count <= MAX_LINES {
						append_shape(&mut self.lines, shape, sensor);
					} else {
						omitted += 1;
					}
				}
				Ok(None) => {}
				Err(error) => {
					if self.error.is_none() {
						self.error = Some(format!(
							"Collider outline for {:?} could not be drawn: {error}",
							entity.as_str()
						));
					}
				}
			}
		}
		if omitted > 0 && self.error.is_none() {
			self.error = Some(format!("Collider outline limit reached. Select fewer entities to see {omitted} omitted outlines."));
		}
		previous_error != self.error
	}

	pub fn append(&self, visuals: &mut EditorVisuals, dpi: f64) {
		let available = MAX_EDITOR_LINES.saturating_sub(visuals.lines.len());
		visuals
			.lines
			.extend(self.lines.iter().take(available).copied().map(|mut line| {
				line.width = (1.8 * dpi as f32).clamp(0.1, 32.0);
				line
			}));
	}

	pub fn append_terrain(&self, visuals: &mut EditorVisuals, dpi: f64, focus: Vec3) {
		let limit = (visuals.lines.len() + MAX_LINES.saturating_sub(self.lines.len()))
			.min(MAX_EDITOR_LINES);
		let width = (1.65 * dpi as f32).clamp(0.1, 32.0);
		for outline in &self.terrain {
			outline.append(&mut visuals.lines, focus, width, limit);
		}
	}

	fn reindex(&mut self, document: &SceneData) {
		self.indices = document
			.entities
			.iter()
			.enumerate()
			.map(|(index, entity)| (entity.key.clone(), index))
			.collect();
		#[cfg(test)]
		{
			self.index_builds += 1;
		}
	}

	fn index(&mut self, document: &SceneData, entity: &EntityKey) -> Result<usize, String> {
		if let Some(&index) = self.indices.get(entity) {
			if document
				.entities
				.get(index)
				.is_some_and(|candidate| &candidate.key == entity)
			{
				return Ok(index);
			}
		}
		self.reindex(document);
		self.indices
			.get(entity)
			.copied()
			.ok_or_else(|| "Selected entity or parent no longer exists".into())
	}

	fn world_matrix(
		&mut self,
		document: &SceneData,
		entity: &EntityKey,
		matrices: &mut HashMap<usize, Mat4>,
		visits: &mut usize,
	) -> Result<Mat4, String> {
		let mut current = entity.clone();
		let mut chain = Vec::new();
		let mut matrix = loop {
			*visits = visits
				.checked_sub(1)
				.ok_or("Collider outline hierarchy limit reached")?;
			let index = self.index(document, &current)?;
			if let Some(matrix) = matrices.get(&index) {
				break *matrix;
			}
			let entity = &document.entities[index];
			chain.push((index, entity.transform.matrix()));
			let Some(parent) = &entity.parent else {
				break Mat4::IDENTITY;
			};
			current = parent.clone();
		};
		for (index, local) in chain.into_iter().rev() {
			matrix *= local;
			if !matrix.is_finite() {
				return Err("Collider world transform exceeds finite limits".into());
			}
			matrices.insert(index, matrix);
		}
		Ok(matrix)
	}
}

fn line_count(shape: &DebugShape, sensor: bool) -> usize {
	match (shape, sensor) {
		(DebugShape::ConvexHull { edges, .. } | DebugShape::StaticTriMesh { edges, .. }, sensor) => {
			edges.len() * if sensor { 4 } else { 1 }
		}
		(DebugShape::Compound { parts, .. }, _) => parts.iter().map(|part| line_count(part, sensor)).sum(),
		(DebugShape::Sphere { .. }, false) => RING_SEGMENTS * 3,
		(DebugShape::Sphere { .. }, true) => RING_SEGMENTS * 3 / 2,
		(_, false) => 12,
		(_, true) => 48,
	}
}

fn append_shape(lines: &mut Vec<EditorLine>, shape: DebugShape, sensor: bool) {
	let color = if sensor { SENSOR_COLOR } else { COLOR };
	match shape {
		DebugShape::Box { min, max, .. } | DebugShape::Heightfield { min, max, .. } | DebugShape::ParticleSurface { min, max, .. } => {
			let corners: [[f32; 3]; 8] = std::array::from_fn(|i| {
				std::array::from_fn(|axis| {
					if i & (1 << axis) == 0 {
						min[axis]
					} else {
						max[axis]
					}
				})
			});
			append_box_edges(lines, &corners, sensor);
		}
		DebugShape::OrientedBox { corners, .. } => append_box_edges(lines, &corners, sensor),
		DebugShape::ConvexHull { edges, .. } | DebugShape::StaticTriMesh { edges, .. } => {
			for [start, end] in edges {
				append_edge(lines, start, end, sensor);
			}
		}
		DebugShape::Compound { parts, .. } => {
			for part in parts {
				append_shape(lines, part, sensor);
			}
		}
		DebugShape::Sphere { center, radius, .. } => {
			let center = Vec3::from_array(center);
			for (first, second) in [(Vec3::X, Vec3::Y), (Vec3::X, Vec3::Z), (Vec3::Y, Vec3::Z)] {
				for index in 0..RING_SEGMENTS {
					if sensor && index % 2 != 0 {
						continue;
					}
					let point = |step: usize| {
						let angle = std::f32::consts::TAU * step as f32 / RING_SEGMENTS as f32;
						(center + (first * angle.cos() + second * angle.sin()) * radius).to_array()
					};
					lines.push(EditorLine::new(point(index), point(index + 1), color));
				}
			}
		}
	}
}

fn append_box_edges(lines: &mut Vec<EditorLine>, corners: &[[f32; 3]; 8], sensor: bool) {
	for (index, &start) in corners.iter().enumerate() {
		for axis in [1, 2, 4] {
			if index & axis != 0 {
				continue;
			}
			append_edge(lines, start, corners[index | axis], sensor);
		}
	}
}

fn append_edge(lines: &mut Vec<EditorLine>, start: [f32; 3], end: [f32; 3], sensor: bool) {
	if sensor {
		// Gaps distinguish sensors without relying only on color.
		let start = Vec3::from_array(start);
		let end = Vec3::from_array(end);
		let point = |part: u32| {
			let t = part as f32 / 7.0;
			(start * (1.0 - t) + end * t).to_array()
		};
		for dash in 0..4 {
			lines.push(EditorLine::new(point(dash * 2), point(dash * 2 + 1), SENSOR_COLOR));
		}
	} else {
		lines.push(EditorLine::new(start, end, COLOR));
	}
}
