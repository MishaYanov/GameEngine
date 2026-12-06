//! Build navigation draft cells from selected flat collision floors.

use super::WalkableCell;
use crate::{
	Bounds3, EntityKey, SceneData,
	scene_data::{ColliderData, ValidatedScene},
};
use glam::{Mat4, Vec3};
use std::collections::{HashMap, HashSet};

const MAX_SELECTED_FLOORS: usize = 256;

/// Return rectangular walkable draft cells from selected world-axis-aligned
/// solid box colliders. The parent transform and collider offset are applied.
/// Supply the clearance above each unobstructed floor. Review any openings or
/// obstacles when combining the draft with the scene's saved navigation bake.
pub fn floor_cells_from_colliders(
	scene: &SceneData,
	floors: &[EntityKey],
	clearance_height: f32,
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
	floors
		.iter()
		.map(|key| {
			let index = *indices
				.get(key)
				.ok_or_else(|| format!("Navigation floor {:?} is missing", key.as_str()))?;
			let entity = &scene.entities[index];
			let active = activation.as_ref().is_none_or(|active| active[index]);
			let body = entity.collider.as_ref().filter(|collider| {
				active && entity.collision_enabled && !collider.interaction().sensor
			});
			let (ColliderData::Box {
				half_extents,
				offset,
				..
			}
			| ColliderData::OrientedBox {
				half_extents,
				offset,
				..
			}) = body.ok_or_else(|| {
				format!(
					"Navigation floor {:?} requires an active solid box",
					key.as_str()
				)
			})?
			else {
				return Err(format!(
					"Navigation floor {:?} requires a Box or Oriented Box collider",
					key.as_str()
				));
			};
			let matrix = matrices[index];
			if !axes_aligned(matrix) {
				return Err(format!(
					"Navigation floor {:?} must align with the world axes",
					key.as_str()
				));
			}
			let center = Vec3::from_array(*offset);
			let half = Vec3::from_array(*half_extents);
			let bounds = Bounds3::new((center - half).to_array(), (center + half).to_array())?
				.transformed(matrix)?;
			let [min_x, _, min_z] = bounds.min();
			let [max_x, floor_y, max_z] = bounds.max();
			let cell = WalkableCell {
				id: key.clone(),
				min: [min_x, min_z],
				max: [max_x, max_z],
				floor_y,
				ceiling_y: floor_y + clearance_height,
			};
			cell.validate()?;
			Ok(cell)
		})
		.collect()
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
