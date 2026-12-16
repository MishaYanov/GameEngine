//! Deterministic biome regeneration across an authored area or selected world cells.

use std::{
	collections::{HashMap, HashSet},
	sync::Arc,
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{
	EditorSession,
	foliage::{FoliageDraft, FoliageOperation, FoliageSurface, Ground, Spacing},
	world_edit::protected_entities,
};
use crate::{
	EntityKey,
	asset_catalog::{AssetCatalog, AssetId, AssetKind, MeshSubassetId},
	biome::{
		BiomeAssignment, BiomeExclusionArea, BiomeMoisture, BiomeProvenance, BiomeRule,
		MAX_BIOME_EXCLUSION_AREAS,
	},
	project::{ProjectData, RegionBounds, WorldRegion},
	scene_catalog::SceneId,
	scene_data::{EntityData, FoliageInstance, MAX_SCENE_ENTITIES, SceneData, TransformData},
	world::{PreparedTerrainColliders, TerrainColliderResolver},
};

const MAX_SELECTED_REGIONS: usize = 16;
const MAX_SOURCE_REGIONS: usize = 64;
const MAX_SOURCE_ENTITIES: usize = 180_000;
const MAX_GENERATED_PER_EDIT: usize = 2000;
const MAX_SURFACE_VISITS: usize = 8_000_000;
const MAX_SPACING_VISITS: usize = 2_000_000;
const MAX_BIOME_COORDINATE: f32 = 10_000_000.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BiomeRegenerationDraft {
	pub world: SceneId,
	/// Empty selects one area in the open world instead of whole cells.
	#[serde(default, deserialize_with = "read_cells")]
	pub cell_ids: Vec<SceneId>,
	pub bounds: Option<RegionBounds>,
	pub rule_revision: AssetId,
	pub drainage: Option<AssetId>,
	#[serde(default, deserialize_with = "read_exclusion_areas")]
	pub exclusion_areas: Option<Vec<BiomeExclusionArea>>,
}

fn read_cells<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<SceneId>, D::Error> {
	read_bounded_list::<D, SceneId, MAX_SELECTED_REGIONS>(deserializer)
}

fn read_exclusion_areas<'de, D: serde::Deserializer<'de>>(
	deserializer: D,
) -> Result<Option<Vec<BiomeExclusionArea>>, D::Error> {
	#[derive(Deserialize)]
	#[serde(transparent)]
	struct Areas(#[serde(deserialize_with = "read_areas")] Vec<BiomeExclusionArea>);
	fn read_areas<'de, D: serde::Deserializer<'de>>(
		deserializer: D,
	) -> Result<Vec<BiomeExclusionArea>, D::Error> {
		read_bounded_list::<D, BiomeExclusionArea, MAX_BIOME_EXCLUSION_AREAS>(deserializer)
	}
	Option::<Areas>::deserialize(deserializer).map(|entries| entries.map(|entries| entries.0))
}

fn read_bounded_list<'de, D, T, const LIMIT: usize>(deserializer: D) -> Result<Vec<T>, D::Error>
where
	D: serde::Deserializer<'de>,
	T: Deserialize<'de>,
{
	struct List<T, const LIMIT: usize>(std::marker::PhantomData<T>);
	impl<'de, T: Deserialize<'de>, const LIMIT: usize> serde::de::Visitor<'de> for List<T, LIMIT> {
		type Value = Vec<T>;

		fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
			write!(formatter, "at most {LIMIT} biome request entries")
		}

		fn visit_seq<A: serde::de::SeqAccess<'de>>(
			self,
			mut source: A,
		) -> Result<Self::Value, A::Error> {
			let mut entries = Vec::new();
			while let Some(item) = source.next_element()? {
				if entries.len() >= LIMIT {
					return Err(serde::de::Error::custom(format!(
						"Too many biome request entries (limit {LIMIT})"
					)));
				}
				entries.push(item);
			}
			Ok(entries)
		}
	}
	deserializer.deserialize_seq(List::<T, LIMIT>(std::marker::PhantomData))
}

