//! Retained authored documents. Filesystem preparation remains with the host.
mod budget;
use super::*;
#[cfg(test)]
use crate::scene_catalog::MAX_PROJECT_SCENES;
use crate::{command::SceneStateDto, scene_catalog::SceneDescriptor};
pub(super) use budget::DocumentCostCache;
use budget::MAX_RETAINED_DOCUMENT_BYTES;
#[cfg(test)]
use budget::document_cost;

#[derive(Clone)]
pub(super) struct SceneDraft {
	pub data: Arc<SceneData>,
	pub saved: Arc<SceneData>,
	pub saved_path: Option<String>,
	pub selection: Vec<EntityKey>,
}

impl EditorSession {
	pub const MAX_RETAINED_DOCUMENT_BYTES: usize = MAX_RETAINED_DOCUMENT_BYTES;
	pub fn validate_all_documents(&self) -> Result<(), String> {
		for entry in self.project.scenes.iter() {
			let data = self.scene_document(entry.id())?;
			self.project.validate_scene_for(entry.id(), &data)?;
		}
		Ok(())
	}
	/// Grouped edits require one durable checkpoint before publishing any document.
	pub fn has_grouped_edits(&self) -> bool {
		self.history.has_grouped_edits()
	}

	pub fn active_scene_id(&self) -> &SceneId {
		&self.active_scene_id
	}

	pub fn scene_document(&self, id: &SceneId) -> Result<Arc<SceneData>, String> {
		self.project.scenes.get(id).map_err(|e| e.to_string())?;
		self.draft_data(id).map(Arc::clone)
	}

	/// Asset replacement must protect references in working, saved and restorable scenes.
	pub fn try_for_each_retained_entity(
		&self,
		mut visit: impl FnMut(&crate::scene_data::EntityData) -> Result<(), String>,
	) -> Result<(), String> {
		self.try_for_each_retained_document(|document| {
			document.entities.iter().try_for_each(&mut visit)
		})?;
		self.history.retained_entities().try_for_each(visit)
	}

	/// Check limits per resident document. Working and saved versions are
	/// separate scenes, while history patches may contain only isolated entities.
	pub fn try_for_each_retained_document(
		&self,
		mut visit: impl FnMut(&SceneData) -> Result<(), String>,
	) -> Result<(), String> {
		let scenes = std::iter::once((&self.data, &self.saved)).chain(
			self.drafts
				.values()
				.map(|draft| (&draft.data, &draft.saved)),
		);
		for (working, saved) in scenes {
			visit(working)?;
			if !Arc::ptr_eq(working, saved) {
				visit(saved)?;
			}
		}
		Ok(())
	}

	pub fn scene_states(&self) -> Vec<SceneStateDto> {
		let mut states: Vec<_> = self
			.project
			.scenes
			.iter()
			.map(|entry| {
				let dirty = self.scene_dirty(entry);
				SceneStateDto {
					id: entry.id().clone(),
					asset_path: entry.asset_path().to_owned(),
					loaded: dirty.is_some(),
					dirty: dirty.unwrap_or(false),
				}
			})
			.collect();
		states.sort_by(|a, b| a.id.as_str().cmp(b.id.as_str()));
		states
	}

	pub fn active_scene_dirty(&self) -> bool {
		snapshots_differ(&self.data, &self.saved)
			|| self.saved_path.as_deref() != self.project.scene_path(&self.active_scene_id).ok()
	}

	pub(super) fn scene_dirty(&self, entry: &SceneDescriptor) -> Option<bool> {
		let (data, saved, saved_path) = if entry.id() == &self.active_scene_id {
			(&self.data, &self.saved, self.saved_path.as_deref())
		} else {
			let draft = self.drafts.get(entry.id())?;
			(&draft.data, &draft.saved, draft.saved_path.as_deref())
		};
		Some(snapshots_differ(data, saved) || saved_path != Some(entry.asset_path()))
	}

