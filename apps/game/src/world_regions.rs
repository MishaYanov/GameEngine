//! Standalone Player residency and safe movement at an unavailable boundary.

use super::*;
use runtime::world_streaming::{RegionApplyError, WorldStreaming, WorldStreamingView};

impl GameApp {
	pub(super) fn update_world_streaming(&mut self, allow_retry: bool) -> Result<(), String> {
		let (Some(stream), Some(status), Some(focus), Some(project), Some(requested)) = (
			&mut self.world_streaming,
			self.editor.play_status(),
			self.editor.streaming_focus(),
			self.editor.project(),
			self.editor.requested_regions(),
		) else {
			self.world_streaming_status = None;
			if let Some(stream) = &mut self.world_streaming {
				stream.suspend();
			}
			return Ok(());
		};
		stream.enter_world(&status.run_id, status.scene_generation);
		stream.set_requested_regions(requested);
		let previous_budget_status = budget_status(stream);
		if allow_retry && self.world_streaming_status.is_some() && self.input.just_pressed(Key::F8) {
			stream.retry_failed();
			self.world_streaming_status = None;
		}
		let retry_hint = if allow_retry { "  /  F8: Retry" } else { "" };
		let resident = self.editor.resident_regions();
		let assets = self
			.asset_manager
			.as_mut()
			.ok_or("Asset manager is unavailable")?;
		let usage = self.editor.streaming_usage(assets);
		let operation = match stream.poll_with_usage(
			WorldStreamingView {
				project,
				world: &status.scene_id,
				focus,
				resident: &resident,
				usage,
			},
			|region, reclaim| {
				if reclaim {
					self.editor.can_reclaim_region(region)
				} else {
					self.editor.can_detach_region(region)
				}
			},
		) {
			Ok(operation) => operation,
			Err(error) => {
				self.world_streaming_status = Some(format!("Could not load region{retry_hint}"));
				engine_logger::warn!(target: "world_streaming", "{error}");
				None
			}
		};
		if let Some(operation) = operation {
			let region = operation.region().clone();
			let attaching = operation.is_attach();
			let prefetch_us = operation
				.prefetch_elapsed()
				.map_or(0, |elapsed| elapsed.as_micros());
			let renderer = self.renderer.as_ref().ok_or("Renderer is unavailable")?;
			let started = Instant::now();
			match self
				.editor
				.apply_world_region(operation, &mut self.scene, assets, renderer)
			{
				Ok(()) => {
					let live = self.editor.streaming_usage(assets);
					engine_logger::debug!(target: "world_streaming", "Region change committed: region={}, attach={}, elapsed_us={}, prefetch_us={}, cells={}, cpu_bytes={}, gpu_bytes={}",
						region.as_str(), attaching, started.elapsed().as_micros(), prefetch_us, live.resident_cells, live.retained_cpu_bytes, live.live_gpu_bytes);
					self.world_streaming_status = None;
				}
				Err(RegionApplyError::Budget(budget)) => {
					let usage = self.editor.streaming_usage(assets);
					stream.reject_budget(region, budget, usage);
				}
				Err(error) => {
					let message = if attaching {
						stream.reject(region);
						"Region unavailable"
					} else {
						stream.defer_detach(region);
						"Could not unload region"
					};
					self.world_streaming_status = Some(format!("{message}{retry_hint}"));
					engine_logger::warn!(target: "world_streaming", "{error}");
				}
			}
		}
		let project = self
			.editor
			.project()
			.ok_or("Project configuration is unavailable")?;
		let blocked = stream.entry_blocked(
			project,
			&status.scene_id,
			focus,
			&self.editor.resident_regions(),
		);
		if let Some(message) = budget_status(stream) {
			if self.world_streaming_status.as_deref() != Some(&message) {
				engine_logger::warn!(target: "world_streaming", "{message}");
				self.world_streaming_status = Some(message);
			}
		} else {
			if previous_budget_status.is_some()
				&& self.world_streaming_status == previous_budget_status
			{
				self.world_streaming_status = None;
			}
			if blocked {
				self.world_streaming_status
					.get_or_insert_with(|| "Preparing next region".into());
			} else if self.world_streaming_status.as_deref() == Some("Preparing next region") {
				self.world_streaming_status = None;
			}
		}
		Ok(())
	}
}

fn budget_status(stream: &WorldStreaming) -> Option<String> {
	if let Some(block) = stream.budget_block() {
		Some(format!(
			"Region {} {}",
			block.scene_id.as_str(),
			block.budget
		))
	} else {
		stream
			.baseline_budget()
			.map(|budget| format!("Persistent world {budget}"))
	}
}
