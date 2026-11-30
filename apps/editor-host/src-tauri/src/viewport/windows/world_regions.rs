//! Bounded region adoption by the native Editor Play viewport.

use super::*;
use bridge::viewport::{RegionStreamingEventDto, RegionStreamingPhase, RegionStreamingStateDto};
use runtime::{
	scene_catalog::SceneId,
	world_streaming::{RegionOperation, WorldStreaming},
};
use std::collections::VecDeque;

const MAX_REGION_EVENTS: usize = 64;

pub(super) struct RegionTelemetry {
	run_id: String,
	generation: u64,
	started: Instant,
	waiting_at: Option<SceneId>,
	route_focus: Option<runtime::play_route_replay::RouteFocus>,
	events: VecDeque<RegionStreamingEventDto>,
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
		}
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
		session.streaming_focus().is_some()
			&& session
			.project()
			.regions_for(&status.scene_id)
			.next()
			.is_some()
			&& self.world_streaming.as_ref().is_none_or(|(owner, stream)| {
			*owner != workspace.generation
				|| !stream.has_scope(&status.run_id, status.scene_generation)
				|| stream.waiting()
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
				session.streaming_focus(),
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
			let operation = stream.poll(
				session.project(),
				&status.scene_id,
				focus,
				&resident,
				|region| session.can_detach_region(region),
			);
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
			let (prepared, region, attaching) = match operation {
				RegionOperation::Attach { region, document } => (
					session.prepare_region_attach(&region, document),
					region,
					true,
				),
				RegionOperation::Detach { region } => {
					(session.prepare_region_detach(&region), region, false)
				}
			};
			(
				workspace.generation,
				status.run_id,
				status.scene_generation,
				prepared,
				region,
				attaching,
			)
		};
		let (generation, run_id, scene_generation, prepared, region, attaching) = staged;
		let result = prepared.and_then(|mut prepared| {
			let gpu = self.gpu.as_mut().ok_or("Native viewport is unavailable")?;
			let mut candidate =
				gpu.scene
					.prepare_region_geometry(&mut prepared, &mut gpu.assets, &gpu.renderer)?;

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
			if let Some(bank) = workspace.backend.session().animations() {
				candidate.synchronize_animation(bank)?;
			}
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
			Ok(true)
		});
		if let Some(gpu) = self.gpu.as_mut() {
			gpu.assets.prune_unused();
		}
		if matches!(result, Ok(false)) {
			return Ok(());
		}
		if let Some(telemetry) = &mut self.region_telemetry {
			if result.is_ok() && telemetry.waiting_at.as_ref() == Some(&region) {
				telemetry.waiting_at = None;
			}
			let phase = match (&result, attaching) {
				(Err(_), _) => RegionStreamingPhase::Failed,
				(Ok(_), true) => RegionStreamingPhase::Loaded,
				(Ok(_), false) => RegionStreamingPhase::Unloaded,
			};
			telemetry.push(&region, phase, result.as_ref().err().map(String::as_str));
			self.interaction
				.update_region_streaming(Some(telemetry.status()));
		}
		if let Err(error) = result {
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
