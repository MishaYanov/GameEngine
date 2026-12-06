//! Review and apply deterministic native biome regeneration.

use std::{
	path::PathBuf,
	sync::{
		atomic::{AtomicBool, Ordering},
		Arc, Mutex,
	},
};

use bridge::{
	biome_asset::{
		load_from_catalog, load_project, prepare_drainage_from_catalog, PreparedBiomeRule,
	},
	editor::EditorSnapshotDto,
	terrain_asset::{colliders_from_tiles, prepare_scene_from_catalog},
};
use renderer::{EditorLine, EditorVisuals, MAX_EDITOR_LINES};
use runtime::{
	asset_catalog::{AssetId, PersistentAsset},
	assets::project_assets::{fingerprint, load_catalog, prepare_biome_revision},
	biome::BiomeRule,
	editor::biome::{BiomeCellPlan, BiomePlan, BiomePlanningSnapshot, BiomeRegenerationDraft},
	scene_catalog::SceneId,
	EntityKey,
};
use serde::{Deserialize, Serialize};

use super::{world_trail::read_world_trails, EditorWorkspace};

const MAX_PREVIEW_PLACEMENTS: usize = 1000;
static BIOME_WORKER: Mutex<()> = Mutex::new(());

#[derive(Deserialize)]
pub struct PublishBiomeRuleRequest {
	#[serde(flatten)]
	scope: Scope,
	rule: BiomeRule,
}

#[derive(Serialize)]
pub struct BiomeRuleRevision {
	asset_id: AssetId,
	rule_id: AssetId,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewBiomeRequest {
	expected_generation: u64,
	expected_revision: u64,
	draft: BiomeRegenerationDraft,
}

#[derive(Clone, Deserialize)]
pub struct Scope {
	scene_id: SceneId,
	expected_generation: u64,
	expected_revision: u64,
}

#[derive(Deserialize)]
pub struct BiomeDraftRequest {
	#[serde(flatten)]
	scope: Scope,
	draft_id: AssetId,
}

#[derive(Deserialize)]
pub struct KeepBiomeRequest {
	#[serde(flatten)]
	scope: Scope,
	key: EntityKey,
}

#[derive(Serialize)]
pub struct BiomePreview {
	draft_id: AssetId,
	placements: usize,
	removals: usize,
	rejected: usize,
	cells: Vec<SceneId>,
}

pub(crate) struct BiomeJob {
	request: PreviewBiomeRequest,
	id: AssetId,
	cancelled: Arc<AtomicBool>,
	review: Option<BiomeReview>,
}

struct BiomeReview {
	assets: BiomeInputs,
	plan_fingerprint: String,
	lines: Vec<EditorLine>,
}

pub(crate) struct BiomeWork {
	root: PathBuf,
	asset_generation: u64,
	draft: BiomeRegenerationDraft,
	snapshot: BiomePlanningSnapshot,
	cancelled: Arc<AtomicBool>,
}

pub(crate) struct PreparedReview {
	plan: BiomePlan,
	asset_generation: u64,
	assets: BiomeInputs,
	plan_fingerprint: String,
}

/// A review can be recomputed only from the exact bytes presented previously.
#[derive(PartialEq)]
struct BiomeInputs {
	rule: PreparedBiomeRule,
	terrain: Vec<PersistentAsset>,
	drainage: Option<PersistentAsset>,
}

impl Scope {
	fn check(&self, workspace: &EditorWorkspace) -> Result<(), String> {
		workspace.check_terrain_scope(
			self.expected_generation,
			&self.scene_id,
			self.expected_revision,
		)
	}
}

impl BiomeJob {
	fn is_current(&self, workspace: &EditorWorkspace) -> bool {
		workspace.check_biome_scope(&self.request).is_ok()
	}
}

impl Drop for BiomeJob {
	fn drop(&mut self) {
		self.cancelled.store(true, Ordering::Release);
	}
}

impl BiomeWork {
	pub(crate) fn prepare(self) -> Result<PreparedReview, String> {
		let _slot = BIOME_WORKER
			.try_lock()
			.map_err(|_| "A biome calculation is already running")?;
		self.check_cancelled()?;
		let catalog = load_catalog(&self.root)?;
		let prepared = load_from_catalog(&self.root, &catalog, &self.draft.rule_revision)?;
		if prepared.rule.moisture.is_some() != self.draft.drainage.is_some() {
			return Err(
				"A biome uses a drainage revision only when its rule requires moisture".into(),
			);
		}
		self.check_cancelled()?;
		let scene = self.snapshot.world_document();
		let terrain = prepare_scene_from_catalog(&self.root, scene, &catalog)?;
		let drainage = self
			.draft
			.drainage
			.as_ref()
			.map(|id| prepare_drainage_from_catalog(&self.root, &catalog, id, &terrain))
			.transpose()?;
		let moisture = drainage
			.as_ref()
			.map(|value| value.moisture())
			.transpose()?;
		self.check_cancelled()?;
		let colliders = colliders_from_tiles(&terrain)?;
		let plan = self.snapshot.preview(
			&self.draft,
			&prepared.rule,
			&catalog,
			moisture.as_ref(),
			Some(&colliders),
		)?;
		let trails = read_world_trails(&self.root, &self.draft.world, scene)?;
		if plan.cells().iter().any(|cell| {
			cell.placements.iter().any(|plant| {
				trails
					.iter()
					.any(|(_, trail)| trail.is_clearance_point(plant.position))
			})
		}) {
			return Err("Biome placements overlap an authored trail clearance. Adjust the area or exclusions.".into());
		}
		self.check_cancelled()?;
		let assets = BiomeInputs {
			rule: prepared,
			terrain: terrain.into_iter().map(|tile| tile.asset).collect(),
			drainage: drainage.map(|value| value.asset),
		};
		let plan_fingerprint = biome_plan_fingerprint(&plan)?;
		Ok(PreparedReview {
			plan,
			asset_generation: self.asset_generation,
			assets,
			plan_fingerprint,
		})
	}

