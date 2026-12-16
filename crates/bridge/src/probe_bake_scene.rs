//! Prepare the same bounded static scene for a diffuse bake and export review.

use std::{
	collections::{HashMap, HashSet},
	path::Path,
};

use engine_core::{
	EntityKey, SceneData,
	asset_catalog::{AssetCatalog, AssetKind, PersistentAsset},
	probe_grid::{
		MAX_PROBE_GRID_BYTES, ProbeGrid,
		bake::{
			MAX_PROBE_BAKE_TRIANGLES, ProbeBakeLight, ProbeBakeLightKind, ProbeBakeScene,
			ProbeBakeTriangle,
		},
	},
	project::{BehaviorSettings, ProjectData},
	scene_catalog::SceneId,
	scene_data::{EntityData, LightData, LightKind},
};
use glam::Vec3;

use crate::{
	asset_io::verified_bytes,
	input_actions::canonical_root,
	terrain_asset::{self, PreparedTerrainTile},
};

mod model;

#[derive(Debug)]
pub struct OwnedProbeBakeScene {
	triangles: Vec<ProbeBakeTriangle>,
	lights: Vec<ProbeBakeLight>,
	escape_irradiance: [f32; 3],
}

impl OwnedProbeBakeScene {
	pub fn as_scene(&self) -> ProbeBakeScene<'_> {
		ProbeBakeScene {
			triangles: &self.triangles,
			lights: &self.lights,
			escape_irradiance: self.escape_irradiance,
		}
	}
}

/// A grid is a self-contained derived revision; its source is checked against
/// the scene independently rather than becoming a mutable catalog dependency.
pub fn read(root: &Path, asset: &PersistentAsset) -> Result<(Vec<u8>, ProbeGrid), String> {
	asset.validate()?;
	if asset.kind != AssetKind::ProbeGrid {
		return Err("Probe bake needs a catalogued Probe Grid revision".into());
	}
	let bytes = verified_bytes(
		&canonical_root(root)?,
		asset,
		MAX_PROBE_GRID_BYTES,
		"Probe Grid",
	)?;
	let grid = ProbeGrid::from_bytes(&bytes)?;
	Ok((bytes, grid))
}

/// Include movement declared in the manifest alongside component-based motion.
pub fn dynamic_keys(project: &ProjectData, scene: &SceneId) -> Result<HashSet<EntityKey>, String> {
	Ok(project
		.resolved_behaviors_for(scene)?
		.into_iter()
		.filter_map(|behavior| {
			matches!(
				behavior.settings,
				BehaviorSettings::ControlledMove { .. } | BehaviorSettings::Spin { .. }
			)
			.then_some(behavior.entity)
		})
		.collect())
}

/// Collect mesh-local faces under their authored world matrices. Opaque models
/// use the linear glTF base factor, resolved tint and authored saturation for diffuse bounce.
/// Textures, weathering, metallic response and emissive maps are not sampled.
/// Terrain uses the exact tile faces with neutral linear albedo. Missed rays
/// receive scene ambient or the active gradient sky's average linear color.
pub fn prepare(
	root: &Path,
	scene: &SceneData,
	catalog: &AssetCatalog,
	dynamic_keys: &HashSet<EntityKey>,
	cancelled: impl FnMut() -> bool,
) -> Result<OwnedProbeBakeScene, String> {
	prepare_with_model_check(root, scene, catalog, dynamic_keys, cancelled, |_, _| Ok(()))
}