#[derive(Debug, Serialize)]
pub struct BiomePlan {
	revision: u64,
	world: SceneId,
	rule_seed: u32,
	#[serde(skip)]
	source_project: Arc<ProjectData>,
	#[serde(skip)]
	source_documents: Vec<(SceneId, Arc<SceneData>)>,
	cells: Vec<BiomeCellPlan>,
	surface_checks: usize,
	spacing_checks: usize,
	#[serde(skip)]
	assignments: Vec<BiomeAssignment>,
	#[serde(skip)]
	models: Vec<BiomeModel>,
}

impl BiomePlan {
	pub fn cells(&self) -> &[BiomeCellPlan] {
		&self.cells
	}

	pub fn surface_checks(&self) -> usize {
		self.surface_checks
	}

	pub fn spacing_checks(&self) -> usize {
		self.spacing_checks
	}
}

#[derive(Debug, Serialize)]
pub struct BiomeCellPlan {
	pub scene_id: SceneId,
	pub placements: Vec<BiomePlacement>,
	pub removals: Vec<EntityKey>,
	pub considered: usize,
	pub rejected: usize,
}

#[derive(Debug, Serialize)]
pub struct BiomePlacement {
	pub key: EntityKey,
	pub candidate: u32,
	pub position: [f32; 3],
	pub asset_id: AssetId,
	pub mesh_id: MeshSubassetId,
	pub scale: f32,
	pub yaw_radians: f32,
	#[serde(skip)]
	palette_index: usize,
}

#[derive(Debug)]
struct BiomeModel {
	path: String,
	spacing_paths: Vec<String>,
	name: String,
	mesh_index: usize,
}

/// Immutable planning input captured from one editor revision.
pub struct BiomePlanningSnapshot {
	revision: u64,
	world: SceneId,
	project: Arc<ProjectData>,
	world_document: Arc<SceneData>,
	regions: HashMap<SceneId, Arc<SceneData>>,
	terrain_resolver: Option<TerrainColliderResolver>,
}

impl EditorSession {
	pub fn capture_biome(
		&self,
		expected_revision: u64,
		world: &SceneId,
	) -> Result<BiomePlanningSnapshot, String> {
		self.check_biome_scope(expected_revision, world)?;
		let regions = self
			.project
			.regions_for(world)
			.filter_map(|region| {
				self.scene_document(&region.scene)
					.ok()
					.map(|document| (region.scene.clone(), document))
			})
			.collect();
		Ok(BiomePlanningSnapshot {
			revision: expected_revision,
			world: world.clone(),
			project: Arc::clone(&self.project),
			world_document: self.scene_document(world)?,
			regions,
			terrain_resolver: self.terrain_collider_resolver.clone(),
		})
	}

	pub fn preview_biome(
		&self,
		expected_revision: u64,
		draft: &BiomeRegenerationDraft,
		rule: &BiomeRule,
		catalog: &AssetCatalog,
		moisture: Option<&BiomeMoisture<'_>>,
	) -> Result<BiomePlan, String> {
		self.capture_biome(expected_revision, &draft.world)?
			.preview(draft, rule, catalog, moisture, None)
	}
}

impl BiomePlanningSnapshot {
	pub fn world_document(&self) -> &Arc<SceneData> {
		&self.world_document
	}

