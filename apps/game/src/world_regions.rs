//! Standalone Player residency and safe movement at an unavailable boundary.

use super::*;
use runtime::world_streaming::{RegionApplyError, WorldStreaming, WorldStreamingView};

impl GameApp {
	pub(super) fn update_world_streaming(&mut self, allow_retry: bool) -> Result<(), String> {
		let (Some(stream), Some(state), Some(project)) = (
			&mut self.world_streaming,
			self.editor.region_streaming_state(),
			self.editor.project(),
		) else {
			self.world_streaming_status = None;
			if let Some(stream) = &mut self.world_streaming {
				stream.suspend();
			}
			return Ok(());
		};
		stream.sync_requests(state);
		let focus = state.focus;
		let world = state.world.clone();
		if allow_retry && self.world_streaming_status.is_some() && self.input.just_pressed(Key::F8)
		{
			stream.retry_failed();
			self.world_streaming_status = None;
		}
		let resident = self.editor.resident_regions();
		let assets = self
			.asset_manager
			.as_mut()
			.ok_or("Asset manager is unavailable")?;
		let usage = self.editor.streaming_usage(assets);
		let operation = match stream.poll_with_usage(
			WorldStreamingView {
				project,
				world: &world,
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
				}
				Err(RegionApplyError::Budget(budget)) => {
					let usage = self.editor.streaming_usage(assets);
					stream.reject_budget(region, budget, usage);
				}
				Err(error) => {
					if attaching {
						stream.reject(region);
					} else {
						stream.defer_detach(region);
					}
					engine_logger::warn!(target: "world_streaming", "{error}");
				}
			}
		}
		let project = self
			.editor
			.project()
			.ok_or("Project configuration is unavailable")?;
		let blocked = stream.entry_blocked(project, &world, focus, &self.editor.resident_regions());
		if let Some(message) = budget_status(stream) {
			if self.world_streaming_status.as_deref() != Some(&message) {
				engine_logger::warn!(target: "world_streaming", "{message}");
				self.world_streaming_status = Some(message);
			}
		} else {
			self.world_streaming_status = region_status(stream, blocked, allow_retry);
		}
		Ok(())
	}
}

// A successful sibling load must not hide the remaining F8 retry prompt.
fn region_status(stream: &WorldStreaming, blocked: bool, allow_retry: bool) -> Option<String> {
	let retry_hint = if allow_retry { "  /  F8: Retry" } else { "" };
	if stream.has_failed_loads() {
		Some(format!("Could not load region{retry_hint}"))
	} else if stream.has_deferred_detaches() {
		Some(format!("Could not unload region{retry_hint}"))
	} else {
		blocked.then(|| "Preparing next region".into())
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

#[cfg(test)]
mod tests {
	use super::*;
	use runtime::scene_catalog::SceneId;
	use std::path::Path;

	#[test]
	fn retry_prompt_tracks_outstanding_regions_and_recording_mode() {
		let mut stream = WorldStreaming::new(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
		let broken = SceneId::new("annex").unwrap();
		stream.reject(broken.clone());
		assert_eq!(
			region_status(&stream, false, true).as_deref(),
			Some("Could not load region  /  F8: Retry")
		);
		assert_eq!(
			region_status(&stream, true, false).as_deref(),
			Some("Could not load region")
		);
		assert!(stream.retry_region(&broken));
		assert_eq!(
			region_status(&stream, true, false).as_deref(),
			Some("Preparing next region")
		);
		stream.defer_detach(broken);
		assert_eq!(
			region_status(&stream, false, false).as_deref(),
			Some("Could not unload region")
		);
		stream.suspend();
		assert_eq!(region_status(&stream, false, true), None);
	}
}
