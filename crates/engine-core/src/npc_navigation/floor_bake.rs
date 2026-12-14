//! Build navigation draft cells from selected flat collision floors.

mod planar;
mod sloped;

use super::{MAX_NAVIGATION_CELLS, WalkableCell, surface};
use crate::{
	Bounds3, EntityKey, SceneData,
	dynamic_physics::RigidBodyKind,
	rigid_body_scene::ScenePhysics,
	scene_data::{ColliderData, EntityData, ValidatedScene},
	world::PreparedTerrainColliders,
};
use glam::{Mat4, Vec3};
use std::collections::{HashMap, HashSet};

const MAX_SELECTED_FLOORS: usize = 256;
const MAX_CLEARANCE_TESTS: usize = 1_000_000;
const MAX_SURFACE_TESTS: usize = 4_194_304;

struct CollisionSources<'a> {
	moving_bodies: HashSet<EntityKey>,
	terrain: &'a PreparedTerrainColliders,
}

enum FloorSupport {
	Flat(Bounds3),
	Surface(Vec<[f32; 3]>),
}

struct Obstacle {
	bounds: Bounds3,
	outline: Option<Vec<[f32; 3]>>,
	support: Option<usize>,
}

/// Return rectangular walkable draft cells from selected world-axis-aligned
/// solid box colliders. The parent transform and collider offset are applied.
/// Supply the clearance above each unobstructed floor. Review any openings or
/// obstacles when combining the draft with the scene's saved navigation bake.
pub fn floor_cells_from_colliders(
	scene: &SceneData,
	floors: &[EntityKey],
	clearance_height: f32,
) -> Result<Vec<WalkableCell>, String> {
	derive_cells(scene, floors, clearance_height, None)
}

/// Derive cells from the scene's inline box, planar mesh and heightfield colliders.
pub fn collision_floor_cells(
	scene: &SceneData,
	floors: &[EntityKey],
	clearance_height: f32,
	physics: Option<&ScenePhysics>,
) -> Result<Vec<WalkableCell>, String> {
	collision_floor_cells_with_terrain(
		scene,
		floors,
		clearance_height,
		physics,
		&PreparedTerrainColliders::default(),
	)
}

/// Derive cells from selected box floors, mesh faces and terrain patches,
/// using the same slope limits and terrain revisions as the collision world.
/// Box obstacles and higher selected surfaces limit overhead clearance. Active
/// character controllers and non-Fixed bodies are excluded.
pub fn collision_floor_cells_with_terrain(
	scene: &SceneData,
	floors: &[EntityKey],
	clearance_height: f32,
	physics: Option<&ScenePhysics>,
	terrain: &PreparedTerrainColliders,
) -> Result<Vec<WalkableCell>, String> {
	let moving_bodies = physics
		.into_iter()
		.flat_map(|physics| &physics.bodies)
		.filter(|body| body.settings.body_type != RigidBodyKind::Fixed)
		.map(|body| body.entity.clone())
		.collect();
	derive_cells(
		scene,
		floors,
		clearance_height,
		Some(&CollisionSources {
			moving_bodies,
			terrain,
		}),
	)
}