	pub fn preview(
		&self,
		draft: &BiomeRegenerationDraft,
		rule: &BiomeRule,
		catalog: &AssetCatalog,
		moisture: Option<&BiomeMoisture<'_>>,
		prepared_world_terrain: Option<&PreparedTerrainColliders>,
	) -> Result<BiomePlan, String> {
		if draft.world != self.world {
			return Err("Biome preview belongs to another world".into());
		}
		rule.validate()?;
		if rule.moisture.is_some() != moisture.is_some()
			|| moisture.is_some() != draft.drainage.is_some()
		{
			return Err(
				"A moisture filter requires compatible drainage for these terrain revisions".into(),
			);
		}
		let models = resolve_biome_palette(rule, catalog)?;
		let assignments = self.biome_generation_assignments(draft, rule)?;
		let targets: HashMap<_, _> = assignments
			.iter()
			.map(|assignment| (&assignment.scene_id, assignment.bounds))
			.collect();
		let candidate_total = assignments.iter().try_fold(0usize, |total, assignment| {
			let (count, _) = rule.candidates(&assignment.scene_id, assignment.bounds)?;
			Ok::<_, String>(total + count)
		})?;
		if candidate_total > MAX_GENERATED_PER_EDIT {
			return Err(format!(
				"Regenerate at most {MAX_GENERATED_PER_EDIT} foliage placements at a time"
			));
		}
		let selected_bounds = assignments
			.iter()
			.map(|assignment| assignment.bounds)
			.reduce(union_bounds)
			.ok_or("Biome requires a generation area")?;
		let mut regions: Vec<_> = self
			.project
			.regions_for(&draft.world)
			.filter(|region| {
				assignments.iter().any(|assignment| {
					overlaps_xz(
						assignment.bounds,
						region.bounds,
						rule.minimum_spacing_metres,
					)
				})
			})
			.map(|region| region.scene.clone())
			.collect();
		regions.sort_unstable_by(|left, right| left.as_str().cmp(right.as_str()));
		if regions.len() > MAX_SOURCE_REGIONS {
			return Err(format!(
				"Biome preview reaches more than {MAX_SOURCE_REGIONS} world cells"
			));
		}
		regions.insert(0, draft.world.clone());

		let mut ground_draft = ground_filter(&draft.world, selected_bounds, rule);
		let surface = ground_draft.surface;
		if moisture.is_some() {
			// Find the physical top surface first. A rejected bridge must still
			// occlude wet ground beneath it, even if its layer is outside the rule.
			ground_draft.surface = FoliageSurface::default();
		}
		let mut ground = None;
		let mut spacing = Spacing::new(rule.minimum_spacing_metres);
		let mut existing = HashMap::new();
		let mut source_count = 0usize;
		let mut source_documents = Vec::new();
		for scene_id in regions {
			let world = scene_id == self.world;
			let scene = if world {
				&self.world_document
			} else {
				self.regions
					.get(&scene_id)
					.ok_or("Biome cell has no retained document")?
			};
			source_count = source_count.saturating_add(scene.entities.len());
			if source_count > MAX_SOURCE_ENTITIES {
				return Err("Biome preview exceeds its inspected scene entity budget".into());
			}
			let terrain = match prepared_world_terrain.filter(|_| world) {
				Some(terrain) => terrain.clone(),
				None => PreparedTerrainColliders::resolve(
					self.terrain_resolver.as_ref(),
					&scene_id,
					scene,
				)?,
			};
			if let Some(moisture) = moisture.filter(|_| world) {
				let active = scene
					.entities
					.iter()
					.filter(|entity| entity.active && entity.collision_enabled)
					.filter_map(|entity| entity.terrain_tile.as_ref().filter(|tile| tile.enabled))
					.map(|tile| &tile.settings.asset_id)
					.collect::<HashSet<_>>();
				if moisture.source_revisions().any(|id| !active.contains(id)) {
					return Err(
						"Biome moisture requires active terrain for every drainage source".into(),
					);
				}
			}
			if let Some(surfaces) = &mut ground {
				Ground::extend(surfaces, scene, &ground_draft, &terrain)?;
			} else {
				ground = Some(Ground::new(scene, &ground_draft, &terrain)?);
			}
			let candidates = collect_existing(
				(&scene_id, scene),
				&self.project,
				targets.get(&scene_id).copied(),
				selected_bounds,
				rule,
				&models,
				&mut spacing,
			)?;
			if let Some(candidates) = candidates {
				existing.insert(scene_id.clone(), candidates);
			}
			source_documents.push((scene_id, Arc::clone(scene)));
		}
		let ground = ground.ok_or("Biome surface source is unavailable")?;
		let mut surface_work = MAX_SURFACE_VISITS;
		let mut spacing_work = MAX_SPACING_VISITS;
		let mut plan = BiomePlan {
			revision: self.revision,
			world: draft.world.clone(),
			rule_seed: rule.seed,
			source_project: Arc::clone(&self.project),
			source_documents,
			cells: Vec::with_capacity(assignments.len()),
			surface_checks: 0,
			spacing_checks: 0,
			assignments,
			models,
		};
		for assignment in &plan.assignments {
			let mut previous = existing
				.remove(&assignment.scene_id)
				.ok_or("Biome target cell does not have a retained scene")?;
			let mut cell = BiomeCellPlan {
				scene_id: assignment.scene_id.clone(),
				placements: Vec::new(),
				removals: Vec::new(),
				considered: 0,
				rejected: 0,
			};
			let (target, candidates) = rule.candidates(&assignment.scene_id, assignment.bounds)?;
			for candidate in candidates {
				if cell.placements.len() == target {
					break;
				}
				cell.considered += 1;
				if assignment.excludes(candidate.index)
					|| assignment
						.exclusion_areas
						.iter()
						.any(|area| area.contains(candidate.position_xz))
					|| previous.protected_candidates.contains(&candidate.index)
					|| !spacing.is_clear_with_budget(candidate.position_xz, &mut spacing_work)?
				{
					cell.rejected += 1;
					continue;
				}
				let Some(surface) = ground.highest_surface(
					candidate.position_xz,
					surface,
					Some(assignment.bounds),
					&mut surface_work,
					moisture.is_some(),
				)?
				else {
					cell.rejected += 1;
					continue;
				};
				if !(rule.slope_degrees[0]..=rule.slope_degrees[1]).contains(&surface.slope_degrees)
				{
					cell.rejected += 1;
					continue;
				}
				if let Some(range) = rule.moisture {
					let sample =
						moisture
							.zip(surface.terrain_revision)
							.and_then(|(field, source)| {
								field.sample_on_terrain(candidate.position_xz, source)
							});
					if sample.is_none_or(|value| !(range[0]..=range[1]).contains(&value)) {
						cell.rejected += 1;
						continue;
					}
				}
				let key = previous
					.replaceable
					.remove(&candidate.index)
					.map(Ok)
					.unwrap_or_else(|| {
						biome_key(&rule.rule_id, &assignment.scene_id, candidate.index)
					})?;
				if previous.occupied_keys.contains(&key) {
					return Err(
						"Biome candidate identity collides with an unrelated scene object".into(),
					);
				}
				let palette = &rule.palette[candidate.palette_index];
				let [x, z] = candidate.position_xz;
				cell.placements.push(BiomePlacement {
					key,
					candidate: candidate.index,
					position: [x, surface.height, z],
					asset_id: palette.model.clone(),
					mesh_id: palette.mesh.clone(),
					scale: candidate.scale,
					yaw_radians: candidate.yaw_radians,
					palette_index: candidate.palette_index,
				});
				spacing.insert(candidate.position_xz);
			}
			cell.removals = previous.replaceable.into_values().collect();
			cell.removals.sort_unstable();
			let capacity = if cell.scene_id == draft.world {
				MAX_SCENE_ENTITIES
			} else {
				WorldRegion::MAX_ENTITIES
			};
			if previous.entity_count + cell.placements.len() > capacity + previous.replaceable_count
			{
				return Err("A biome target scene would exceed its entity limit".into());
			}
			plan.cells.push(cell);
		}
		plan.surface_checks = MAX_SURFACE_VISITS - surface_work;
		plan.spacing_checks = MAX_SPACING_VISITS - spacing_work;
		Ok(plan)
	}
}