/// Check each material definition, primary model and file-backed glTF buffer against a previously
/// captured dependency snapshot. The callback receives an asset-root-relative
/// path and the exact bounded bytes that the probe preparation consumes.
pub fn prepare_with_model_check(
	root: &Path,
	scene: &SceneData,
	catalog: &AssetCatalog,
	dynamic_keys: &HashSet<EntityKey>,
	mut cancelled: impl FnMut() -> bool,
	mut check_model_file: impl FnMut(&Path, &[u8]) -> Result<(), String>,
) -> Result<OwnedProbeBakeScene, String> {
	check_cancelled(&mut cancelled)?;
	let root = canonical_root(root)?;
	let world = scene.validated_world_matrices()?;
	let indices: HashMap<_, _> = scene
		.entities
		.iter()
		.enumerate()
		.map(|(index, entity)| (&entity.key, index))
		.collect();
	let static_entities = static_hierarchy(scene, &indices, dynamic_keys, &mut cancelled)?;
	let mut order: Vec<_> = (0..scene.entities.len()).collect();
	order.sort_unstable_by_key(|&index| &scene.entities[index].key);
	let records = terrain_asset::prepare_scene_with(scene, |id| {
		check_cancelled(&mut cancelled)?;
		let asset = catalog
			.by_id(id)
			.filter(|asset| asset.kind == AssetKind::TerrainTile)
			.ok_or("Probe bake terrain tile is unavailable")?;
		let (_, tile) = terrain_asset::read(&root, asset)?;
		terrain_asset::validate_layer_assets(catalog, asset, &tile)?;
		Ok((asset.clone(), tile))
	})?;
	let tiles: HashMap<_, _> = records
		.iter()
		.map(|record| (&record.entity_key, record))
		.collect();
	let mut triangles = Vec::new();
	let mut lights = scene.lights.clone();
	let mut models = model::ProbeModels::new(&root, catalog, &mut check_model_file);
	for index in order {
		check_cancelled(&mut cancelled)?;
		if !static_entities[index] {
			continue;
		}
		let entity = &scene.entities[index];
		let matrix = world[index];
		if let Some(light) = entity.light.as_ref().filter(|light| light.enabled) {
			lights.push(light.settings.project(&entity.key, &entity.name, matrix));
		}
		let result = if entity
			.terrain_tile
			.as_ref()
			.is_some_and(|component| component.enabled)
		{
			append_terrain(tiles[&entity.key], &mut triangles, &mut cancelled)
		} else if entity.renderable && entity.has_mesh_component() && entity.water_surface.is_none()
		{
			let (tint, saturation) = models
				.surface(entity)
				.map_err(|error| format!("Probe bake object {}: {error}", entity.key.as_str()))?;
			let faces = models
				.faces(
					entity,
					MAX_PROBE_BAKE_TRIANGLES - triangles.len(),
					&mut cancelled,
				)
				.map_err(|error| format!("Probe bake object {}: {error}", entity.key.as_str()))?;
			reserve_faces(&mut triangles, faces.len())?;
			for (index, face) in faces.iter().enumerate() {
				if index % 256 == 0 {
					check_cancelled(&mut cancelled)?;
				}
				triangles.push(ProbeBakeTriangle {
					vertices: face
						.vertices
						.map(|point| matrix.transform_point3(Vec3::from_array(point)).to_array()),
					albedo: diffuse_albedo(face.albedo, tint, saturation),
				});
			}
			Ok(())
		} else {
			Ok(())
		};
		result.map_err(|error| format!("Probe bake object {}: {error}", entity.key.as_str()))?;
	}
	lights.sort_unstable_by(|a, b| a.key.cmp(&b.key));
	let lights = lights
		.into_iter()
		.map(bake_light)
		.collect::<Result<_, _>>()?;
	let escape_irradiance = scene
		.active_sky()
		.filter(|_| {
			scene
				.environment
				.active_sky
				.as_ref()
				.is_some_and(|key| static_entities[indices[key]])
		})
		.map_or(scene.environment.ambient_linear, |sky| {
			let scale = 0.5 * scene.environment.sky_exposure_ev.exp2();
			std::array::from_fn(|channel| scale * (sky.zenith[channel] + sky.horizon[channel]))
		});
	Ok(OwnedProbeBakeScene {
		triangles,
		lights,
		escape_irradiance,
	})
}

// Match linear albedo saturation in triangle.frag before the diffuse bounce.
fn diffuse_albedo(base: [f32; 3], tint: [f32; 4], saturation: f32) -> [f32; 3] {
	let color: [f32; 3] = std::array::from_fn(|channel| base[channel] * tint[channel]);
	if saturation == 1.0 {
		return color;
	}
	let luminance = color[0] * 0.2126 + color[1] * 0.7152 + color[2] * 0.0722;
	color.map(|channel| luminance * (1.0 - saturation) + channel * saturation)
}