	fn draft_data(&self, id: &SceneId) -> Result<&Arc<SceneData>, String> {
		if id == &self.active_scene_id {
			Ok(&self.data)
		} else {
			self.drafts
				.get(id)
				.map(|draft| &draft.data)
				.ok_or_else(|| "Scene document is not loaded".into())
		}
	}

	fn active_draft(&self) -> SceneDraft {
		SceneDraft {
			data: Arc::clone(&self.data),
			saved: Arc::clone(&self.saved),
			saved_path: self.saved_path.clone(),
			selection: self.selection.clone(),
		}
	}

	fn draft(&self, id: &SceneId) -> Result<SceneDraft, String> {
		if id == &self.active_scene_id {
			Ok(self.active_draft())
		} else {
			self.drafts
				.get(id)
				.cloned()
				.ok_or_else(|| "Scene document is not loaded".into())
		}
	}

	/// Used only while constructing/replacing a candidate workspace.
	pub fn load_saved_scenes(
		&mut self,
		documents: Vec<(SceneId, SceneData)>,
	) -> Result<(), String> {
		let mut staged = self.drafts.clone();
		let mut unique = HashSet::new();
		for (id, mut data) in documents {
			if !unique.insert(id.clone()) || id == self.active_scene_id || staged.contains_key(&id)
			{
				return Err("A loaded scene ID must be distinct and inactive".into());
			}
			data.refresh_game_camera_projection()?;
			self.project.validate_scene_for(&id, &data)?;
			let data = Arc::new(data);
			staged.insert(
				id.clone(),
				SceneDraft {
					saved: Arc::clone(&data),
					data,
					saved_path: Some(self.project.scene_path(&id)?.to_owned()),
					selection: Vec::new(),
				},
			);
		}
		Self::document_budget(
			&self.active_scene_id,
			&self.data,
			&self.saved,
			&staged,
			None,
			&mut self.document_costs,
		)?;
		self.drafts = staged;
		Ok(())
	}

	/// Restore checked authoring snapshots against the already loaded disk baselines.
	/// A recovered project starts a new undo boundary and keeps its changes dirty.
	pub(crate) fn restore_recovery(
		&mut self,
		project: ProjectData,
		active_id: SceneId,
		documents: Vec<(SceneId, SceneData)>,
	) -> Result<(), String> {
		self.require_edit()?;
		self.require_no_transaction()?;
		if self.is_dirty() {
			return Err("Recovery can only replace a clean workspace".into());
		}
		self.ensure_revision_capacity()?;
		project
			.scenes
			.get(&active_id)
			.map_err(|error| error.to_string())?;
		let mut replacements = HashMap::new();
		for (id, mut document) in documents {
			document.refresh_game_camera_projection()?;
			project.validate_scene_for(&id, &document)?;
			if replacements.insert(id, Arc::new(document)).is_some() {
				return Err("Recovery contains a duplicate scene".into());
			}
		}
		let mut drafts = HashMap::new();
		for entry in project.scenes.iter() {
			let id = entry.id();
			let disk_draft = self
				.project
				.scenes
				.get(id)
				.ok()
				.and_then(|_| self.draft(id).ok());
			let replacement = replacements.remove(id);
			let draft = match (disk_draft, replacement) {
				(Some(mut draft), replacement) => {
					if let Some(document) = replacement {
						draft.data = document;
					}
					draft.selection.clear();
					draft
				}
				(None, Some(document)) => SceneDraft {
					data: Arc::clone(&document),
					saved: document,
					saved_path: None,
					selection: Vec::new(),
				},
				(None, None) => return Err("Recovery lacks a new scene's authored document".into()),
			};
			project.validate_scene_for(id, &draft.data)?;
			drafts.insert(id.clone(), draft);
		}
		let active = drafts
			.remove(&active_id)
			.ok_or("Recovery active scene is missing")?;
		let mut costs = DocumentCostCache::default();
		Self::document_budget(
			&active_id,
			&active.data,
			&active.saved,
			&drafts,
			None,
			&mut costs,
		)?;
		self.active_scene_id = active_id;
		self.data = active.data;
		self.saved = active.saved;
		self.saved_path = active.saved_path;
		self.selection = active.selection;
		self.drafts = drafts;
		self.document_costs = costs;
		self.project = Arc::new(project);
		self.history = History::default();
		self.scene_revision += 1;
		self.bump();
		Ok(())
	}