impl EditorSession {
	pub(crate) fn apply_biome(
		&mut self,
		expected_revision: u64,
		plan: BiomePlan,
	) -> Result<(), String> {
		self.check_biome_scope(expected_revision, &plan.world)?;
		if plan.revision != expected_revision {
			return Err("Regenerate the biome preview for the current project revision".into());
		}
		if !Arc::ptr_eq(&plan.source_project, &self.project)
			|| plan.source_documents.iter().any(|(id, source)| {
				self.scene_document(id)
					.map_or(true, |current| !Arc::ptr_eq(&current, source))
			}) {
			return Err(
				"Biome preview belongs to a different workspace or terrain revision".into(),
			);
		}
		let mut project = self.project.as_ref().clone();
		let mut replacements = Vec::with_capacity(plan.cells.len());
		for (cell, assignment) in plan.cells.into_iter().zip(plan.assignments) {
			let (mut scene, mut selection) = self.batch_source(&cell.scene_id)?;
			let mut existing: HashMap<_, _> = scene
				.entities
				.iter()
				.enumerate()
				.map(|(index, entity)| (entity.key.clone(), index))
				.collect();
			let removed: HashSet<_> = cell.removals.into_iter().collect();
			for placement in cell.placements {
				let index = existing.remove(&placement.key);
				let model = &plan.models[placement.palette_index];
				let transform = TransformData {
					position: placement.position,
					rotation: [0.0, placement.yaw_radians, 0.0],
					scale: [placement.scale; 3],
				};
				if let Some(index) = index {
					let entity = &mut scene.entities[index];
					entity.model_path.clone_from(&model.path);
					entity.asset_id = Some(placement.asset_id);
					entity.mesh_id = Some(placement.mesh_id);
					entity.mesh_index = Some(model.mesh_index);
					entity.transform = transform;
					entity.foliage_instance = Some(FoliageInstance {
						seed: plan.rule_seed,
					});
				} else {
					let mut entity =
						EntityData::new(placement.key, model.name.clone(), model.path.clone())
							.with_asset_id(Some(placement.asset_id))
							.with_mesh_id(Some(placement.mesh_id))
							.with_mesh_index(Some(model.mesh_index))
							.with_transform(transform);
					entity.foliage_instance = Some(FoliageInstance {
						seed: plan.rule_seed,
					});
					entity.biome_provenance = Some(Box::new(BiomeProvenance {
						rule_id: assignment.rule_id.clone(),
						candidate: placement.candidate,
					}));
					scene.entities.push(entity);
				}
			}
			scene
				.entities
				.retain(|entity| !removed.contains(&entity.key));
			scene
				.organization
				.root_membership
				.retain(|key, _| !removed.contains(key));
			selection.retain(|key| !removed.contains(key));
			project.upsert_biome_assignment(assignment);
			replacements.push((cell.scene_id, scene, selection));
		}
		self.commit_project_scene_batch(replacements, Arc::new(project), "Regenerate biome")
	}

