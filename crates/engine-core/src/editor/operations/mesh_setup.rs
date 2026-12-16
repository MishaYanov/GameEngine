//! Apply one reviewed material and collision setup to the current mesh selection.

use super::{ModelBounds, require_manual_foliage, transform::entity_indices};
use crate::{
	Bounds3, EntityKey, SceneData,
	collision::debug_shape,
	components::{COLLIDER_TYPE, ComponentId},
	scene_data::{ColliderData, EntityData, MaterialOverrideData},
};
use glam::Mat4;

/// Thin proxies remain valid solid shapes, including flat decorative meshes.
const MIN_HALF_EXTENT: f32 = 0.005;

struct MeshEdit {
	color: Option<MaterialOverrideData>,
	collider: Option<ColliderData>,
}

pub(super) fn apply(
	data: &mut SceneData,
	selection: &[EntityKey],
	bounds: &ModelBounds,
	keys: Vec<EntityKey>,
	base_color: Option<[f32; 3]>,
	add_missing_colliders: bool,
) -> Result<(), String> {
	if keys != selection {
		return Err(
			"The mesh selection changed. Review your selection and apply the setup again".into(),
		);
	}
	let indices = entity_indices(data);
	let selected = keys
		.iter()
		.map(|key| {
			indices
				.get(key.as_str())
				.copied()
				.ok_or_else(|| format!("Selected mesh {:?} no longer exists", key.as_str()))
		})
		.collect::<Result<Vec<_>, _>>()?;
	let matrices = if add_missing_colliders
		&& selected
			.iter()
			.any(|&index| data.entities[index].collider.is_none())
	{
		Some(data.world_matrices()?)
	} else {
		None
	};
	let edits: Vec<_> = selected
		.into_iter()
		.map(|index| {
			let entity = &data.entities[index];
			let edit = plan(
				entity,
				bounds,
				base_color,
				matrices.as_ref().map(|values| values[index]),
			)
			.map_err(|error| format!("{}: {error}", entity.name))?;
			Ok::<_, String>((index, edit))
		})
		.collect::<Result<_, _>>()?;
	for (index, edit) in edits {
		let entity = &mut data.entities[index];
		if let Some(color) = edit.color {
			entity.material = Some(color);
		}
		if let Some(collider) = edit.collider {
			entity
				.component_ids
				.insert(COLLIDER_TYPE.into(), ComponentId::generate());
			entity.collider = Some(collider);
		}
	}
	Ok(())
}

fn plan(
	entity: &EntityData,
	bounds: &ModelBounds,
	base_color: Option<[f32; 3]>,
	world_matrix: Option<Mat4>,
) -> Result<MeshEdit, String> {
	if !entity.has_mesh_component() || !entity.renderable {
		return Err("Bulk setup requires enabled Mesh Renderers".into());
	}
	if entity.terrain_tile.is_some() || entity.water_surface.is_some() {
		return Err("Use the terrain or water editor to change a procedural surface".into());
	}
	require_manual_foliage(entity)?;
	let color = if let Some(rgb) = base_color {
		if entity
			.material
			.as_ref()
			.is_some_and(|material| material.source_graph.is_some())
		{
			return Err(
				"Edit the linked color in its Material Graph before applying a common base color"
					.into(),
			);
		}
		let mut updated = entity.material.clone().unwrap_or(MaterialOverrideData {
			base_color_factor: [1.0; 4],
			binding: None,
			saturation: None,
			source_graph: None,
			pbr: None,
		});
		updated.base_color_factor[..3].copy_from_slice(&rgb);
		Some(updated)
	} else {
		None
	};
	let collider = match world_matrix {
		Some(matrix) if entity.collider.is_none() => {
			if entity.animation.is_some() || entity.animator.is_some() {
				return Err(
					"Add authored collision to animated meshes through their Inspector".into(),
				);
			}
			let bounds = bounds
				.get(entity)
				.ok_or("Load the mesh in the viewport before fitting its collider")?;
			Some(fit_box(entity, bounds, matrix)?)
		}
		_ => None,
	};
	Ok(MeshEdit { color, collider })
}

fn fit_box(entity: &EntityData, bounds: &Bounds3, matrix: Mat4) -> Result<ColliderData, String> {
	let center =
		|axis: usize| f64::from(bounds.min()[axis]) * 0.5 + f64::from(bounds.max()[axis]) * 0.5;
	let half = |axis: usize| (f64::from(bounds.max()[axis]) - f64::from(bounds.min()[axis])) * 0.5;
	let collider = ColliderData::OrientedBox {
		half_extents: std::array::from_fn(|axis| (half(axis) as f32).max(MIN_HALF_EXTENT)),
		offset: std::array::from_fn(|axis| center(axis) as f32),
		interaction: Default::default(),
	};
	debug_shape(&entity.key, &collider, matrix)?;
	Ok(collider)
}
