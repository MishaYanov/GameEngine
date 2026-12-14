//! Bounded region adoption by the native Editor Play viewport.

use super::*;
use bridge::viewport::{
	RegionBudgetBlockDto, RegionResidencyBudgetDto, RegionResidencyBudgetKindDto,
	RegionResidencyUsageDto, RegionStreamingEventDto, RegionStreamingPhase,
	RegionStreamingStateDto,
};
use runtime::{
	animation::AnimationAsset,
	project::ProjectData,
	scene_catalog::SceneId,
	simulation_session::PreparedRegionChange,
	world_streaming::{
		RegionAnimationEvidence, RegionApplyError, RegionBudgetBlock, RegionOperation,
		ResidencyBudget, ResidencyBudgetKind, ResidencyUsage, WorldStreaming, WorldStreamingView,
	},
};
use std::{collections::VecDeque, sync::Arc};

const MAX_REGION_EVENTS: usize = 64;

struct StagedRegion {
	workspace_generation: u64,
	run_id: String,
	scene_generation: u64,
	prepared: Result<PreparedRegionChange, RegionApplyError>,
	region: SceneId,
	attaching: bool,
	live_animations: Vec<Arc<AnimationAsset>>,
	project: Arc<ProjectData>,
	world: SceneId,
	started: Instant,
	prefetch_us: u128,
}

pub(super) struct RegionTelemetry {
	run_id: String,
	generation: u64,
	started: Instant,
	waiting_at: Option<SceneId>,
	route_focus: Option<runtime::play_route_replay::RouteFocus>,
	events: VecDeque<RegionStreamingEventDto>,
	usage: Option<ResidencyUsage>,
	budget_block: Option<RegionBudgetBlock>,
	baseline_budget: Option<ResidencyBudget>,
}

impl RegionTelemetry {
	fn new(run_id: &str, generation: u64, resident: &[SceneId]) -> Self {
		let mut telemetry = Self {
			run_id: run_id.to_owned(),
			generation,
			started: Instant::now(),
			waiting_at: None,
			route_focus: None,
			events: VecDeque::with_capacity(MAX_REGION_EVENTS),
			usage: None,
			budget_block: None,
			baseline_budget: None,
		};
		for scene in resident {
			telemetry.push(scene, RegionStreamingPhase::Loaded, None);
		}
		telemetry
	}

	fn push(&mut self, scene: &SceneId, phase: RegionStreamingPhase, error: Option<&str>) {
		if self.events.len() == MAX_REGION_EVENTS {
			self.events.pop_front();
		}
		self.events.push_back(RegionStreamingEventDto {
			scene_id: scene.clone(),
			phase,
			elapsed_ms: self.started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64,
			error: error.map(|message| message.chars().take(512).collect()),
		});
	}

	fn status(&self) -> RegionStreamingStateDto {
		RegionStreamingStateDto {
			run_id: self.run_id.clone(),
			waiting_at: self.waiting_at.clone(),
			route_focus: self.route_focus,
			events: self.events.iter().cloned().collect(),
			residency_usage: self.usage.map(|usage| RegionResidencyUsageDto {
				resident_cells: usage.resident_cells,
				retained_cpu_bytes: usage.retained_cpu_bytes,
				live_gpu_bytes: usage.live_gpu_bytes,
			}),
			budget_block: self
				.budget_block
				.as_ref()
				.map(|block| RegionBudgetBlockDto {
					scene_id: block.scene_id.clone(),
					budget: budget_dto(block.budget),
				}),
			baseline_budget: self.baseline_budget.map(budget_dto),
		}
	}
}

fn budget_dto(budget: ResidencyBudget) -> RegionResidencyBudgetDto {
	RegionResidencyBudgetDto {
		kind: match budget.kind {
			ResidencyBudgetKind::Cells => RegionResidencyBudgetKindDto::Cells,
			ResidencyBudgetKind::CpuBytes => RegionResidencyBudgetKindDto::CpuBytes,
			ResidencyBudgetKind::GpuBytes => RegionResidencyBudgetKindDto::GpuBytes,
		},
		required: budget.required,
		limit: budget.limit,
	}
}