	pub(crate) fn keep_biome_foliage(
		&mut self,
		expected_revision: u64,
		scene_id: &SceneId,
		key: &EntityKey,
	) -> Result<(), String> {
		self.require_edit()?;
		self.require_no_transaction()?;
		if self.revision() != expected_revision || self.active_scene_id() != scene_id {
			return Err("The selected foliage belongs to an earlier editor context".into());
		}
		let mut scene = self.data.as_ref().clone();
		let provenance = scene
			.entities
			.iter_mut()
			.find(|entity| &entity.key == key)
			.and_then(|entity| entity.biome_provenance.take())
			.ok_or("Select a generated biome foliage instance")?;
		let mut project = self.project.as_ref().clone();
		let assignment = project
			.biome_assignments
			.iter_mut()
			.find(|item| &item.scene_id == scene_id && item.rule_id == provenance.rule_id)
			.ok_or("The source biome assignment is missing from this project")?;
		assignment.exclude(provenance.candidate)?;
		self.commit_project(
			scene,
			project,
			self.selection.clone(),
			"Keep biome foliage as manual",
		)
	}

	fn check_biome_scope(&self, revision: u64, world: &SceneId) -> Result<(), String> {
		self.require_edit()?;
		self.require_no_transaction()?;
		if revision != self.revision() || world != self.active_scene_id() {
			return Err("Open the target world and regenerate the biome preview".into());
		}
		Ok(())
	}
}