fn static_hierarchy(
	scene: &SceneData,
	indices: &HashMap<&EntityKey, usize>,
	dynamic: &HashSet<EntityKey>,
	cancelled: &mut impl FnMut() -> bool,
) -> Result<Vec<bool>, String> {
	let mut flags = vec![None; scene.entities.len()];
	let mut lineage = Vec::new();
	for index in 0..scene.entities.len() {
		if index % 256 == 0 {
			check_cancelled(cancelled)?;
		}
		let mut parent = Some(index);
		while let Some(index) = parent.filter(|index| flags[*index].is_none()) {
			lineage.push(index);
			parent = scene.entities[index]
				.parent
				.as_ref()
				.map(|key| indices[key]);
		}
		let mut eligible = parent.and_then(|index| flags[index]).unwrap_or(true);
		for index in lineage.drain(..).rev() {
			let entity = &scene.entities[index];
			eligible &= entity.active && !dynamic.contains(&entity.key) && !has_motion(entity);
			flags[index] = Some(eligible);
		}
	}
	Ok(flags
		.into_iter()
		.map(|flag| flag.unwrap_or(false))
		.collect())
}

fn has_motion(entity: &EntityData) -> bool {
	entity
		.character_controller
		.as_ref()
		.is_some_and(|component| component.enabled)
		|| entity
			.player_controller
			.as_ref()
			.is_some_and(|component| component.enabled)
		|| entity
			.animation
			.as_ref()
			.is_some_and(|component| component.enabled)
		|| entity
			.animator
			.as_ref()
			.is_some_and(|component| component.enabled)
		|| entity.scripts.iter().any(|script| script.enabled)
		|| entity
			.native_behaviors
			.iter()
			.any(|behavior| behavior.enabled)
}

fn append_terrain(
	record: &PreparedTerrainTile,
	triangles: &mut Vec<ProbeBakeTriangle>,
	cancelled: &mut impl FnMut() -> bool,
) -> Result<(), String> {
	let tile = &record.tile;
	let rows = tile.rows - 1;
	let columns = tile.columns - 1;
	let faces = (rows as usize)
		.checked_mul(columns as usize)
		.and_then(|cells| cells.checked_mul(2))
		.ok_or("Terrain probe triangle count overflow")?;
	reserve_faces(triangles, faces)?;
	for z in 0..rows {
		check_cancelled(cancelled)?;
		for x in 0..columns {
			let faces = tile
				.cell_triangles(x, z)
				.ok_or("Invalid terrain probe face")?;
			for face in faces {
				let mut vertices = [[0.0; 3]; 3];
				for (vertex, index) in vertices.iter_mut().zip(face) {
					let [x, y, z] = tile
						.sample_position(index % tile.columns, index / tile.columns)
						.ok_or("Invalid terrain probe sample")?;
					*vertex = [
						x + record.position[0],
						y + record.position[1],
						z + record.position[2],
					];
				}
				triangles.push(ProbeBakeTriangle {
					vertices,
					albedo: [1.0; 3],
				});
			}
		}
	}
	Ok(())
}

fn bake_light(light: LightData) -> Result<ProbeBakeLight, String> {
	let LightData {
		kind,
		position,
		direction,
		color,
		intensity,
		range,
		spot,
		..
	} = light;
	let kind = match kind {
		LightKind::Directional => ProbeBakeLightKind::Directional { direction },
		LightKind::Point => ProbeBakeLightKind::Point { position, range },
		LightKind::Spot => {
			let cone = spot.ok_or("Probe Spot light requires a cone")?;
			ProbeBakeLightKind::Spot {
				position,
				direction,
				range,
				inner_angle_degrees: cone.inner_degrees,
				outer_angle_degrees: cone.outer_degrees,
			}
		}
	};
	Ok(ProbeBakeLight {
		kind,
		color,
		intensity,
	})
}

fn reserve_faces(faces: &mut Vec<ProbeBakeTriangle>, additional: usize) -> Result<(), String> {
	let needed = faces
		.len()
		.checked_add(additional)
		.filter(|&count| count <= MAX_PROBE_BAKE_TRIANGLES)
		.ok_or_else(|| {
			format!("Probe bake supports at most {MAX_PROBE_BAKE_TRIANGLES} triangles")
		})?;
	if needed > faces.capacity() {
		let target = (faces.capacity() * 2)
			.max(needed)
			.min(MAX_PROBE_BAKE_TRIANGLES);
		faces
			.try_reserve_exact(target - faces.len())
			.map_err(|error| error.to_string())?;
	}
	Ok(())
}

fn check_cancelled(cancelled: &mut impl FnMut() -> bool) -> Result<(), String> {
	if cancelled() {
		Err("Probe bake cancelled".into())
	} else {
		Ok(())
	}
}

#[cfg(test)]
mod tests;
