use super::EditorSession;
use crate::{
	SceneData,
	scene_catalog::SceneId,
	simulation_session::{PreparedRegionChange, SimulationSession, WorldRegionState},
	world::WorldChange,
};
use std::{collections::HashSet, sync::Arc};

/// Borrow just the active world's streaming inputs. Checking for work each frame
/// should not build a gameplay HUD, sequence presentation, or resident list.
#[derive(Clone, Copy)]
pub struct RegionStreamingState<'a> {
	pub run_id: &'a str,
	pub scene_generation: u64,
	pub world: &'a SceneId,
	pub focus: [f32; 3],
	pub requested: &'a HashSet<SceneId>,
}

impl EditorSession {
	pub fn region_streaming_state(&self) -> Option<RegionStreamingState<'_>> {
		let play = self.play.as_ref()?;
		let active = play.active();
		let world = active.scene_id();
		self.project.regions_for(world).next()?;
		Some(RegionStreamingState {
			run_id: play.run_id(),
			scene_generation: play.scene_generation(),
			world,
			focus: active.region_streaming_focus()?,
			requested: active.requested_regions(),
		})
	}

	pub fn resident_regions(&self) -> Vec<SceneId> {
		self.play
			.as_ref()
			.map(|play| play.active().resident_regions())
			.unwrap_or_default()
	}

	pub fn streaming_focus(&self) -> Option<[f32; 3]> {
		self.play.as_ref()?.active().streaming_focus()
	}

	pub fn region_streaming_focus(&self) -> Option<[f32; 3]> {
		self.play.as_ref()?.active().region_streaming_focus()
	}

	pub fn requested_regions(&self) -> Option<&HashSet<SceneId>> {
		Some(self.play.as_ref()?.active().requested_regions())
	}

	pub fn scene_entity_handle(
		&self,
		scene_id: &SceneId,
		key: &crate::EntityKey,
	) -> Option<crate::runtime_lifecycle::RuntimeEntityHandle> {
		self.play
			.as_ref()?
			.active()
			.scene_entity_handle(scene_id, key)
	}

	pub fn can_detach_region(&self, scene_id: &SceneId) -> bool {
		self.region_session()
			.is_ok_and(|session| session.can_detach_region(scene_id))
	}

	pub fn can_reclaim_region(&self, scene_id: &SceneId) -> bool {
		self.region_session()
			.is_ok_and(|session| session.can_reclaim_region(scene_id))
	}

	pub fn prepare_region_attach(
		&self,
		scene_id: &SceneId,
		document: Arc<SceneData>,
	) -> Result<PreparedRegionChange, String> {
		self.region_session()?
			.prepare_region_attach(scene_id, document)
	}

	pub fn prepare_region_attach_with_animation_bindings(
		&self,
		scene_id: &SceneId,
		document: Arc<SceneData>,
		bindings: crate::animation::PreparedAnimationBindings,
	) -> Result<PreparedRegionChange, String> {
		self.region_session()?
			.prepare_region_attach_with_animation_bindings(scene_id, document, bindings)
	}

	pub fn prepare_region_detach(
		&self,
		scene_id: &SceneId,
	) -> Result<PreparedRegionChange, String> {
		self.region_session()?.prepare_region_detach(scene_id)
	}

	pub fn prepare_region_reclaim(
		&self,
		scene_id: &SceneId,
	) -> Result<PreparedRegionChange, String> {
		self.region_session()?.prepare_region_reclaim(scene_id)
	}

	pub fn commit_region_change(
		&mut self,
		prepared: PreparedRegionChange,
	) -> Result<WorldChange, String> {
		self.region_session()?;
		self.ensure_revision_capacity()?;
		let change = self
			.play
			.as_mut()
			.expect("validated Play session")
			.active_mut()
			.commit_region_change(prepared)?;
		self.scene_revision += 1;
		Ok(change)
	}

	pub fn capture_region_state(&self) -> Result<WorldRegionState, String> {
		self.region_session()?.capture_region_state()
	}

	pub fn restore_region_state(&mut self, state: WorldRegionState) -> Result<(), String> {
		self.region_session()?;
		self.play
			.as_mut()
			.expect("validated Play session")
			.active_mut()
			.restore_region_state(state)
	}

	fn region_session(&self) -> Result<&SimulationSession, String> {
		self.require_no_transaction()?;
		let play = self
			.play
			.as_ref()
			.ok_or("Start Play before streaming a world region")?;
		if play.pending_transition().is_some() {
			return Err("A full scene transition is pending".into());
		}
		Ok(play.active())
	}
}