impl BiomePlanningSnapshot {
	fn biome_generation_assignments(
		&self,
		draft: &BiomeRegenerationDraft,
		rule: &BiomeRule,
	) -> Result<Vec<BiomeAssignment>, String> {
		let mut bounds = Vec::new();
		if draft
			.exclusion_areas
			.as_ref()
			.is_some_and(|areas| areas.len() > MAX_BIOME_EXCLUSION_AREAS)
		{
			return Err("A biome assignment supports at most 32 exclusion areas".into());
		}
		if draft.cell_ids.is_empty() {
			if self
				.project
				.world_regions
				.iter()
				.any(|region| region.scene == draft.world)
			{
				return Err("Choose the persistent world for biome generation".into());
			}
			let area = draft.bounds.ok_or("Select the bounds of the biome area")?;
			bounds.push((draft.world.clone(), area));
		} else {
			if draft.bounds.is_some() || draft.cell_ids.len() > MAX_SELECTED_REGIONS {
				return Err(format!(
					"Select at most {MAX_SELECTED_REGIONS} whole cells or one bounded area"
				));
			}
			let mut cells = draft.cell_ids.clone();
			cells.sort_unstable_by(|left, right| left.as_str().cmp(right.as_str()));
			if cells.windows(2).any(|pair| pair[0] == pair[1]) {
				return Err("Biome generation requires distinct world cells".into());
			}
			for scene in cells {
				let region = self
					.project
					.regions_for(&draft.world)
					.find(|region| region.scene == scene)
					.ok_or("Every biome cell must belong to the selected world")?;
				bounds.push((scene, region.bounds));
			}
		}
		bounds
			.into_iter()
			.map(|(scene_id, bounds)| {
				let assignment = self
					.project
					.biome_assignments
					.iter()
					.find(|item| item.scene_id == scene_id && item.rule_id == rule.rule_id);
				if assignment.is_some_and(|assignment| assignment.bounds != bounds) {
					return Err("Regenerate this biome within its existing assigned area".into());
				}
				let assignment = BiomeAssignment {
					rule_id: rule.rule_id.clone(),
					rule_revision: draft.rule_revision.clone(),
					scene_id,
					bounds,
					drainage: draft.drainage.clone(),
					exclusions: assignment
						.map(|previous| previous.exclusions.clone())
						.unwrap_or_default(),
					exclusion_areas: draft.exclusion_areas.clone().unwrap_or_else(|| {
						assignment
							.map(|previous| previous.exclusion_areas.clone())
							.unwrap_or_default()
					}),
				};
				assignment.validate()?;
				if bounds
					.min
					.into_iter()
					.chain(bounds.max)
					.any(|value| value.abs() > MAX_BIOME_COORDINATE)
				{
					return Err("Biome area exceeds the supported world coordinate range".into());
				}
				Ok(assignment)
			})
			.collect()
	}
}

struct ExistingBiome {
	replaceable: HashMap<u32, EntityKey>,
	protected_candidates: HashSet<u32>,
	occupied_keys: HashSet<EntityKey>,
	entity_count: usize,
	replaceable_count: usize,
}

fn collect_existing(
	(scene_id, scene): (&SceneId, &SceneData),
	project: &ProjectData,
	target: Option<RegionBounds>,
	selected_bounds: RegionBounds,
	rule: &BiomeRule,
	models: &[BiomeModel],
	spacing: &mut Spacing,
) -> Result<Option<ExistingBiome>, String> {
	let mut current = ExistingBiome {
		replaceable: HashMap::new(),
		protected_candidates: HashSet::new(),
		occupied_keys: HashSet::new(),
		entity_count: scene.entities.len(),
		replaceable_count: 0,
	};
	let mut protected = protected_entities(scene);
	if target.is_some() {
		protected.extend(
			project
				.behaviors_for(scene_id)
				.map(|behavior| behavior.entity()),
		);
		protected.extend(
			scene
				.camera
				.follow
				.as_ref()
				.map(|settings| &settings.target)
				.or_else(|| scene.camera.orbit.as_ref().map(|settings| &settings.target))
				.or_else(|| {
					scene
						.camera
						.first_person
						.as_ref()
						.map(|settings| &settings.target)
				}),
		);
		for entity in &scene.entities {
			if let Some(target) = entity
				.camera
				.as_ref()
				.and_then(|camera| camera.settings.rig.target())
			{
				protected.insert(target);
			}
			for behavior in &entity.native_behaviors {
				protected.extend(behavior.behavior.entity_references());
			}
			for script in &entity.scripts {
				protected.extend(script.settings.references.values().filter_map(
					|value| match value {
						crate::components::ScriptReference::Entity { entity } => Some(entity),
						_ => None,
					},
				));
			}
		}
	}
	protected.extend(
		project
			.world_lods
			.iter()
			.filter(|lod| &lod.world == scene_id)
			.flat_map(|lod| lod.detail.iter().chain(std::iter::once(&lod.proxy))),
	);
	for (entity, matrix) in scene.entities.iter().zip(scene.world_matrices()?) {
		let position = matrix.w_axis;
		let point = [position.x, position.z];
		if let Some(provenance) = entity.biome_provenance.as_ref().filter(|provenance| {
			provenance.rule_id == rule.rule_id
				&& target.is_some_and(|bounds| contains_xz(bounds, point, 0.0))
		}) {
			if protected.contains(&entity.key) || entity.parent.is_some() {
				current.protected_candidates.insert(provenance.candidate);
			} else {
				current
					.replaceable
					.insert(provenance.candidate, entity.key.clone());
				continue;
			}
		}
		if target.is_some() {
			current.occupied_keys.insert(entity.key.clone());
		}
		if !contains_xz(selected_bounds, point, rule.minimum_spacing_metres) {
			continue;
		}
		let palette_model = || {
			entity.asset_id.as_ref().map_or_else(
				|| {
					let path = entity.model_path.to_lowercase();
					models
						.iter()
						.any(|model| model.spacing_paths.contains(&path))
				},
				|asset| rule.palette.iter().any(|item| &item.model == asset),
			)
		};
		if entity.foliage_instance.is_some() || palette_model() {
			spacing.insert(point);
		}
	}
	current.replaceable_count = current.replaceable.len();
	Ok(target.map(|_| current))
}