fn derive_cells(
	scene: &SceneData,
	floors: &[EntityKey],
	clearance_height: f32,
	sources: Option<&CollisionSources<'_>>,
) -> Result<Vec<WalkableCell>, String> {
	if !(1..=MAX_SELECTED_FLOORS).contains(&floors.len()) {
		return Err(format!(
			"Select 1 to {MAX_SELECTED_FLOORS} navigation floor objects"
		));
	}
	if !(0.05..=32.0).contains(&clearance_height) {
		return Err("Navigation floor clearance must be between 0.05 and 32 metres".into());
	}
	let wanted: HashSet<_> = floors.iter().collect();
	if wanted.len() != floors.len() {
		return Err("Navigation floor selection contains duplicate objects".into());
	}
	let matrices = scene.validated_world_matrices()?;
	let activation = ValidatedScene::from_validated(scene).effective_activation();
	let indices: HashMap<_, _> = scene
		.entities
		.iter()
		.enumerate()
		.filter(|(_, entity)| wanted.contains(&entity.key))
		.map(|(index, entity)| (&entity.key, index))
		.collect();
	let mut cells = Vec::new();
	let mut obstacles = Vec::new();
	let mut work = MAX_SURFACE_TESTS;
	let mut ordered: Vec<_> = floors.iter().collect();
	if sources.is_some() {
		ordered.sort_unstable();
	}
	for key in ordered {
		let index = *indices
			.get(key)
			.ok_or_else(|| format!("Navigation floor {:?} is missing", key.as_str()))?;
		let entity = &scene.entities[index];
		let active = activation.as_ref().is_none_or(|active| active[index]);
		let body = if let Some(sources) = sources {
			sources
				.terrain
				.collider_for_entity(entity)
				.filter(|collider| stationary(entity, sources) && allows_collision(collider))
		} else {
			entity
				.collider
				.as_ref()
				.filter(|collider| !collider.interaction().sensor)
		}
		.filter(|_| active && entity.collision_enabled)
		.ok_or_else(|| {
			let expected = if sources.is_some() {
				"an active solid static collider"
			} else {
				"an active solid box"
			};
			format!("Navigation floor {:?} requires {expected}", key.as_str())
		})?;
		let matrix = matrices[index];
		let support = floor_surfaces(body, matrix, sources.is_some(), &mut work)
			.map_err(|error| format!("Navigation floor {:?}: {error}", key.as_str()))?;
		if cells.len() + support.len() > MAX_NAVIGATION_CELLS {
			return Err(format!(
				"Floor geometry exceeds {MAX_NAVIGATION_CELLS} navigation cells"
			));
		}
		for floor in support {
			let (bounds, outline) = match floor {
				FloorSupport::Flat(bounds) => (bounds, None),
				FloorSupport::Surface(points) => (
					Bounds3::from_points(points.iter().copied())?
						.ok_or("Navigation surface is empty")?,
					Some(points),
				),
			};
			let [min_x, _, min_z] = bounds.min();
			let [max_x, high, max_z] = bounds.max();
			let cell = WalkableCell {
				id: key.clone(),
				min: [min_x, min_z],
				max: [max_x, max_z],
				floor_y: if outline.is_some() {
					bounds.min()[1]
				} else {
					high
				},
				ceiling_y: high + clearance_height,
				surface: outline,
			};
			cell.validate()?;
			if matches!(
				body,
				ColliderData::StaticTriMesh(_) | ColliderData::Heightfield(_)
			) {
				obstacles.push((
					key,
					Obstacle {
						bounds,
						outline: cell.surface.clone(),
						support: Some(cells.len()),
					},
				));
			}
			cells.push(cell);
		}
	}
	let Some(sources) = sources else {
		return Ok(cells);
	};
	for (index, entity) in scene.entities.iter().enumerate() {
		let active = activation.as_ref().is_none_or(|active| active[index]);
		if !active || !entity.collision_enabled || !stationary(entity, sources) {
			continue;
		}
		let Some(collider) = entity
			.collider
			.as_ref()
			.filter(|collider| allows_collision(collider))
		else {
			continue;
		};
		let matrix = matrices[index];
		let (half_extents, offset) = match collider {
			ColliderData::Box {
				half_extents,
				offset,
				..
			} => (*half_extents, *offset),
			ColliderData::OrientedBox {
				half_extents,
				offset,
				..
			} if axes_aligned(matrix) => (*half_extents, *offset),
			_ => continue,
		};
		obstacles.push((
			&entity.key,
			Obstacle {
				bounds: box_bounds(matrix, half_extents, offset)?,
				outline: None,
				support: None,
			},
		));
	}
	obstacles.sort_by_key(|(key, _)| *key);
	partition_cells(cells, &obstacles)
}

fn floor_surfaces(
	collider: &ColliderData,
	matrix: Mat4,
	include_planar_surfaces: bool,
	work: &mut usize,
) -> Result<Vec<FloorSupport>, String> {
	match collider {
		ColliderData::Box {
			half_extents,
			offset,
			..
		}
		| ColliderData::OrientedBox {
			half_extents,
			offset,
			..
		} => {
			if !axes_aligned(matrix) {
				return Err("box floor must align with the world axes".into());
			}
			Ok(vec![FloorSupport::Flat(box_bounds(
				matrix,
				*half_extents,
				*offset,
			)?)])
		}
		ColliderData::StaticTriMesh(mesh) if include_planar_surfaces => {
			planar::consume_work(work, mesh.indices.len() / 3)?;
			if let Ok(rectangles) = planar::mesh_rectangles(mesh, matrix) {
				return Ok(rectangles.into_iter().map(FloorSupport::Flat).collect());
			}
			sloped::mesh_triangles(mesh, matrix)
		}
		ColliderData::Heightfield(field) if include_planar_surfaces => {
			sloped::terrain_surfaces(field, matrix, work)
		}
		_ if include_planar_surfaces => {
			Err("use a Box, a walkable Static Triangle Mesh, or terrain".into())
		}
		_ => Err("requires a Box or Oriented Box collider".into()),
	}
}

fn stationary(entity: &EntityData, sources: &CollisionSources<'_>) -> bool {
	!sources.moving_bodies.contains(&entity.key)
		&& !entity
			.character_controller
			.as_ref()
			.is_some_and(|motor| motor.enabled)
}

fn allows_collision(collider: &ColliderData) -> bool {
	let interaction = collider.interaction();
	!interaction.sensor && interaction.layers != 0 && interaction.mask != 0
}

fn box_bounds(matrix: Mat4, half_extents: [f32; 3], offset: [f32; 3]) -> Result<Bounds3, String> {
	let center = Vec3::from_array(offset);
	let half = Vec3::from_array(half_extents);
	Bounds3::new((center - half).to_array(), (center + half).to_array())?.transformed(matrix)
}