	pub fn mark_scene_saved_by_id(&mut self, id: &SceneId) -> Result<(), String> {
		self.require_no_transaction()?;
		self.ensure_revision_capacity()?;
		if id == &self.active_scene_id {
			return self.mark_scene_saved();
		}
		let path = self.project.scene_path(id)?.to_owned();
		let draft = self
			.drafts
			.get_mut(id)
			.ok_or("Scene document is not loaded")?;
		if snapshots_differ(&draft.data, &draft.saved) || draft.saved_path.as_deref() != Some(&path)
		{
			draft.saved = Arc::clone(&draft.data);
			draft.saved_path = Some(path);
			self.bump();
		}
		Ok(())
	}

	fn activate(&mut self, id: SceneId, draft: SceneDraft) {
		if id != self.active_scene_id {
			let outgoing = self.active_draft();
			self.drafts.insert(self.active_scene_id.clone(), outgoing);
			self.drafts.remove(&id);
			self.active_scene_id = id;
		}
		self.data = draft.data;
		self.saved = draft.saved;
		self.saved_path = draft.saved_path;
		self.selection = draft.selection;
		self.scene_revision += 1;
	}

	pub(super) fn switch_scene(&mut self, id: SceneId) -> Result<(), String> {
		self.require_edit()?;
		self.require_no_transaction()?;
		self.project.scenes.get(&id).map_err(|e| e.to_string())?;
		if id == self.active_scene_id {
			return Ok(());
		}
		let draft = self.draft(&id)?;
		self.project.validate_scene_for(&id, &draft.data)?;
		validate_selection(&draft.data, &draft.selection)?;
		self.check_document_budget(None)?;
		self.activate(id, draft);
		self.bump();
		engine_logger::info!(target: "engine_core::editor", "Authored scene switched: revision={}", self.revision);
		Ok(())
	}

	pub(super) fn add_scene(
		&mut self,
		id: SceneId,
		path: String,
		data: SceneData,
	) -> Result<(), String> {
		self.require_edit()?;
		self.require_no_transaction()?;
		self.prune_retired_documents();
		if self.drafts.contains_key(&id) || id == self.active_scene_id {
			return Err("Scene ID is retained by document history; generate a new ID".into());
		}
		let mut project = (*self.project).clone();
		project
			.scenes
			.insert(SceneDescriptor::new(id.clone(), path)?)
			.map_err(|e| e.to_string())?;
		project.validate_scene_for(&id, &data)?;
		let data = Arc::new(data);
		let draft = SceneDraft {
			data: Arc::clone(&data),
			saved: data,
			saved_path: None,
			selection: Vec::new(),
		};
		let mut staged = self.drafts.clone();
		staged.insert(id.clone(), draft.clone());
		Self::document_budget(
			&self.active_scene_id,
			&self.data,
			&self.saved,
			&staged,
			None,
			&mut self.document_costs,
		)?;

		self.commit_project(
			(*self.data).clone(),
			project,
			self.selection.clone(),
			"Add scene",
		)?;
		self.drafts.insert(id, draft);
		Ok(())
	}