	fn check_cancelled(&self) -> Result<(), String> {
		if self.cancelled.load(Ordering::Acquire) {
			return Err("Biome calculation was cancelled".into());
		}
		Ok(())
	}
}

impl EditorWorkspace {
	pub(crate) fn load_biome_rule(
		&self,
		scene_id: &SceneId,
		generation: u64,
		revision: u64,
		asset_id: &AssetId,
	) -> Result<BiomeRule, String> {
		self.check_terrain_scope(generation, scene_id, revision)?;
		load_project(&self.asset_root, asset_id).map(|prepared| prepared.rule)
	}

	pub(crate) fn publish_biome_rule(
		&mut self,
		request: PublishBiomeRuleRequest,
	) -> Result<BiomeRuleRevision, String> {
		request.scope.check(self)?;
		let pending = prepare_biome_revision(&self.asset_root, &request.rule)?;
		let mut assets = pending.publish()?;
		let entry = assets
			.pop()
			.ok_or("Biome publication returned no rule revision")?;
		self.scene_warming.invalidate_assets();
		Ok(BiomeRuleRevision {
			asset_id: entry.id,
			rule_id: request.rule.rule_id,
		})
	}

	pub(crate) fn capture_biome_preview(
		&mut self,
		request: PreviewBiomeRequest,
	) -> Result<(AssetId, BiomeWork), String> {
		self.check_biome_scope(&request)?;
		let id = AssetId::generate();
		let cancelled = Arc::new(AtomicBool::new(false));
		let work = self.capture_biome_work(&request, Arc::clone(&cancelled))?;
		self.biome_preview = Some(BiomeJob {
			request,
			id: id.clone(),
			cancelled,
			review: None,
		});
		Ok((id, work))
	}

	fn check_biome_scope(&self, request: &PreviewBiomeRequest) -> Result<(), String> {
		self.check_terrain_scope(
			request.expected_generation,
			&request.draft.world,
			request.expected_revision,
		)?;
		if self.terrain_brush.is_some()
			|| self.water_preview.is_some()
			|| self.has_watershed_preview()
		{
			return Err(
				"Finish the current terrain or water preview before regenerating foliage".into(),
			);
		}
		Ok(())
	}

	fn capture_biome_work(
		&self,
		request: &PreviewBiomeRequest,
		cancelled: Arc<AtomicBool>,
	) -> Result<BiomeWork, String> {
		Ok(BiomeWork {
			root: self.asset_root.clone(),
			asset_generation: self.scene_warming.asset_generation(),
			draft: request.draft.clone(),
			snapshot: self
				.backend
				.session()
				.capture_biome(request.expected_revision, &request.draft.world)?,
			cancelled,
		})
	}

	pub(crate) fn finish_biome_preview(
		&mut self,
		id: AssetId,
		outcome: Result<PreparedReview, String>,
	) -> Result<BiomePreview, String> {
		let job = self
			.biome_preview
			.as_ref()
			.filter(|job| job.id == id && job.is_current(self))
			.ok_or("Biome preview expired")?;
		let PreparedReview {
			plan,
			asset_generation: _,
			assets,
			plan_fingerprint,
		} = match outcome {
			Ok(prepared) if prepared.asset_generation == self.scene_warming.asset_generation() => {
				prepared
			}
			Ok(_) => {
				self.biome_preview = None;
				return Err("Biome assets changed while preparing the preview".into());
			}
			Err(error) => {
				self.biome_preview = None;
				return Err(error);
			}
		};
		let response = BiomePreview {
			draft_id: job.id.clone(),
			placements: plan.cells().iter().map(|cell| cell.placements.len()).sum(),
			removals: plan.cells().iter().map(|cell| cell.removals.len()).sum(),
			rejected: plan.cells().iter().map(|cell| cell.rejected).sum(),
			cells: plan
				.cells()
				.iter()
				.map(|cell| cell.scene_id.clone())
				.collect(),
		};
		let lines = biome_markers(plan.cells());
		if let Some(job) = &mut self.biome_preview {
			job.review = Some(BiomeReview {
				assets,
				plan_fingerprint,
				lines,
			});
		}
		Ok(response)
	}

