//! Native application of a staged, same-world region change.

use super::SceneEditor;
use crate::{
	assets::AssetManager,
	scene::Scene,
	scene_catalog::SceneId,
	world_streaming::{RegionAnimationEvidence, RegionApplyError, RegionOperation, ResidencyUsage},
};
use engine_core::editor::RegionStreamingState;
use renderer::WindowRenderer;

impl SceneEditor {
	pub fn region_streaming_state(&self) -> Option<RegionStreamingState<'_>> {
		self.session.as_ref()?.region_streaming_state()
	}

	pub fn play_route_focus(&self) -> Option<engine_core::play_route_replay::RouteFocus> {
		self.session.as_ref()?.play_route_focus()
	}

	pub fn streaming_focus(&self) -> Option<[f32; 3]> {
		self.session.as_ref()?.region_streaming_focus()
	}

	pub fn resident_regions(&self) -> Vec<SceneId> {
		self.session
			.as_ref()
			.map_or_else(Vec::new, |session| session.resident_regions())
	}

	pub fn requested_regions(&self) -> Option<&std::collections::HashSet<SceneId>> {
		self.session.as_ref()?.requested_regions()
	}

	pub fn can_detach_region(&self, scene_id: &SceneId) -> bool {
		self.session
			.as_ref()
			.is_some_and(|session| session.can_detach_region(scene_id))
	}

	pub fn can_reclaim_region(&self, scene_id: &SceneId) -> bool {
		self.session
			.as_ref()
			.is_some_and(|session| session.can_reclaim_region(scene_id))
	}

	pub fn streaming_usage(&self, assets: &AssetManager) -> ResidencyUsage {
		ResidencyUsage::measure(
			assets,
			self.resident_regions().len(),
			self.session
				.as_ref()
				.and_then(|session| session.animations()),
		)
	}

	pub fn apply_world_region(
		&mut self,
		operation: RegionOperation,
		scene: &mut Scene,
		assets: &mut AssetManager,
		renderer: &WindowRenderer,
	) -> Result<(), RegionApplyError> {
		let session = self.session.as_mut().ok_or("Play has stopped")?;
		let status = session.play_status().ok_or("Play has stopped")?;
		let limits = session.project().residency_for(&status.scene_id);
		let mut prepared = match operation {
			RegionOperation::Attach {
				region,
				document,
				animations,
				..
			} => session
				.prepare_region_attach_with_animation_bindings(&region, document, animations)?,
			RegionOperation::Detach { region } => session.prepare_region_detach(&region)?,
			RegionOperation::Reclaim { region } => session.prepare_region_reclaim(&region)?,
		};
		let install = (|| {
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
			let mut candidate = scene.prepare_budgeted_region(
				&mut prepared,
				assets,
				renderer,
				limits,
				&live_animations,
				&session.project().visibility,
			)?;
			if prepared.animations().is_none()
				&& let Some(bank) = session.animations()
			{
				candidate.synchronize_animation(bank)?;
			}
			let restarted = prepared.animation_phase_restarts().to_vec();
			let evidence = RegionAnimationEvidence::inspect(
				&prepared,
				scene,
				&candidate,
				session.animations(),
			);
			session.commit_region_change(prepared)?;
			candidate.synchronize_materials(session.play_materials());
			*scene = candidate;
			evidence.log();
			for entity in restarted {
				engine_logger::warn!(target: "world_streaming", "Region animation restarted after a saved source change: {}", entity.as_str());
			}
			Ok(())
		})();
		assets.prune_unused();
		install
	}
}