fn resolve_biome_palette(
	rule: &BiomeRule,
	catalog: &AssetCatalog,
) -> Result<Vec<BiomeModel>, String> {
	rule.palette
		.iter()
		.map(|item| {
			let entry = catalog
				.by_id(&item.model)
				.filter(|record| record.kind == AssetKind::Model)
				.ok_or("A biome palette model is missing from the project asset catalog")?;
			let mesh = entry
				.mesh_by_id(&item.mesh)
				.ok_or("A biome palette mesh no longer exists")?;
			Ok(BiomeModel {
				path: entry.path.clone(),
				spacing_paths: std::iter::once(&entry.path)
					.chain(&entry.aliases)
					.map(|path| path.to_lowercase())
					.collect(),
				name: if mesh.name.trim().is_empty() {
					"Foliage".into()
				} else {
					mesh.name.clone()
				},
				mesh_index: mesh.index,
			})
		})
		.collect()
}

fn biome_key(rule: &AssetId, scene: &SceneId, candidate: u32) -> Result<EntityKey, String> {
	let mut digest = Sha256::new();
	digest.update(b"engine.biome.instance.v1");
	digest.update(rule.as_str().as_bytes());
	digest.update(scene.as_str().as_bytes());
	digest.update(candidate.to_le_bytes());
	EntityKey::new(format!("biome-{:x}", digest.finalize()))
}

fn ground_filter(world: &SceneId, bounds: RegionBounds, rule: &BiomeRule) -> FoliageDraft {
	let [min_x, _, min_z] = bounds.min;
	let [max_x, _, max_z] = bounds.max;
	FoliageDraft {
		scene_id: world.clone(),
		center_xz: [min_x * 0.5 + max_x * 0.5, min_z * 0.5 + max_z * 0.5],
		radius_metres: (max_x - min_x).max(max_z - min_z) * 0.5,
		surface: FoliageSurface::filtered(rule.elevation, rule.surface_layers),
		operation: FoliageOperation::Erase,
	}
}

fn union_bounds(first: RegionBounds, second: RegionBounds) -> RegionBounds {
	RegionBounds {
		min: std::array::from_fn(|axis| first.min[axis].min(second.min[axis])),
		max: std::array::from_fn(|axis| first.max[axis].max(second.max[axis])),
	}
}

fn overlaps_xz(first: RegionBounds, second: RegionBounds, margin: f32) -> bool {
	[0, 2].into_iter().all(|axis| {
		first.max[axis] + margin >= second.min[axis] && second.max[axis] + margin >= first.min[axis]
	})
}

fn contains_xz(bounds: RegionBounds, [x, z]: [f32; 2], margin: f32) -> bool {
	(bounds.min[0] - margin..bounds.max[0] + margin).contains(&x)
		&& (bounds.min[2] - margin..bounds.max[2] + margin).contains(&z)
}