	pub(crate) fn capture_biome_commit(
		&self,
		request: &BiomeDraftRequest,
	) -> Result<BiomeWork, String> {
		let job = self.check_biome_preview(request)?;
		if job.review.is_none() {
			return Err("Wait for the biome preview before committing".into());
		}
		self.capture_biome_work(&job.request, Arc::clone(&job.cancelled))
	}

	pub(crate) fn apply_biome_preview(
		&mut self,
		request: BiomeDraftRequest,
		prepared: PreparedReview,
	) -> Result<EditorSnapshotDto, String> {
		let review = self
			.check_biome_preview(&request)?
			.review
			.as_ref()
			.ok_or("Biome preview is unavailable")?;
		if prepared.asset_generation != self.scene_warming.asset_generation()
			|| prepared.assets != review.assets
			|| prepared.plan_fingerprint != review.plan_fingerprint
		{
			return Err(
				"Biome inputs changed after preview. Review the updated placements.".into(),
			);
		}
		self.backend
			.apply_biome(request.scope.expected_revision, prepared.plan)
			.map_err(|error| error.to_string())?;
		self.biome_preview = None;
		self.cache_bounds();
		self.backend.snapshot().map_err(|error| error.to_string())
	}

	pub(crate) fn cancel_biome_preview(
		&mut self,
		request: BiomeDraftRequest,
	) -> Result<(), String> {
		self.check_biome_preview(&request)?;
		self.biome_preview = None;
		Ok(())
	}

	pub(crate) fn keep_biome_as_manual(
		&mut self,
		request: KeepBiomeRequest,
	) -> Result<EditorSnapshotDto, String> {
		request.scope.check(self)?;
		self.backend
			.keep_biome_foliage(
				request.scope.expected_revision,
				&request.scope.scene_id,
				&request.key,
			)
			.map_err(|error| error.to_string())?;
		self.backend.snapshot().map_err(|error| error.to_string())
	}

	fn check_biome_preview(&self, request: &BiomeDraftRequest) -> Result<&BiomeJob, String> {
		request.scope.check(self)?;
		self.biome_preview
			.as_ref()
			.filter(|review| review.id == request.draft_id && review.is_current(self))
			.ok_or_else(|| "Biome preview expired".into())
	}

	pub(crate) fn discard_stale_biome_preview(&mut self) -> bool {
		if self
			.biome_preview
			.as_ref()
			.is_some_and(|review| !review.is_current(self))
		{
			self.biome_preview = None;
			return true;
		}
		false
	}

	pub(crate) fn append_biome_preview(&self, visuals: &mut EditorVisuals, dpi: f64) {
		let Some(review) = self
			.biome_preview
			.as_ref()
			.filter(|job| job.is_current(self))
			.and_then(|job| job.review.as_ref())
		else {
			return;
		};
		let remaining = MAX_EDITOR_LINES.saturating_sub(visuals.lines.len());
		visuals
			.lines
			.extend(review.lines.iter().take(remaining).map(|line| EditorLine {
				width: (line.width * dpi as f32).clamp(0.1, 32.0),
				..*line
			}));
	}
}

fn biome_plan_fingerprint(plan: &BiomePlan) -> Result<String, String> {
	serde_json::to_vec(plan)
		.map(|bytes| fingerprint(&bytes))
		.map_err(|error| format!("Could not fingerprint the biome preview: {error}"))
}

fn biome_markers(cells: &[BiomeCellPlan]) -> Vec<EditorLine> {
	let plants = cells.iter().flat_map(|cell| &cell.placements);
	let size = plants.clone().count();
	plants
		.step_by(size.div_ceil(MAX_PREVIEW_PLACEMENTS).max(1))
		.flat_map(|plant| {
			let [x, y, z] = plant.position;
			let height = plant.scale.clamp(0.08, 1.5) * 0.6;
			[
				([x - 0.10, y + 0.015, z], [x + 0.10, y + 0.015, z]),
				([x, y + 0.015, z - 0.10], [x, y + 0.015, z + 0.10]),
				([x, y + 0.015, z], [x, y + height, z]),
			]
			.map(|(start, end)| EditorLine {
				start,
				end,
				color: [0.45, 0.9, 0.38, 0.82],
				width: 1.4,
				depth_test: true,
			})
		})
		.collect()
}