	pub(crate) fn apply_world_grid(
		&mut self,
		expected_revision: u64,
		draft: &crate::project::WorldGridDraft,
	) -> Result<(), String> {
		self.require_edit()?;
		self.require_no_transaction()?;
		if self.revision() != expected_revision {
			return Err("The project changed before applying the world grid".into());
		}
		self.prune_retired_documents();
		let (preview, project) = self.project.plan_world_grid(draft)?;
		let mut staged = self.drafts.clone();
		for cell in preview.cells {
			let data = Arc::new(cell.blank_scene()?);
			project.validate_scene_for(&cell.scene_id, &data)?;
			if staged
				.insert(
					cell.scene_id,
					SceneDraft {
						data: Arc::clone(&data),
						saved: data,
						saved_path: Some(cell.asset_path),
						selection: Vec::new(),
					},
				)
				.is_some()
			{
				return Err("A grid scene ID is retained by document history".into());
			}
		}
		Self::document_budget(
			&self.active_scene_id,
			&self.data,
			&self.saved,
			&staged,
			None,
			&mut self.document_costs,
		)?;
		self.commit_project(
			(*self.data).clone(),
			project,
			self.selection.clone(),
			"Create world grid",
		)?;
		self.drafts = staged;
		Ok(())
	}

	pub(super) fn remove_scene(&mut self, id: SceneId) -> Result<(), String> {
		self.require_edit()?;
		self.require_no_transaction()?;
		if id == self.active_scene_id || id == self.project.startup_scene_id {
			return Err(
				"Switch away and choose another startup scene before removing this scene".into(),
			);
		}
		self.project.scenes.get(&id).map_err(|e| e.to_string())?;
		if self.scene_states().iter().any(|s| s.id == id && s.dirty) {
			return Err("Save the scene before removing it from the catalog".into());
		}
		let mut project = (*self.project).clone();
		project.scenes.remove(&id).map_err(|e| e.to_string())?;
		project.behaviors.retain(|b| b.scene_id != id);
		project.world_regions.retain(|region| region.scene != id && region.world != id);
		project.region_controls.retain(|control| project.world_regions.iter().any(|region| region.scene == control.scene));
		project.world_lods.retain(|lod| lod.world != id && lod.canopy.as_ref().is_none_or(|canopy| canopy.scene != id));
		project.world_residency.retain(|residency| project.world_regions.iter().any(|region| region.world == residency.world));
		project
			.biome_assignments
			.retain(|assignment| assignment.scene_id != id);
		self.commit_project(
			(*self.data).clone(),
			project,
			self.selection.clone(),
			"Remove scene",
		)
	}

	pub(super) fn set_startup_scene(&mut self, id: SceneId) -> Result<(), String> {
		self.require_edit()?;
		self.require_no_transaction()?;
		self.project.scenes.get(&id).map_err(|e| e.to_string())?;
		let mut project = (*self.project).clone();
		project.startup_scene_id = id;
		self.commit_project(
			(*self.data).clone(),
			project,
			self.selection.clone(),
			"Set startup scene",
		)
	}

	pub(super) fn change_scene_path(&mut self, id: SceneId, path: String) -> Result<(), String> {
		self.require_edit()?;
		self.require_no_transaction()?;
		let mut project = (*self.project).clone();
		project
			.scenes
			.change_path(&id, path)
			.map_err(|e| e.to_string())?;
		self.commit_project(
			(*self.data).clone(),
			project,
			self.selection.clone(),
			"Change scene path",
		)
	}

	pub(super) fn validate_project_documents(
		&self,
		project: &ProjectData,
		id: &SceneId,
		data: &SceneData,
	) -> Result<(), String> {
		project.validate_scene_for(id, data)?;
		for entry in project.scenes.iter().filter(|entry| entry.id() != id) {
			let scene = entry.id();
			if let Ok(data) = self.draft_data(scene) {
				project.validate_scene_for(scene, data)?;
				continue;
			}
			let binding = |project: &ProjectData| {
				project.environment.profile_for(scene)
					.and_then(|profile| profile.member(scene))
					.map(|member| (member.sun.clone(), member.precipitation.clone()))
					.unwrap_or_default()
			};
			let previous = binding(&self.project);
			let next = binding(project);
			if (next.0.is_some() && next.0 != previous.0)
				|| (next.1.is_some() && next.1 != previous.1)
			{
				return Err(format!("Load scene {} to verify its new environment bindings", scene.as_str()));
			}
		}
		Ok(())
	}