impl Worker {
	pub(super) fn retry_world_region(
		&mut self,
		request: &ActionRequest,
		run_id: &str,
		scene_id: &SceneId,
	) -> Result<(), String> {
		{
			let shared = self
				.shared
				.lock()
				.map_err(|_| "Editor document lock is poisoned")?;
			let workspace = shared
				.as_ref()
				.ok_or("Open a project before retrying a world cell")?;
			request.validate_context(workspace.generation, Instant::now())?;
			if workspace.uses_portable_playtest_input() {
				return Err("Finish or cancel the playtest before retrying a world cell".into());
			}
			let status = workspace
				.backend
				.play_status()
				.ok_or("Start Play before retrying world cells")?;
			if status.run_id != run_id
				|| !workspace
					.backend
					.session()
					.project()
					.regions_for(&status.scene_id)
					.any(|region| &region.scene == scene_id)
			{
				return Err("The cell retry belongs to a previous Play session".into());
			}
			let (_, stream) = self
				.world_streaming
				.as_mut()
				.filter(|(generation, stream)| {
					*generation == workspace.generation
						&& stream.has_scope(run_id, status.scene_generation)
				})
				.ok_or("The current world is not ready to retry cells")?;
			if !stream.retry_region(scene_id) {
				return Err("This world cell has no retryable failure".into());
			}
		}
		self.update_world_streaming()
	}

