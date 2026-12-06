//! Plan reviewed foliage stamps against authored solid surfaces and apply one Undo entry.

use super::{EditorSession, operations};
use crate::{
	EntityKey, SceneData,
	asset_catalog::{AssetCatalog, AssetId, AssetKind, MeshSubassetId},
	collision::{DebugShape, OrientedBoxSurface, debug_shape_with_bounds},
	project::RegionBounds,
	scene_catalog::SceneId,
	scene_data::{ColliderData, EntityData, FoliageInstance},
	world::PreparedTerrainColliders,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

const MAX_INSTANCES: usize = 500;
const MAX_MODELS: usize = 8;
const MAX_SURFACE_VISITS: usize = 2_000_000;
const MAX_COORDINATE: f32 = 1_000_000.0;
const MAX_RADIUS_METRES: f32 = 1000.0;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct FoliageDraft {
	pub scene_id: SceneId,
	pub center_xz: [f32; 2],
	pub radius_metres: f32,
	#[serde(default)]
	pub surface: FoliageSurface,
	pub operation: FoliageOperation,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FoliageSurface {
	min_y: f32,
	max_y: f32,
	layers: u32,
}

impl Default for FoliageSurface {
	fn default() -> Self {
		Self {
			min_y: -MAX_COORDINATE,
			max_y: MAX_COORDINATE,
			layers: u32::MAX,
		}
	}
}

impl FoliageSurface {
	pub(super) fn filtered([min_y, max_y]: [f32; 2], layers: u32) -> Self {
		Self { min_y, max_y, layers }
	}
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum FoliageOperation {
	Paint {
		seed: u32,
		count: u16,
		minimum_spacing_metres: f32,
		scale_range: [f32; 2],
		yaw_range_degrees: [f32; 2],
		palette: Vec<FoliagePaletteItem>,
		trunk_collider: bool,
	},
	Erase,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FoliagePaletteItem {
	pub asset_id: AssetId,
	mesh_index: Option<usize>,
	weight: f32,
}

#[derive(Debug, Serialize)]
pub struct FoliagePlan {
	pub scene_id: SceneId,
	pub placements: Vec<FoliagePlacement>,
	pub removals: Vec<FoliageRemoval>,
	pub rejected: usize,
	#[serde(skip)]
	models: Vec<FoliageModel>,
	#[serde(skip)]
	seed: u32,
	#[serde(skip)]
	trunk_collider: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct FoliagePlacement {
	pub position: [f32; 3],
	pub asset_id: AssetId,
	pub mesh_index: usize,
	pub scale: f32,
	pub yaw_radians: f32,
	#[serde(skip)]
	model: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct FoliageRemoval {
	pub object_key: EntityKey,
	pub display_name: String,
	pub position: [f32; 3],
}

#[derive(Debug)]
struct FoliageModel {
	id: AssetId,
	path: String,
	name: String,
	index: usize,
	mesh: Option<MeshSubassetId>,
	weight: f32,
}

pub(super) struct Spacing {
	distance: f32,
	points: HashMap<(i64, i64), Vec<[f32; 2]>>,
}

pub(super) struct Ground {
	shapes: Vec<GroundCollider>,
	terrain: HashMap<usize, GroundTerrain>,
	remaining: usize,
}

struct GroundCollider {
	shape: DebugShape,
	layers: u32,
	oriented_box: Option<OrientedBoxSurface>,
}

struct GroundTerrain {
	surface: crate::collision::TerrainSurface,
	revision: Option<AssetId>,
}

pub(super) struct GroundSurface<'a> {
	pub height: f32,
	pub slope_degrees: f32,
	pub terrain_revision: Option<&'a AssetId>,
	layers: u32,
}

impl FoliageDraft {
	pub fn paint_assets(&self) -> Result<&[FoliagePaletteItem], String> {
		match &self.operation {
			FoliageOperation::Paint { palette, .. } if palette.len() <= MAX_MODELS => Ok(palette),
			FoliageOperation::Paint { .. } => {
				Err("Choose 1–8 model variants for the foliage brush".into())
			}
			FoliageOperation::Erase => Ok(&[]),
		}
	}

	fn validate(&self) -> Result<(), String> {
		if !self
			.center_xz
			.into_iter()
			.all(|v| (-MAX_COORDINATE..=MAX_COORDINATE).contains(&v))
			|| !(0.01..=MAX_RADIUS_METRES).contains(&self.radius_metres)
		{
			return Err("Choose a finite, supported brush center and radius".into());
		}
		if matches!(self.operation, FoliageOperation::Paint { .. })
			&& (!(-MAX_COORDINATE..self.surface.max_y).contains(&self.surface.min_y)
			|| self.surface.max_y > MAX_COORDINATE
			|| self.surface.layers == 0)
		{
			return Err("Choose a nonempty surface height range and collision layer mask".into());
		}
		Ok(())
	}

	fn contains(&self, point: [f32; 2]) -> bool {
		distance_squared(self.center_xz, point) <= self.radius_metres * self.radius_metres
	}
}

impl EditorSession {
	pub fn preview_foliage(
		&self,
		expected_revision: u64,
		draft: &FoliageDraft,
		catalog: &AssetCatalog,
	) -> Result<FoliagePlan, String> {
		self.require_edit()?;
		self.require_no_transaction()?;
		if expected_revision != self.revision() || draft.scene_id != self.active_scene_id {
			return Err("The scene changed before preparing the foliage brush".into());
		}
		draft.validate()?;
		let region = self
			.project
			.world_regions
			.iter()
			.find(|region| region.scene == draft.scene_id);
		let bounds = region.map(|region| region.bounds);
		let mut plan = FoliagePlan {
			scene_id: draft.scene_id.clone(),
			placements: Vec::new(),
			removals: Vec::new(),
			rejected: 0,
			models: Vec::new(),
			seed: 0,
			trunk_collider: false,
		};
		match &draft.operation {
			FoliageOperation::Paint {
				seed,
				count,
				minimum_spacing_metres,
				scale_range,
				yaw_range_degrees,
				palette,
				trunk_collider,
			} => {
				let count = usize::from(*count);
				if !(1..=MAX_INSTANCES).contains(&count)
					|| !(0.01..=MAX_RADIUS_METRES).contains(minimum_spacing_metres)
					|| !valid_range(*scale_range, 0.01, 100.0)
					|| !valid_range(*yaw_range_degrees, -360.0, 360.0)
				{
					return Err(
						"Choose 1–500 placements and finite spacing, scale, and yaw ranges".into(),
					);
				}
				plan.models = resolve_palette(catalog, palette)?;
				plan.seed = *seed;
				plan.trunk_collider = *trunk_collider;
				let remaining = region
					.map_or(crate::scene_data::MAX_SCENE_ENTITIES, |_| {
						crate::project::WorldRegion::MAX_ENTITIES
					})
					.saturating_sub(self.data.entities.len());
				if count > remaining {
					return Err(format!(
						"This scene has room for {remaining} more foliage objects"
					));
				}
				let terrain = self.prepare_terrain_colliders(&draft.scene_id, &self.data)?;
				let mut ground = Ground::new(&self.data, draft, &terrain)?;
				if let Some(region) = region {
					let world = self.scene_document(&region.world)?;
					let terrain = self.prepare_terrain_colliders(&region.world, &world)?;
					ground.extend(&world, draft, &terrain)?;
				}
				let mut spacing = Spacing::new(*minimum_spacing_metres);
				for (entity, matrix) in self.data.entities.iter().zip(self.data.world_matrices()?) {
					if entity.foliage_instance.is_some()
						|| plan
						.models
						.iter()
						.any(|model| entity.asset_id.as_ref() == Some(&model.id))
					{
						let center = matrix.w_axis;
						spacing.insert([center.x, center.z]);
					}
				}
				let mut random = u64::from(*seed);
				let total_weight: f32 = plan.models.iter().map(|model| model.weight).sum();
				for _ in 0..count * 16 {
					if plan.placements.len() == count {
						break;
					}
					let angle = sample(&mut random) * std::f32::consts::TAU;
					let radius = draft.radius_metres * sample(&mut random).sqrt();
					let point = [
						draft.center_xz[0] + radius * angle.cos(),
						draft.center_xz[1] + radius * angle.sin(),
					];
					if !inside_xz(bounds, point) || !spacing.is_clear(point) {
						continue;
					}
					let Some(y) = ground.highest(point, draft.surface, bounds)? else {
						continue;
					};
					let mut ticket = sample(&mut random) * total_weight;
					let model = plan
						.models
						.iter()
						.position(|model| {
							ticket -= model.weight;
							ticket < 0.0
						})
						.unwrap_or(plan.models.len() - 1);
					plan.placements.push(FoliagePlacement {
						position: [point[0], y, point[1]],
						asset_id: plan.models[model].id.clone(),
						mesh_index: plan.models[model].index,
						scale: lerp(*scale_range, sample(&mut random)),
						yaw_radians: lerp(*yaw_range_degrees, sample(&mut random)).to_radians(),
						model,
					});
					spacing.insert(point);
				}
				if plan.placements.is_empty() {
					return Err(
						"No foliage fits here. Check the solid surface, brush bounds, and spacing"
							.into(),
					);
				}
				plan.rejected = count - plan.placements.len();
			}
			FoliageOperation::Erase => {
				let protected: HashSet<_> = self
					.data
					.entities
					.iter()
					.flat_map(|entity| {
						entity
							.parent
							.iter()
							.chain(entity.linked_prefab.iter().flat_map(|link| {
								std::iter::once(&entity.key).chain(link.entity_map.values())
							}))
					})
					.collect();
				for (entity, matrix) in self.data.entities.iter().zip(self.data.world_matrices()?) {
					let p = matrix.w_axis;
					if entity.foliage_instance.is_none()
						|| !draft.contains([p.x, p.z])
						|| !inside_xz(bounds, [p.x, p.z])
					{
						continue;
					}
					if protected.contains(&entity.key) || plan.removals.len() == MAX_INSTANCES {
						plan.rejected += 1;
						continue;
					}
					plan.removals.push(FoliageRemoval {
						object_key: entity.key.clone(),
						display_name: entity.name.clone(),
						position: [p.x, p.y, p.z],
					});
				}
			}
		}
		Ok(plan)
	}

	pub(crate) fn apply_foliage(
		&mut self,
		expected_revision: u64,
		plan: FoliagePlan,
	) -> Result<(), String> {
		self.require_edit()?;
		self.require_no_transaction()?;
		if expected_revision != self.revision() || plan.scene_id != self.active_scene_id {
			return Err("The scene changed after the foliage preview".into());
		}
		let mut next = (*self.data).clone();
		let mut selection = self.selection.clone();
		let label = if plan.removals.is_empty() {
			let mut retained = self.retained_entity_keys();
			for placement in plan.placements {
				let model = &plan.models[placement.model];
				let key = loop {
					let key = EntityKey::generate();
					if retained.insert(key.clone()) {
						break key;
					}
				};
				let mut entity = EntityData::new(key, model.name.clone(), model.path.clone())
					.with_asset_id(Some(model.id.clone()))
					.with_mesh_index(Some(model.index))
					.with_mesh_id(model.mesh.clone());
				entity.transform.position = placement.position;
				entity.transform.rotation[1] = placement.yaw_radians;
				entity.transform.scale = [placement.scale; 3];
				entity.foliage_instance = Some(FoliageInstance { seed: plan.seed });
				if plan.trunk_collider {
					entity.collider = Some(ColliderData::Box {
						half_extents: [0.25, 1.2, 0.25],
						offset: [0.0, 1.2, 0.0],
						interaction: Default::default(),
					});
				} else {
					entity.collision_enabled = false;
				}
				next.entities.push(entity);
			}
			"Paint foliage"
		} else {
			let mut remove: Vec<_> = plan
				.removals
				.into_iter()
				.map(|item| item.object_key)
				.collect();
			selection.retain(|key| !remove.contains(key));
			operations::apply(
				&mut next,
				&mut remove,
				&self.snap,
				&self.bounds,
				crate::command::EditorCommandDto::DeleteSelection,
			)?;
			"Erase foliage"
		};
		self.commit(next, selection, label)
	}
}

impl Spacing {
	pub(super) fn new(distance: f32) -> Self {
		Self {
			distance,
			points: HashMap::new(),
		}
	}

	fn key(&self, [x, z]: [f32; 2]) -> (i64, i64) {
		(
			(x / self.distance).floor() as i64,
			(z / self.distance).floor() as i64,
		)
	}

	pub(super) fn insert(&mut self, point: [f32; 2]) {
		self.points.entry(self.key(point)).or_default().push(point);
	}

	fn is_clear(&self, point: [f32; 2]) -> bool {
		let (x, z) = self.key(point);
		((x - 1)..=(x + 1)).all(|x| {
			((z - 1)..=(z + 1)).all(|z| {
				self.points.get(&(x, z)).is_none_or(|points| {
					points.iter().all(|&prior| {
						distance_squared(point, prior) >= self.distance * self.distance
					})
				})
			})
		})
	}

	pub(super) fn is_clear_with_budget(
		&self,
		point: [f32; 2],
		remaining: &mut usize,
	) -> Result<bool, String> {
		let (x, z) = self.key(point);
		let minimum = self.distance * self.distance;
		for x in (x - 1)..=(x + 1) {
			for z in (z - 1)..=(z + 1) {
				let Some(points) = self.points.get(&(x, z)) else {
					continue;
				};
				*remaining = remaining.checked_sub(points.len())
					.ok_or("Biome preview exceeded its spacing query budget")?;
				if points.iter().any(|&prior| distance_squared(point, prior) < minimum) {
					return Ok(false);
				}
			}
		}
		Ok(true)
	}
}

impl Ground {
	pub(super) fn new(
		data: &SceneData,
		draft: &FoliageDraft,
		terrain: &PreparedTerrainColliders,
	) -> Result<Self, String> {
		let mut result = Self {
			shapes: Vec::new(),
			terrain: HashMap::new(),
			remaining: MAX_SURFACE_VISITS,
		};
		result.extend(data, draft, terrain)?;
		Ok(result)
	}

	pub(super) fn extend(
		&mut self,
		data: &SceneData,
		draft: &FoliageDraft,
		terrain: &PreparedTerrainColliders,
	) -> Result<(), String> {
		let active = if data.entities.iter().any(|entity| !entity.active) {
			let mut copy = data.clone();
			copy.project_runtime_activation();
			Some(copy)
		} else {
			None
		};
		let data = active.as_ref().unwrap_or(data);
		terrain.validate_for_scene(data)?;
		for (entity, matrix) in data.entities.iter().zip(data.world_matrices()?) {
			let Some((collider, prepared_bounds)) =
				terrain.collider_and_bounds(entity).filter(|(collider, _)| {
					let layer = collider.interaction();
					entity.collision_enabled
						&& entity.active
						&& !matches!(collider, ColliderData::ParticleSurface(_))
						&& !layer.sensor
						&& layer.layers & draft.surface.layers != 0
						&& entity.foliage_instance.is_none()
						&& entity.character_controller.is_none()
				})
			else {
				continue;
			};
			let shape = debug_shape_with_bounds(&entity.key, collider, prepared_bounds, matrix)?;
			let (min, max) = shape_bounds(&shape);
			if (min[0]..=max[0]).contains(&draft.center_xz[0])
				|| axis_distance(draft.center_xz[0], min[0], max[0]) <= draft.radius_metres
			{
				if axis_distance(draft.center_xz[1], min[2], max[2]) <= draft.radius_metres {
					if let ColliderData::Heightfield(grid) = collider {
						self.terrain.insert(
							self.shapes.len(),
							GroundTerrain {
								surface: crate::collision::TerrainSurface::new(grid, matrix)?,
								revision: entity.terrain_tile.as_ref().map(|tile| tile.settings.asset_id.clone()),
							},
						);
					}
					self.shapes.push(GroundCollider {
						shape,
						layers: collider.interaction().layers,
						oriented_box: match collider {
							ColliderData::OrientedBox { .. } => Some(OrientedBoxSurface::new(collider, matrix)?),
							_ => None,
						},
					});
				}
			}
		}
		Ok(())
	}

	pub(super) fn highest(
		&mut self,
		point: [f32; 2],
		surface: FoliageSurface,
		bounds: Option<RegionBounds>,
	) -> Result<Option<f32>, String> {
		self.remaining = self
			.remaining
			.checked_sub(self.shapes.len())
			.ok_or("Foliage preview exceeded the surface query budget. Use a smaller brush")?;
		Ok(self.highest_hit(point, surface, bounds, false, false).map(|hit| hit.height))
	}

	pub(super) fn highest_surface(
		&self,
		point: [f32; 2],
		surface: FoliageSurface,
		bounds: Option<RegionBounds>,
		remaining: &mut usize,
		check_top_support: bool,
	) -> Result<Option<GroundSurface<'_>>, String> {
		*remaining = remaining.checked_sub(self.shapes.len())
			.ok_or("Biome preview exceeded its surface query budget")?;
		let best = self.highest_hit(point, surface, bounds, true, check_top_support);
		Ok(best.filter(|hit| {
			hit.layers & surface.layers != 0
				&& (surface.min_y..=surface.max_y).contains(&hit.height)
				&& bounds.is_none_or(|bounds| (bounds.min[1]..=bounds.max[1]).contains(&hit.height))
		}))
	}

	fn highest_hit(
		&self,
		point: [f32; 2],
		surface: FoliageSurface,
		bounds: Option<RegionBounds>,
		with_slope: bool,
		check_top_support: bool,
	) -> Option<GroundSurface<'_>> {
		self.shapes.iter().enumerate().filter_map(|(index, collider)| {
			let (min, max) = shape_bounds(&collider.shape);
			if !(min[0]..=max[0]).contains(&point[0]) || !(min[2]..=max[2]).contains(&point[1]) {
				return None;
			}
			let mut terrain_revision = None;
			let (height, slope_degrees) = match &collider.shape {
				DebugShape::Heightfield { .. } => {
					let terrain = self.terrain.get(&index)?;
					terrain_revision = terrain.revision.as_ref();
					if with_slope {
						terrain.surface.height_and_slope(point[0], point[1])?
					} else {
						(terrain.surface.height(point[0], point[1])?, 0.0)
					}
				}
				DebugShape::ParticleSurface { .. } | DebugShape::Compound { .. }
				| DebugShape::ConvexHull { .. } | DebugShape::StaticTriMesh { .. } => return None,
				DebugShape::OrientedBox { .. } => {
					collider.oriented_box.as_ref()?.height_and_slope(point[0], point[1])?
				}
				DebugShape::Box { .. } => (max[1], 0.0),
				DebugShape::Sphere { center, radius, .. } => {
					let size = radius * radius - distance_squared(point, [center[0], center[2]]);
					if size < 0.0 {
						return None;
					}
					let above = size.sqrt();
					let slope = if with_slope { (above / radius).clamp(0.0, 1.0).acos().to_degrees() } else { 0.0 };
					(center[1] + above, slope)
				}
			};
			(check_top_support || ((surface.min_y..=surface.max_y).contains(&height)
				&& bounds.is_none_or(|bounds| (bounds.min[1]..=bounds.max[1]).contains(&height))))
				.then_some(GroundSurface {
					height,
					slope_degrees,
					terrain_revision,
					layers: collider.layers,
				})
		}).reduce(|best, next| {
			if next.height > best.height
				|| (with_slope && next.height == best.height
					&& best.terrain_revision.is_some() && next.terrain_revision.is_none())
			{
				next
			} else {
				best
			}
		})
	}
}

fn axis_distance(value: f32, min: f32, max: f32) -> f32 {
	(min - value).max(0.0).max(value - max)
}

fn shape_bounds(shape: &DebugShape) -> ([f32; 3], [f32; 3]) {
	match shape {
		DebugShape::Box { min, max, .. }
		| DebugShape::OrientedBox { min, max, .. }
		| DebugShape::Compound { min, max, .. }
		| DebugShape::ConvexHull { min, max, .. }
		| DebugShape::StaticTriMesh { min, max, .. }
		| DebugShape::Sphere { min, max, .. }
		| DebugShape::Heightfield { min, max, .. }
		| DebugShape::ParticleSurface { min, max, .. } => (*min, *max),
	}
}

fn resolve_palette(
	catalog: &AssetCatalog,
	palette: &[FoliagePaletteItem],
) -> Result<Vec<FoliageModel>, String> {
	if !(1..=MAX_MODELS).contains(&palette.len()) {
		return Err("Choose 1–8 model variants for the foliage brush".into());
	}
	let mut used = HashSet::new();
	palette
		.iter()
		.map(|item| {
			let asset = catalog
				.by_id(&item.asset_id)
				.filter(|asset| asset.kind == AssetKind::Model)
				.ok_or("A foliage palette model is missing from the project asset catalog")?;
			let index = item.mesh_index.unwrap_or(0);
			let mesh = asset
				.meshes
				.iter()
				.find(|mesh| mesh.index == index)
				.ok_or("A foliage palette mesh no longer exists in its model")?;
			if !(0.001..=1000.0).contains(&item.weight) || !used.insert((&asset.id, index)) {
				return Err("Choose distinct foliage meshes with positive finite weights".into());
			}
			Ok(FoliageModel {
				id: asset.id.clone(),
				path: asset.path.clone(),
				name: if mesh.name.trim().is_empty() {
					"Foliage".into()
				} else {
					mesh.name.clone()
				},
				index,
				mesh: mesh.identity.as_ref().map(|identity| identity.id.clone()),
				weight: item.weight,
			})
		})
		.collect()
}

fn inside_xz(bounds: Option<RegionBounds>, point: [f32; 2]) -> bool {
	bounds.is_none_or(|bounds| {
		(bounds.min[0]..bounds.max[0]).contains(&point[0])
			&& (bounds.min[2]..bounds.max[2]).contains(&point[1])
	})
}

fn distance_squared([ax, az]: [f32; 2], [bx, bz]: [f32; 2]) -> f32 {
	(ax - bx).powi(2) + (az - bz).powi(2)
}

fn valid_range([min, max]: [f32; 2], low: f32, high: f32) -> bool {
	(low..=high).contains(&min) && (min..=high).contains(&max)
}

fn lerp([low, high]: [f32; 2], weight: f32) -> f32 {
	low + (high - low) * weight
}

fn sample(state: &mut u64) -> f32 {
	*state = state
		.wrapping_mul(6364136223846793005)
		.wrapping_add(1442695040888963407);
	(*state >> 40) as f32 / 16777216.0
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::{
		Engine,
		asset_catalog::{MeshSignature, PersistentAsset},
		command::{EditorCommandDto as Command, EditorCommandRequest},
		project::{ProjectData, WorldGridCell, WorldGridDraft},
	};

	#[test]
	fn previews_and_erases_only_owned_foliage_in_one_cell_and_one_undo() {
		let world = SceneId::new("base").unwrap();
		let mut document = WorldGridCell {
			scene_id: world.clone(),
			asset_path: "scenes/base.json".into(),
			bounds: RegionBounds {
				min: [-500.; 3],
				max: [500.; 3],
			},
		}
			.blank_scene()
			.unwrap();
		let floor = &mut document.entities[0];
		floor.transform.position = [0., -1., 0.];
		floor.collision_enabled = true;
		floor.collider = Some(ColliderData::Box {
			half_extents: [500., 1., 500.],
			offset: [0.; 3],
			interaction: Default::default(),
		});
		let project =
			ProjectData::for_scene_with_id("Forest", world.clone(), "scenes/base.json", &document)
				.unwrap();
		let mut engine = Engine::new(document, project).unwrap();
		engine
			.apply_world_grid(
				0,
				&WorldGridDraft {
					world,
					origin_xz: [0.; 2],
					cell_size_metres: 250.,
					columns: 1,
					rows: 1,
					min_y: -30.,
					max_y: 300.,
					preload_distance: 70.,
					release_distance: 90.,
				},
			)
			.unwrap();
		let scene_id = engine.session().project().world_regions[0].scene.clone();
		let execute = |engine: &mut Engine, command| {
			let expected_revision = engine.session().revision();
			engine
				.execute(EditorCommandRequest {
					expected_revision,
					command,
				})
				.unwrap();
		};
		execute(
			&mut engine,
			Command::SwitchScene {
				scene_id: scene_id.clone(),
			},
		);
		let model = AssetId::generate();
		let catalog = AssetCatalog {
			assets: vec![PersistentAsset {
				id: model.clone(),
				path: "models/oak.glb".into(),
				kind: AssetKind::Model,
				aliases: Vec::new(),
				revision: 1,
				fingerprint: "0".repeat(64),
				bytes: 1024,
				source_path: None,
				meshes: vec![MeshSignature {
					index: 0,
					name: "Oak".into(),
					primitives: 1,
					identity: None,
				}],
				dependencies: Vec::new(),
			}],
			..Default::default()
		};
		let mut draft = FoliageDraft {
			scene_id,
			center_xz: [105., 123.],
			radius_metres: 120.,
			surface: FoliageSurface::default(),
			operation: FoliageOperation::Paint {
				seed: 22,
				count: 500,
				minimum_spacing_metres: 3.,
				scale_range: [0.9, 1.1],
				yaw_range_degrees: [-90., 90.],
				palette: vec![FoliagePaletteItem {
					asset_id: model,
					mesh_index: None,
					weight: 1.,
				}],
				trunk_collider: true,
			},
		};
		let rev = engine.session().revision();
		let plan = engine
			.session()
			.preview_foliage(rev, &draft, &catalog)
			.unwrap();
		assert_eq!(plan.placements.len(), 500);
		assert!(plan.placements.iter().all(|item| {
			let [x, y, z] = item.position;
			y == 0. && (0.0..250.).contains(&x) && (0.0..250.).contains(&z)
		}));
		assert_eq!(
			serde_json::to_vec(&plan).unwrap(),
			serde_json::to_vec(
				&engine
					.session()
					.preview_foliage(rev, &draft, &catalog)
					.unwrap(),
			)
				.unwrap()
		);

		engine.apply_foliage(rev, plan).unwrap();
		let authored = engine.session().authored_document();
		assert_eq!(authored.entities.len(), 501);
		let serialized = authored.to_json().unwrap();
		let reopened = SceneData::from_json(&serialized).unwrap();
		assert_eq!(reopened.entities.len(), authored.entities.len());
		for (saved, draft) in reopened.entities.iter().zip(&authored.entities) {
			assert_eq!(saved.key, draft.key);
			assert_eq!(saved.transform, draft.transform);
			assert_eq!(saved.foliage_instance, draft.foliage_instance);
			assert_eq!(saved.collider, draft.collider);
			assert_eq!(saved.asset_id, draft.asset_id);
			assert_eq!(saved.mesh_index, draft.mesh_index);
			assert_eq!(saved.model_path, draft.model_path);
		}
		assert!(
			reopened
				.entities
				.iter()
				.skip(1)
				.all(|entity| entity.foliage_instance.is_some())
		);
		draft.operation = FoliageOperation::Erase;
		let rev = engine.session().revision();
		let erase = engine
			.session()
			.preview_foliage(rev, &draft, &catalog)
			.unwrap();
		assert_eq!(erase.removals.len(), 500);
		engine.apply_foliage(rev, erase).unwrap();
		assert_eq!(engine.session().authored_document().entities.len(), 1);
		execute(&mut engine, Command::Undo);
		assert_eq!(
			engine.session().authored_document().entities,
			authored.entities
		);
		execute(&mut engine, Command::Undo);
		assert_eq!(engine.session().authored_document().entities.len(), 1);
	}
}