fn partition_cells(
	floors: Vec<WalkableCell>,
	obstacles: &[(&EntityKey, Obstacle)],
) -> Result<Vec<WalkableCell>, String> {
	let mut result = Vec::new();
	let mut tests_left = MAX_CLEARANCE_TESTS;
	for (floor_index, floor) in floors.into_iter().enumerate() {
		let [min_x, min_z] = floor.min;
		let [max_x, max_z] = floor.max;
		let mut parts = vec![floor];
		let mut next = Vec::new();
		for (_, obstacle) in obstacles
			.iter()
			.filter(|(_, obstacle)| obstacle.support != Some(floor_index))
		{
			tests_left = tests_left
				.checked_sub(parts.len())
				.ok_or("The collision layout is too complex. Select a smaller set of floors.")?;
			// All clipped pieces stay inside the original footprint. Keep charging
			// the work and cell budgets even when no piece needs to be moved.
			let [left, _, near] = obstacle.bounds.min();
			let [right, _, far] = obstacle.bounds.max();
			if result.len() + parts.len() <= MAX_NAVIGATION_CELLS
				&& (right <= min_x || left >= max_x || far <= min_z || near >= max_z)
			{
				continue;
			}
			for part in parts.drain(..) {
				clip_cell(part, obstacle, &mut next);
				if next.len() + result.len() > MAX_NAVIGATION_CELLS {
					return Err(format!(
						"The collision layout exceeds {MAX_NAVIGATION_CELLS} cells"
					));
				}
			}
			if next.is_empty() {
				break;
			}
			std::mem::swap(&mut parts, &mut next);
		}
		for (part_index, mut part) in parts.into_iter().enumerate() {
			part.id = EntityKey::new(format!("box-layout/{floor_index}/{part_index}"))?;
			part.validate()?;
			result.push(part);
		}
	}
	if result.is_empty() {
		return Err("No selected floor has open space above its collider".into());
	}
	if result.len() > MAX_NAVIGATION_CELLS {
		return Err(format!(
			"The collision layout exceeds {MAX_NAVIGATION_CELLS} cells"
		));
	}
	Ok(result)
}

fn clip_cell(mut cell: WalkableCell, obstacle: &Obstacle, result: &mut Vec<WalkableCell>) {
	let [min_x, bottom, min_z] = obstacle.bounds.min();
	let [max_x, top, max_z] = obstacle.bounds.max();
	let min = [min_x.max(cell.min[0]), min_z.max(cell.min[1])];
	let max = [max_x.min(cell.max[0]), max_z.min(cell.max[1])];
	if top <= cell.floor_y || bottom >= cell.ceiling_y || min[0] >= max[0] || min[1] >= max[1] {
		result.push(cell);
		return;
	}
	if obstacle.outline.as_ref().is_some_and(|outline| {
		!surface::overlap(
			cell.surface.as_deref().unwrap_or(&cell.rectangle()),
			outline,
		)
	}) {
		result.push(cell);
		return;
	}
	// Cut along the longer crossing first so the bypass of a thin wall
	// does not inherit the wall's short thickness as a cell width.
	let axis = usize::from(max[0] - min[0] < max[1] - min[1]);
	for axis in [axis, 1 - axis] {
		if cell.min[axis] < min[axis] {
			if let Some(side) = slice(&cell, axis, min[axis], true) {
				result.push(side);
			}
			let Some(inner) = slice(&cell, axis, min[axis], false) else {
				return;
			};
			cell = inner;
		}
		if max[axis] < cell.max[axis] {
			if let Some(side) = slice(&cell, axis, max[axis], false) {
				result.push(side);
			}
			let Some(inner) = slice(&cell, axis, max[axis], true) else {
				return;
			};
			cell = inner;
		}
	}
	if bottom > cell.highest_floor() {
		cell.ceiling_y = bottom;
		result.push(cell);
	}
}

fn slice(
	cell: &WalkableCell,
	axis: usize,
	coordinate: f32,
	keep_low: bool,
) -> Option<WalkableCell> {
	let mut part = cell.clone();
	if let Some(points) = &cell.surface {
		let trimmed = surface::trim(points, axis, coordinate, keep_low);
		if !surface::valid_outline(&trimmed) {
			return None;
		}
		let bounds = Bounds3::from_points(trimmed.iter().copied()).ok()??;
		let [min_x, floor_y, min_z] = bounds.min();
		let [max_x, _, max_z] = bounds.max();
		part.min = [min_x, min_z];
		part.max = [max_x, max_z];
		part.floor_y = floor_y;
		part.surface = Some(trimmed);
	} else if keep_low {
		part.max[axis] = coordinate;
	} else {
		part.min[axis] = coordinate;
	}
	Some(part)
}

fn axes_aligned(matrix: Mat4) -> bool {
	let mut used = 0_u8;
	for axis in [matrix.x_axis, matrix.y_axis, matrix.z_axis] {
		let values = axis.truncate().abs().to_array();
		let (direction, size) = values
			.into_iter()
			.enumerate()
			.max_by(|(_, a), (_, b)| a.total_cmp(b))
			.unwrap();
		if size <= 1.0e-6
			|| used & (1 << direction) != 0
			|| values
				.into_iter()
				.enumerate()
				.any(|(axis, component)| axis != direction && component > 1.0e-6 * size)
		{
			return false;
		}
		used |= 1 << direction;
	}
	true
}
