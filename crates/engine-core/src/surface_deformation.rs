//! Height edits for root-level, axis-aligned solids. The mesh and collider share
//! one affine transform. The lower face stays fixed when the upper face moves.
use crate::{
	collision::collider_world_bounds,
	npc_navigation::SceneNavigation,
	scene_data::{ColliderData, EntityData, TransformData},
};

const EPSILON: f32 = 0.0001;
pub const MIN_HEIGHT: f32 = 0.001;
pub const MAX_HEIGHT: f32 = 10_000.0;

/// Height is the total vertical size of the solid in world units.
pub fn validate_height(height: f32) -> Result<(), String> {
	if !(MIN_HEIGHT..=MAX_HEIGHT).contains(&height) {
		return Err("Surface height must be within 0.001 to 10000 world units".into());
	}
	Ok(())
}

pub(crate) fn resized(entity: &EntityData, height: f32) -> Result<TransformData, String> {
	validate_height(height)?;
	if !crate::material::is_static_mesh(entity) {
		return Err("Changing surface height requires a static mesh renderer".into());
	}
	let Some(
		collider @ ColliderData::Box {
			half_extents,
			offset,
			interaction,
		},
	) = &entity.collider
	else {
		return Err("Changing surface height requires a solid box collider".into());
	};
	if entity.parent.is_some()
		|| entity.transform.rotation != [0.0; 3]
		|| entity
			.transform
			.scale
			.iter()
			.any(|v| !v.is_finite() || *v <= 0.0)
		|| entity.character_controller.is_some()
		|| entity.player_controller.is_some()
		|| interaction.sensor
		|| !entity.active
		|| !entity.collision_enabled
	{
		return Err("Changing height requires an active, unrotated root mesh with positive scale and solid collision".into());
	}
	let bounds = collider_world_bounds(collider, entity.transform.matrix())?;
	let mut next = entity.transform.clone();
	let base = offset[1] - half_extents[1];
	let scale = height / (2.0 * half_extents[1]);
	if scale == next.scale[1] {
		return Ok(next);
	}
	next.position[1] = bounds.min()[1] - base * scale;
	next.scale[1] = scale;
	if !scale.is_finite() || scale <= 0.0 || !next.position[1].is_finite() {
		return Err("Surface scale exceeds the supported coordinate range".into());
	}
	let result = collider_world_bounds(collider, next.matrix())?;
	if (0..3).any(|axis| result.min()[axis] >= result.max()[axis])
		|| (result.min()[1] - bounds.min()[1]).abs() > EPSILON.max(height * f32::EPSILON)
		|| (result.max()[1] - result.min()[1] - height).abs() > EPSILON.max(height * f32::EPSILON)
	{
		return Err("Surface height cannot be represented at this location".into());
	}
	Ok(next)
}

/// The navigation bake checks every cell pair before rebuilding portals.
pub(crate) fn navigation_work(navigation: &SceneNavigation) -> usize {
	let source = navigation.source();
	let count = source.cells.len();
	count + count * count.saturating_sub(1) / 2 + source.gates.len() + source.followers.len()
}

pub(crate) fn updated_navigation(
	navigation: &SceneNavigation,
	entity: &EntityData,
	next: &TransformData,
) -> Result<Option<SceneNavigation>, String> {
	let Some(collider @ ColliderData::Box { .. }) = &entity.collider else {
		return Err("Expected a box for the walkable surface".into());
	};
	let bounds = collider_world_bounds(collider, entity.transform.matrix())?;
	let old_y = bounds.max()[1];
	let new_y = collider_world_bounds(collider, next.matrix())?.max()[1];
	let min = [0, 2].map(|axis| bounds.min()[axis]);
	let max = [0, 2].map(|axis| bounds.max()[axis]);
	let mut source = None;
	for (index, cell) in navigation.source().cells.iter().enumerate() {
		if (0..2).any(|i| cell.max[i] <= min[i] || cell.min[i] >= max[i]) {
			continue;
		}
		if cell.floor_y > old_y.max(new_y) + EPSILON || cell.ceiling_y < old_y.min(new_y) - EPSILON
		{
			continue;
		}
		if cell.surface.is_some()
			|| (cell.floor_y - old_y).abs() > EPSILON
			|| new_y >= cell.ceiling_y
			|| (0..2).any(|i| cell.min[i] < min[i] - EPSILON || cell.max[i] > max[i] + EPSILON)
		{
			return Err(format!(
				"The surface intersects incompatible navigation cell {:?}",
				cell.id.as_str()
			));
		}
		source
			.get_or_insert_with(|| navigation.source().clone())
			.cells[index]
			.floor_y = new_y;
	}
	source.map(SceneNavigation::new).transpose()
}