	pub(super) fn needs_world_streaming_poll(&self, workspace: &EditorWorkspace) -> bool {
		let session = workspace.backend.session();
		let Some(status) = session.play_status() else {
			return false;
		};
		session.region_streaming_focus().is_some()
			&& session
				.project()
				.regions_for(&status.scene_id)
				.next()
				.is_some()
			&& self.world_streaming.as_ref().is_none_or(|(owner, stream)| {
				*owner != workspace.generation
					|| !stream.has_scope(&status.run_id, status.scene_generation)
					|| stream.waiting()
					|| session.requested_regions().is_some_and(|requested| stream.requested_regions_changed(requested))
			})
	}
	pub(super) fn update_world_streaming(&mut self) -> Result<(), String> {
		let staged = {
			let mut shared = self
				.shared
				.lock()
				.map_err(|_| "Editor document lock is poisoned")?;
			let Some(workspace) = shared.as_mut() else {
				self.world_streaming = None;
				self.region_telemetry = None;
				self.interaction.update_region_streaming(None);
				return Ok(());
			};
			let session = workspace.backend.session();
			let (Some(status), Some(focus), Some(gpu)) = (
				session.play_status(),
				session.region_streaming_focus(),
				self.gpu.as_ref(),
			) else {
				self.world_streaming = None;
				self.region_telemetry = None;
				self.interaction.update_region_streaming(None);
				return Ok(());
			};
			if workspace.backend.pending_scene_transition().is_some()
				|| session
					.project()
					.regions_for(&status.scene_id)
					.next()
					.is_none() || gpu.generation != workspace.generation
			{
				self.world_streaming = None;
				self.region_telemetry = None;
				self.interaction.update_region_streaming(None);
				return Ok(());
			}
			// The starting Play document, including preloaded spawn cells, must
			// have its first rendered geometry before another region can adopt.
			if !workspace.backend.has_play_visibility_capabilities() {
				return Ok(());
			}
			if self
				.world_streaming
				.as_ref()
				.is_none_or(|(generation, _)| *generation != workspace.generation)
			{
				self.world_streaming =
					Some((workspace.generation, WorldStreaming::new(&gpu.asset_root)?));
			}
			let (_, stream) = self.world_streaming.as_mut().expect("current world worker");
			stream.enter_world(&status.run_id, status.scene_generation);
			if let Some(requested) = session.requested_regions() {
				stream.set_requested_regions(requested);
			}
			let resident = status.resident_regions;
			let new_scope = self.region_telemetry.as_ref().is_none_or(|item| {
				item.run_id != status.run_id || item.generation != status.scene_generation
			});
			if new_scope {
				self.region_telemetry = Some(RegionTelemetry::new(
					&status.run_id,
					status.scene_generation,
					&resident,
				));
			}
			let telemetry = self
				.region_telemetry
				.as_mut()
				.expect("current region telemetry");
			let blocked =
				stream.blocking_region(session.project(), &status.scene_id, focus, &resident);
			let mut changed = new_scope || telemetry.waiting_at.as_ref() != blocked;
			telemetry.waiting_at = blocked.cloned();
			let sample = session.play_route_focus();
			if telemetry
				.route_focus
				.zip(sample)
				.is_none_or(|(prior, current)| {
					prior.grounded != current.grounded
						|| current.tick >= prior.tick.saturating_add(12)
				}) && telemetry.route_focus != sample
			{
				telemetry.route_focus = sample;
				changed = true;
			}
			let prior_pending = stream.pending_region().cloned();
			let limits = session.project().residency_for(&status.scene_id);
			let usage = ResidencyUsage::measure(&gpu.assets, resident.len(), session.animations());
			let operation = stream.poll_with_usage(
				WorldStreamingView {
					project: session.project(),
					world: &status.scene_id,
					focus,
					resident: &resident,
					usage,
				},
				|region, reclaim| {
					if reclaim {
						session.can_reclaim_region(region)
					} else {
						session.can_detach_region(region)
					}
				},
			);
			let budget_block = stream.budget_block().cloned();
			let baseline_budget = stream.baseline_budget();
			changed |= telemetry.usage != Some(usage)
				|| telemetry.budget_block != budget_block
				|| telemetry.baseline_budget != baseline_budget;
			telemetry.usage = Some(usage);
			telemetry.budget_block = budget_block;
			telemetry.baseline_budget = baseline_budget;
			let pending = stream.pending_region();
			if let Some(scene) = pending.filter(|scene| prior_pending.as_ref() != Some(*scene)) {
				telemetry.push(scene, RegionStreamingPhase::Queued, None);
				telemetry.push(scene, RegionStreamingPhase::Loading, None);
				changed = true;
			}
			match &operation {
				Ok(None) if pending != prior_pending.as_ref() => {
					if let Some(scene) = &prior_pending {
						telemetry.push(scene, RegionStreamingPhase::Unloaded, None);
						changed = true;
					}
				}
				Err(error) => {
					if let Some(scene) = &prior_pending {
						telemetry.push(scene, RegionStreamingPhase::Failed, Some(error));
						changed = true;
					}
				}
				_ => {}
			}
			if changed {
				self.interaction
					.update_region_streaming(Some(telemetry.status()));
			}
			let operation = match operation {
				Ok(Some(operation)) => operation,
				Ok(None) => return Ok(()),
				Err(error) => {
					self.interaction.report(error);
					return Ok(());
				}
			};
			let started = Instant::now();
			let prefetch_us = operation.prefetch_elapsed().unwrap_or_default().as_micros();
			let (prepared, region, attaching) = match operation {
				RegionOperation::Attach {
					region,
					document,
					animations,
					..
				} => (
					session.prepare_region_attach_with_animation_bindings(
						&region, document, animations,
					),
					region,
					true,
				),
				RegionOperation::Detach { region } => {
					(session.prepare_region_detach(&region), region, false)
				}
				RegionOperation::Reclaim { region } => {
					(session.prepare_region_reclaim(&region), region, false)
				}
			};
			let live_animations: Vec<_> = if limits.max_retained_cpu_bytes.is_some() {
				session
					.animations()
					.into_iter()
					.flat_map(|bank| bank.source_assets())
					.cloned()
					.collect()
			} else {
				Vec::new()
			};
			StagedRegion {
				workspace_generation: workspace.generation,
				run_id: status.run_id,
				scene_generation: status.scene_generation,
				prepared: prepared.map_err(RegionApplyError::Preparation),
				region,
				attaching,
				live_animations,
				project: session.project_document(),
				world: status.scene_id,
				started,
				prefetch_us,
			}
		};
		let StagedRegion {
			workspace_generation: generation,
			run_id,
			scene_generation,
			prepared,
			region,
			attaching,
			live_animations,
			project,
			world,
			started,
			prefetch_us,
		} = staged;
		let limits = project.residency_for(&world);
		let result = prepared.and_then(|mut prepared| {
			let gpu = self.gpu.as_mut().ok_or("Native viewport is unavailable")?;
			let mut candidate = gpu.scene.prepare_budgeted_region(&mut prepared, &mut gpu.assets, &gpu.renderer, limits, &live_animations, &project.visibility)?;

			let mut shared = self
				.shared
				.lock()
				.map_err(|_| "Editor document lock is poisoned")?;
			let Some(workspace) = shared.as_mut().filter(|workspace| {
				workspace.generation == generation
					&& workspace
					.backend
					.session()
					.owns_play_scene(&run_id, scene_generation)
			}) else {
				return Ok(false);
			};
			if prepared.animations().is_none() {
				if let Some(bank) = workspace.backend.session().animations() {
					candidate.synchronize_animation(bank)?;
				}
			}
			let restarted = prepared.animation_phase_restarts().to_vec();
			let evidence = RegionAnimationEvidence::inspect(&prepared, &gpu.scene, &candidate, workspace.backend.session().animations());
			workspace
				.backend
				.commit_world_region(prepared)
				.map_err(|error| error.to_string())?;
			let retired = std::mem::replace(&mut gpu.scene, candidate);
			gpu.revision = workspace.backend.session().scene_revision();
			gpu.change_cursor = workspace.backend.change_cursor();
			self.interaction.sync_game_status(workspace);
			self.interaction.clear_error();
			self.dirty = true;
			drop(shared);
			drop(retired);
			evidence.log();
			for entity in restarted {
				engine_logger::warn!(target: "world_streaming", "Region animation restarted after a saved source change: {}", entity.as_str());
			}
			Ok(true)
		});
		drop(live_animations);
		if let Some(gpu) = self.gpu.as_mut() {
			gpu.assets.prune_unused();
		}
		if matches!(result, Ok(false)) {
			return Ok(());
		}
		let settled_usage = {
			let shared = self
				.shared
				.lock()
				.map_err(|_| "Editor document lock is poisoned")?;
			let Some(session) = shared
				.as_ref()
				.filter(|workspace| workspace.generation == generation)
				.map(|workspace| workspace.backend.session())
				.filter(|session| session.owns_play_scene(&run_id, scene_generation))
			else {
				return Ok(());
			};
			self.gpu.as_ref().map(|gpu| {
				ResidencyUsage::measure(
					&gpu.assets,
					session.resident_regions().len(),
					session.animations(),
				)
			})
		};
		if let (Err(RegionApplyError::Budget(budget)), Some((_, stream)), Some(usage)) =
			(&result, &mut self.world_streaming, settled_usage)
		{
			stream.reject_budget(region.clone(), *budget, usage);
		}
		if let (Ok(true), Some(usage)) = (&result, settled_usage) {
			engine_logger::debug!(target: "world_streaming", "Region change committed: region={}, attach={}, elapsed_us={}, prefetch_us={}, cells={}, cpu_bytes={}, gpu_bytes={}",
				region.as_str(), attaching, started.elapsed().as_micros(), prefetch_us, usage.resident_cells, usage.retained_cpu_bytes, usage.live_gpu_bytes);
		}
		if let Some(telemetry) = &mut self.region_telemetry {
			telemetry.usage = settled_usage;
			telemetry.budget_block = self
				.world_streaming
				.as_ref()
				.and_then(|(_, stream)| stream.budget_block())
				.cloned();
			if result.is_ok() && telemetry.waiting_at.as_ref() == Some(&region) {
				telemetry.waiting_at = None;
			}
			let phase = match (&result, attaching) {
				(Err(_), _) => RegionStreamingPhase::Failed,
				(Ok(_), true) => RegionStreamingPhase::Loaded,
				(Ok(_), false) => RegionStreamingPhase::Unloaded,
			};
			let message = result.as_ref().err().map(ToString::to_string);
			telemetry.push(&region, phase, message.as_deref());
			self.interaction
				.update_region_streaming(Some(telemetry.status()));
		}
		if let Err(error @ RegionApplyError::Preparation(_)) = result {
			if let Some((_, stream)) = &mut self.world_streaming {
				if attaching {
					stream.reject(region);
				} else {
					stream.defer_detach(region);
				}
			}
			self.interaction
				.report(format!("Could not stream world region: {error}"));
		}
		Ok(())
	}
}