	/// Read a cell's current working draft and selection as a mutation candidate.
	pub(super) fn batch_source(&self, id: &SceneId) -> Result<(SceneData, Vec<EntityKey>), String> {
		let draft = self.draft(id)?;
		Ok(((*draft.data).clone(), draft.selection))
	}

	/// Stage every replacement against the same retained workspace before recording one undo.
	pub(super) fn commit_scene_batch(
		&mut self,
		replacements: Vec<(SceneId, SceneData, Vec<EntityKey>)>,
		label: &str,
	) -> Result<(), String> {
		self.commit_project_scene_batch(replacements, Arc::clone(&self.project), label)
	}

	pub(super) fn commit_project_scene_batch(
		&mut self,
		replacements: Vec<(SceneId, SceneData, Vec<EntityKey>)>,
		project: Arc<ProjectData>,
		label: &str,
	) -> Result<(), String> {
		self.commit_scene_batch_after(replacements, project, label, || Ok(()))
	}

	pub(crate) fn publish_world_builder(
		&mut self,
		expected: u64,
		replacements: Vec<(SceneId, SceneData)>,
		publish: impl FnOnce() -> Result<(), String>,
	) -> Result<(), String> {
		if expected != self.revision() || replacements.is_empty() {
			return Err("Preview the current world before applying".into());
		}
		let mut changes = Vec::with_capacity(replacements.len());
		for (scene, data) in replacements {
			if scene != self.active_scene_id && !self.project.regions_for(&self.active_scene_id).any(|r| r.scene == scene) {
				return Err("World edit is outside its owning scene".into());
			}
			let mut selection = self.draft(&scene)?.selection;
			let retained: HashSet<_> = data.entities.iter().map(|e| &e.key).collect();
			selection.retain(|key| retained.contains(key));
			changes.push((scene, data, selection));
		}
		self.commit_scene_batch_after(changes, Arc::clone(&self.project), "Generate world", publish)
	}

	/// Validate all affected scenes and reserve undo capacity before publishing immutable assets.
	fn commit_scene_batch_after(
		&mut self,
		replacements: Vec<(SceneId, SceneData, Vec<EntityKey>)>,
		project: Arc<ProjectData>,
		label: &str,
		publish: impl FnOnce() -> Result<(), String>,
	) -> Result<(), String> {
		self.require_edit()?;
		self.require_no_transaction()?;
		self.ensure_revision_capacity()?;
		let id = self.active_scene_id.clone();
		let mut primary = self.active_draft();
		let mut inactive = self.drafts.clone();
		let mut primary_patch = None;
		let mut related = Vec::with_capacity(replacements.len());
		let project_changed = !Arc::ptr_eq(&project, &self.project) && project != self.project;
		let mut unique = HashSet::new();
		for (scene, mut next, selection) in replacements {
			if !unique.insert(scene.clone()) {
				return Err("A grouped edit contains a duplicate scene".into());
			}
			let mut draft = self.draft(&scene)?;
			crate::linked_prefab::capture_overrides(&draft.data, &mut next)?;
			next.refresh_game_camera_projection()?;
			project.validate_scene_for(&scene, &next)?;
			validate_selection(&next, &selection)?;
			if next == *draft.data {
				continue;
			}
			let patch = Patch::between(
				&draft.data,
				&next,
				&self.project,
				if scene == id { &project } else { &self.project },
				&draft.selection,
				&selection,
				label.to_owned(),
			)?
				.in_scene(scene.clone());
			draft.data = Arc::new(next);
			draft.selection = selection;
			if scene == id {
				primary = draft;
				primary_patch = Some(patch);
			} else {
				inactive.insert(scene, draft);
				related.push(patch);
			}
		}
		if primary_patch.is_none() && related.is_empty() && !project_changed {
			return Ok(());
		}
		if project_changed {
			if !unique.contains(&id) {
				project.validate_scene_for(&id, &primary.data)?;
			}
			for entry in project.scenes.iter() {
				if !unique.contains(entry.id()) && let Some(draft) = inactive.get(entry.id()) {
					project.validate_scene_for(entry.id(), &draft.data)?;
				}
			}
		}
		Self::document_budget(
			&id,
			&primary.data,
			&primary.saved,
			&inactive,
			None,
			&mut self.document_costs,
		)?;
		let primary_patch = match primary_patch {
			Some(patch) => patch,
			None => Patch::between(
				&primary.data,
				&primary.data,
				&self.project,
				&project,
				&primary.selection,
				&primary.selection,
				label.to_owned(),
			)?
				.in_scene(id.clone()),
		};
		self.history.record_after(primary_patch.with_related(related), publish)?;
		self.drafts = inactive;
		self.activate(id, primary);
		if project_changed {
			self.project = project;
		}
		self.bump();
		Ok(())
	}

