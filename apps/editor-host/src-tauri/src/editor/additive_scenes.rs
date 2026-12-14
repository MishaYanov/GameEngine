//! Session-local Scene viewport membership. Scene documents remain separate.

use super::{Arc, EditorWorkspace, SceneData, SceneId};
use serde::Serialize;

const MAX_SCENES: usize = 5;

#[derive(Default)]
pub(super) struct AdditiveSceneSet {
	ids: Vec<SceneId>,
}

#[derive(Serialize)]
pub struct AdditiveScenesDto {
	scene_ids: Vec<SceneId>,
	max_scenes: usize,
}

impl AdditiveSceneSet {
	pub(super) fn activate(&mut self, outgoing: &SceneId, incoming: &SceneId) {
		if self.ids.is_empty() || self.ids.contains(incoming) {
			return;
		}
		// Opening a scene outside the set replaces the primary slot. Explicit
		// references stay visible, and the outgoing document remains retained.
		self.ids.retain(|id| id != outgoing);
		self.ids.push(incoming.clone());
		self.sort();
	}

	fn set(&mut self, active: &SceneId, id: SceneId, visible: bool) -> Result<(), String> {
		if &id == active {
			return Err("The active scene always belongs to the current view".into());
		}
		if visible {
			if self.ids.contains(&id) {
				return Ok(());
			}
			if self.ids.len() >= MAX_SCENES {
				return Err(format!(
					"Additive editing supports up to {MAX_SCENES} scenes"
				));
			}
			if self.ids.is_empty() {
				self.ids.push(active.clone());
			}
			self.ids.push(id);
			self.sort();
		} else {
			self.ids.retain(|candidate| candidate != &id);
			if self.ids.len() <= 1 {
				self.ids.clear();
			}
		}
		Ok(())
	}

	fn sort(&mut self) {
		self.ids
			.sort_by(|left, right| left.as_str().cmp(right.as_str()));
	}
}

impl EditorWorkspace {
	pub(crate) fn additive_scenes(&self) -> AdditiveScenesDto {
		let session = self.backend.session();
		let mut ids = self
			.additive_scenes
			.ids
			.iter()
			.filter(|id| session.project().scenes.get(id).is_ok())
			.cloned()
			.collect::<Vec<_>>();
		if ids.is_empty() {
			ids.push(session.active_scene_id().clone());
		}
		AdditiveScenesDto {
			scene_ids: ids,
			max_scenes: MAX_SCENES,
		}
	}

	pub(crate) fn set_additive_scene(
		&mut self,
		revision: u64,
		id: SceneId,
		visible: bool,
	) -> Result<AdditiveScenesDto, String> {
		self.check_revision(revision)?;
		let session = self.backend.session();
		if session.is_playing() || session.has_transaction() {
			return Err(
				"Stop Play and finish the current edit before changing additive scenes".into(),
			);
		}
		session.scene_document(&id)?;
		self.additive_scenes
			.ids
			.retain(|id| session.project().scenes.get(id).is_ok());
		self.additive_scenes
			.set(session.active_scene_id(), id, visible)?;
		Ok(self.additive_scenes())
	}

	pub(crate) fn additive_scene_documents(&self) -> Vec<(SceneId, Arc<SceneData>)> {
		let session = self.backend.session();
		self.additive_scenes
			.ids
			.iter()
			.filter(|id| *id != session.active_scene_id())
			.filter_map(|id| Some((id.clone(), session.scene_document(id).ok()?)))
			.collect()
	}
}