	pub(super) fn restore_history(&mut self, redo: bool) -> Result<(), String> {
		self.require_edit()?;
		self.require_no_transaction()?;
		let Some(id) = self.history.target_scene(redo).cloned() else {
			return Ok(());
		};
		self.ensure_revision_capacity()?;
		let mut draft = self.draft(&id)?;
		let Some((data, project, selection)) =
			self.history
				.preview_restore(&draft.data, &self.project, redo)?
		else {
			return Ok(());
		};
		validate_selection(&data, &selection)?;
		let related = self.history.preview_related(&project, redo, |scene| {
			self.draft_data(scene).map(Arc::clone)
		})?;
		if related.is_empty() {
			self.validate_project_documents(&project, &id, &data)?;
		} else {
			project.validate_scene_for(&id, &data)?;
			let replacements: HashSet<_> = related.iter().map(|(scene, _, _)| scene).collect();
			for entry in project.scenes.iter().filter(|entry| entry.id() != &id) {
				// History validated each replacement against the restored project.
				if !replacements.contains(entry.id()) && let Ok(data) = self.draft_data(entry.id()) {
					project.validate_scene_for(entry.id(), data)?;
				}
			}
		}
		draft.data = Arc::new(data);
		draft.selection = selection;
		if related.is_empty() {
			self.check_document_budget(Some((&id, &draft.data)))?;
		} else {
			let mut inactive = self.drafts.clone();
			if id != self.active_scene_id {
				inactive.remove(&id);
				inactive.insert(self.active_scene_id.clone(), self.active_draft());
			}
			for (scene, next, selection) in related {
				let candidate = inactive
					.get_mut(&scene)
					.ok_or("Grouped history scene is missing")?;
				candidate.data = Arc::new(next);
				candidate.selection = selection;
			}
			Self::document_budget(
				&id,
				&draft.data,
				&draft.saved,
				&inactive,
				None,
				&mut self.document_costs,
			)?;
			self.drafts = inactive;
			self.active_scene_id = id.clone();
		}
		self.history.commit_restore(redo);
		self.activate(id, draft);
		self.project = Arc::new(project);
		self.bump();
		engine_logger::debug!(target: "engine_core::editor", "History restored: redo={redo}, revision={}", self.revision);
		Ok(())
	}

	fn prune_retired_documents(&mut self) {
		let retained = self.history.retained_scene_ids();
		self.drafts
			.retain(|id, _| self.project.scenes.get(id).is_ok() || retained.contains(id));
	}
}

#[cfg(test)]
#[path = "../../tests/unit/editor/scene_documents.rs"]
mod tests;
