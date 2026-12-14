use crate::{
	EntityKey,
	npc_navigation::SceneNavigation,
	project::ProjectData,
	scene_catalog::SceneId,
	scene_data::{
		CameraData, EntityData, FolderRecord, LightData, SceneData, SceneEnvironment,
		SceneOrganization,
	},
};
use std::{
	collections::{HashMap, HashSet, VecDeque},
	mem::size_of,
};
const MAX_HISTORY_BYTES: usize = 16 * 1024 * 1024;
const MAX_HISTORY_RECORDS: usize = 128;
// Both stacks may retain their allocated slots after records move between
// them. Reserve space for those slots as well as each patch's owned payload.
const HISTORY_PAYLOAD_BUDGET: usize =
	MAX_HISTORY_BYTES - 2 * MAX_HISTORY_RECORDS * size_of::<Patch>();
#[derive(Clone)]
struct Change {
	key: EntityKey,
	before: Option<(usize, EntityData)>,
	after: Option<(usize, EntityData)>,
}
pub(super) struct Patch {
	scene_id: SceneId,
	changes: Vec<Change>,
	related: Vec<Patch>,
	project: Option<(ProjectData, ProjectData)>,
	camera: Option<(CameraData, CameraData)>,
	default_game_camera: Option<(Option<EntityKey>, Option<EntityKey>)>,
	lights: Option<(Vec<LightData>, Vec<LightData>)>,
	bindings: Option<(
		std::collections::BTreeMap<String, EntityKey>,
		std::collections::BTreeMap<String, EntityKey>,
	)>,
	organization: Option<(SceneOrganization, SceneOrganization)>,
	environment: Option<(SceneEnvironment, SceneEnvironment)>,
	navigation: Option<(Option<SceneNavigation>, Option<SceneNavigation>)>,
	selection: (Vec<EntityKey>, Vec<EntityKey>),
	bytes: usize,
	label: String,
}
impl Patch {
	pub fn in_scene(mut self, id: SceneId) -> Self {
		self.bytes = self.bytes.saturating_add(id.as_str().len());
		self.scene_id = id;
		self
	}
	pub fn with_related(mut self, related: Vec<Patch>) -> Self {
		self.bytes = related
			.iter()
			.fold(self.bytes, |bytes, patch| bytes.saturating_add(patch.bytes));
		self.bytes = self
			.bytes
			.saturating_add(related.capacity().saturating_sub(related.len()) * size_of::<Patch>());
		self.related = related;
		self
	}

	fn all(&self) -> impl Iterator<Item=&Self> {
		std::iter::once(self).chain(&self.related)
	}

	pub fn between(
		before: &SceneData,
		after: &SceneData,
		project_before: &ProjectData,
		project_after: &ProjectData,
		selection_before: &[EntityKey],
		selection_after: &[EntityKey],
		label: String,
	) -> Result<Self, String> {
		let old: HashMap<_, _> = before
			.entities
			.iter()
			.enumerate()
			.map(|(i, e)| (&e.key, (i, e)))
			.collect();
		let new: HashMap<_, _> = after
			.entities
			.iter()
			.enumerate()
			.map(|(i, e)| (&e.key, (i, e)))
			.collect();
		let mut changes = Vec::new();
		for (index, entity) in before.entities.iter().enumerate() {
			let next = new.get(&entity.key);
			if next.is_none_or(|(_, next)| *next != entity) {
				changes.push(Change {
					key: entity.key.clone(),
					before: Some((index, entity.clone())),
					after: next.map(|(i, e)| (*i, (*e).clone())),
				});
			}
		}
		for (index, entity) in after.entities.iter().enumerate() {
			if !old.contains_key(&entity.key) {
				changes.push(Change {
					key: entity.key.clone(),
					before: None,
					after: Some((index, entity.clone())),
				});
			}
		}
		let camera =
			(before.camera != after.camera).then(|| (before.camera.clone(), after.camera.clone()));
		let default_game_camera =
			(before.default_game_camera != after.default_game_camera).then(|| {
				(
					before.default_game_camera.clone(),
					after.default_game_camera.clone(),
				)
			});
		let lights =
			(before.lights != after.lights).then(|| (before.lights.clone(), after.lights.clone()));
		let bindings = (before.bindings != after.bindings)
			.then(|| (before.bindings.clone(), after.bindings.clone()));
		let organization = (before.organization != after.organization)
			.then(|| (before.organization.clone(), after.organization.clone()));
		let environment = (before.environment != after.environment)
			.then(|| (before.environment.clone(), after.environment.clone()));
		let navigation = (before.navigation != after.navigation)
			.then(|| (before.navigation.clone(), after.navigation.clone()));
		let label = match changes.as_slice() {
			[] => label,
			[change] => match change.after.as_ref().or(change.before.as_ref()) {
				Some((_, entity)) => format!("{label} · {}", entity.name),
				None => label,
			},
			many => format!("{label} · {} objects", many.len()),
		};
		// Count owned Rust storage, including the two selection snapshots and
		// heap strings. JSON length alone undercounts these allocations.
		let mut bytes = size_of::<Self>()
			.saturating_add(changes.capacity().saturating_mul(size_of::<Change>()))
			.saturating_add(label.capacity());
		for change in &changes {
			bytes = bytes.saturating_add(change.key.as_str().len());
			for (_, entity) in change.before.iter().chain(change.after.iter()) {
				bytes = bytes
					.saturating_add(entity.key.as_str().len())
					.saturating_add(entity.name.capacity())
					.saturating_add(entity.model_path.capacity())
					.saturating_add(entity.asset_id.as_ref().map_or(0, |id| id.as_str().len()))
					.saturating_add(entity.parent.as_ref().map_or(0, |key| key.as_str().len()));
				bytes = bytes.saturating_add(entity.component_retained_bytes());
				if let Some(link) = &entity.linked_prefab {
					bytes = bytes.saturating_add(
						serde_json::to_vec(link)
							.map_or(usize::MAX, |bytes| bytes.len().saturating_mul(4)),
					);
				}
			}
		}
		if let Some((a, b)) = &camera {
			for camera in [a, b] {
				// The patch slots cover inline settings. Cloned target keys own their strings.
				if let Some(follow) = &camera.follow {
					bytes = bytes.saturating_add(follow.target.as_str().len());
				}
				if let Some(rig) = &camera.first_person { bytes = bytes.saturating_add(rig.target.as_str().len()); }
				if let Some(orbit) = &camera.orbit {
					bytes = bytes.saturating_add(orbit.target.as_str().len());
				}
			}
		}
		if let Some((a, b)) = &default_game_camera {
			for key in a.iter().chain(b) {
				bytes = bytes.saturating_add(key.as_str().len());
			}
		}
		for selection in [selection_before, selection_after] {
			bytes = bytes.saturating_add(selection.len().saturating_mul(size_of::<EntityKey>()));
			for key in selection {
				bytes = bytes.saturating_add(key.as_str().len());
			}
		}
		if let Some((a, b)) = &lights {
			for lights in [a, b] {
				bytes =
					bytes.saturating_add(lights.capacity().saturating_mul(size_of::<LightData>()));
				for light in lights {
					bytes = bytes
						.saturating_add(light.key.as_str().len())
						.saturating_add(light.name.capacity());
				}
			}
		}
		if let Some((a, b)) = &bindings {
			for bindings in [a, b] {
				bytes = bytes.saturating_add(1024);
				// Conservative allowance for BTree node pointers and slack.
				for (name, key) in bindings {
					bytes = bytes
						.saturating_add(256)
						.saturating_add(name.capacity())
						.saturating_add(key.as_str().len());
				}
			}
		}
		if let Some((a, b)) = &organization {
			bytes = bytes
				.saturating_add(organization_storage(a))
				.saturating_add(organization_storage(b));
		}
		if let Some((a, b)) = &environment {
			bytes = bytes
				.saturating_add(a.retained_bytes())
				.saturating_add(b.retained_bytes());
		}
		if let Some((a, b)) = &navigation {
			for navigation in a.iter().chain(b) {
				bytes = bytes.saturating_add(navigation.retained_bytes());
			}
		}
		let project = (project_before != project_after)
			.then(|| (project_before.clone(), project_after.clone()));
		if let Some((a, b)) = &project {
			for project in [a, b] {
				bytes = bytes
					.saturating_add(project.name.capacity())
					.saturating_add(project.to_json().map_or(0, |s| s.len().saturating_mul(4)))
					.saturating_add(
						project
							.behaviors
							.capacity()
							.saturating_mul(size_of::<crate::project::SceneBehavior>()),
					)
					.saturating_add(
						project
							.behavior_definitions
							.capacity()
							.saturating_mul(size_of::<crate::project::BehaviorDefinition>()),
					);
				for behavior in &project.behaviors {
					bytes = bytes
						.saturating_add(behavior.entity().as_str().len())
						.saturating_add(behavior.scene_id.as_str().len());
					if let crate::project::BehaviorSpec::Shared { definition, .. } =
						&behavior.behavior
					{
						bytes = bytes.saturating_add(definition.capacity());
					}
				}
				for definition in &project.behavior_definitions {
					bytes = bytes.saturating_add(definition.id.capacity());
				}
			}
		}
		Ok(Self {
			scene_id: project_before.startup_scene_id.clone(),
			project,
			changes,
			related: Vec::new(),
			camera,
			default_game_camera,
			lights,
			bindings,
			organization,
			environment,
			navigation,
			selection: (selection_before.to_vec(), selection_after.to_vec()),
			bytes,
			label,
		})
	}
	fn empty(&self) -> bool {
		self.changes.is_empty()
			&& self.related.is_empty()
			&& self.project.is_none()
			&& self.camera.is_none()
			&& self.default_game_camera.is_none()
			&& self.lights.is_none()
			&& self.bindings.is_none()
			&& self.organization.is_none()
			&& self.environment.is_none()
			&& self.navigation.is_none()
	}
	fn apply(
		&self,
		current: &SceneData,
		current_project: &ProjectData,
		forward: bool,
	) -> Result<(SceneData, ProjectData, Vec<EntityKey>), String> {
		let indices: HashMap<_, _> = current
			.entities
			.iter()
			.enumerate()
			.map(|(index, entity)| (&entity.key, (index, entity)))
			.collect();
		let affected: HashSet<_> = self.changes.iter().map(|change| &change.key).collect();
		let mut restored = Vec::new();
		for change in &self.changes {
			let expected = if forward {
				&change.before
			} else {
				&change.after
			};
			match (expected, indices.get(&change.key)) {
				(None, None) => {}
				(Some((index, entity)), Some((actual_index, actual)))
					if index == actual_index && entity == *actual => {}
				_ => return Err("Undo state no longer matches the recorded entity change".into()),
			}
			if let Some(value) = if forward {
				&change.after
			} else {
				&change.before
			} {
				restored.push(value.clone());
			}
		}
		restored.sort_by_key(|(index, _)| *index);
		let mut survivors = current
			.entities
			.iter()
			.filter(|entity| !affected.contains(&entity.key));
		let count = current.entities.len()
			- self
				.changes
				.iter()
				.filter(|change| indices.contains_key(&change.key))
				.count() + restored.len();
		let mut entities = Vec::with_capacity(count);
		let mut restored = restored.into_iter().peekable();
		for index in 0..count {
			if restored.peek().is_some_and(|(slot, _)| *slot == index) {
				entities.push(restored.next().expect("peeked restoration exists").1);
			} else {
				entities.push(
					survivors
						.next()
						.ok_or("Undo entity ordering is inconsistent")?
						.clone(),
				);
			}
		}
		if restored.next().is_some() || survivors.next().is_some() {
			return Err("Undo entity ordering is inconsistent".into());
		}
		let mut next = SceneData {
			schema_version: current.schema_version,
			organization: current.organization.clone(),
			environment: current.environment.clone(),
			navigation: current.navigation.clone(),
			bindings: current.bindings.clone(),
			entities,
			camera: current.camera.clone(),
			default_game_camera: current.default_game_camera.clone(),
			lights: current.lights.clone(),
		};
		if let Some((a, b)) = &self.camera {
			if &current.camera != if forward { a } else { b } {
				return Err("Undo camera state no longer matches".into());
			}
			next.camera = if forward { b } else { a }.clone();
		}
		if let Some((a, b)) = &self.default_game_camera {
			if &current.default_game_camera != if forward { a } else { b } {
				return Err("Undo Game Camera assignment no longer matches".into());
			}
			next.default_game_camera = if forward { b } else { a }.clone();
		}
		if let Some((a, b)) = &self.lights {
			if &current.lights != if forward { a } else { b } {
				return Err("Undo lighting state no longer matches".into());
			}
			next.lights = if forward { b } else { a }.clone();
		}
		if let Some((a, b)) = &self.bindings {
			if &current.bindings != if forward { a } else { b } {
				return Err("Undo bindings no longer match".into());
			}
			next.bindings = if forward { b } else { a }.clone();
		}
		if let Some((a, b)) = &self.organization {
			if &current.organization != if forward { a } else { b } {
				return Err("Undo scene folder state no longer matches".into());
			}
			next.organization = if forward { b } else { a }.clone();
		}
		if let Some((a, b)) = &self.environment {
			if &current.environment != if forward { a } else { b } {
				return Err("History source Scene Environment no longer matches".into());
			}
			next.environment = if forward { b } else { a }.clone();
		}
		if let Some((a, b)) = &self.navigation {
			if &current.navigation != if forward { a } else { b } {
				return Err("History source Scene Navigation no longer matches".into());
			}
			next.navigation = if forward { b } else { a }.clone();
		}
		next.validate()?;
		let selection = if forward {
			&self.selection.1
		} else {
			&self.selection.0
		};
		let keys: HashSet<_> = next.entities.iter().map(|entity| &entity.key).collect();
		if selection.len() > 4096 || selection.iter().any(|key| !keys.contains(key)) {
			return Err("Undo selection is inconsistent with the restored scene".into());
		}
		let project = if let Some((a, b)) = &self.project {
			if current_project != if forward { a } else { b } {
				return Err("Undo project configuration no longer matches".into());
			}
			if forward { b } else { a }
		} else {
			current_project
		};
		project.validate_scene_for(&self.scene_id, &next)?;
		Ok((next, project.clone(), selection.clone()))
	}
}
fn organization_storage(value: &SceneOrganization) -> usize {
	let mut bytes = value
		.folders
		.capacity()
		.saturating_mul(size_of::<FolderRecord>());
	bytes = bytes.saturating_add(value.world_revision.as_ref().map_or(0, String::capacity));
	for folder in &value.folders {
		bytes = bytes
			.saturating_add(folder.id.as_str().len())
			.saturating_add(folder.name.capacity())
			.saturating_add(folder.parent.as_ref().map_or(0, |id| id.as_str().len()));
	}
	if !value.root_membership.is_empty() {
		// Allow for BTree node pointers, unused slots and allocator rounding.
		bytes = bytes.saturating_add(1024);
	}
	for (key, folder) in &value.root_membership {
		bytes = bytes
			.saturating_add(256)
			.saturating_add(key.as_str().len())
			.saturating_add(folder.as_str().len());
	}
	bytes
}
#[derive(Default)]
pub(super) struct History {
	undo: VecDeque<Patch>,
	redo: Vec<Patch>,
	bytes: usize,
}
impl History {
	pub(super) fn retained_entities(&self) -> impl Iterator<Item = &EntityData> {
		self.undo
			.iter()
			.chain(self.redo.iter())
			.flat_map(Patch::all)
			.flat_map(|patch| &patch.changes)
			.flat_map(|change| change.before.iter().chain(&change.after))
			.map(|(_, entity)| entity)
	}

	pub fn target_scene(&self, redo: bool) -> Option<&SceneId> {
		if redo {
			self.redo.last()
		} else {
			self.undo.back()
		}
		.map(|p| &p.scene_id)
	}
	pub fn retained_scene_ids(&self) -> HashSet<SceneId> {
		let mut ids = HashSet::new();
		for patch in self
			.undo
			.iter()
			.chain(self.redo.iter())
			.flat_map(Patch::all)
		{
			ids.insert(patch.scene_id.clone());
			if let Some((a, b)) = &patch.project {
				ids.extend(
					a.scenes
						.iter()
						.chain(b.scenes.iter())
						.map(|s| s.id().clone()),
				);
			}
		}
		ids
	}
	pub fn preview_restore(
		&self,
		current: &SceneData,
		project: &ProjectData,
		redo: bool,
	) -> Result<Option<(SceneData, ProjectData, Vec<EntityKey>)>, String> {
		let record = if redo {
			self.redo.last()
		} else {
			self.undo.back()
		};
		record.map(|r| r.apply(current, project, redo)).transpose()
	}
	pub fn preview_related(
		&self,
		project: &ProjectData,
		redo: bool,
		mut current: impl FnMut(&SceneId) -> Result<std::sync::Arc<SceneData>, String>,
	) -> Result<Vec<(SceneId, SceneData, Vec<EntityKey>)>, String> {
		let record = if redo {
			self.redo.last()
		} else {
			self.undo.back()
		};
		record
			.into_iter()
			.flat_map(|patch| &patch.related)
			.map(|patch| {
				let current = current(&patch.scene_id)?;
				let (next, _, selection) = patch.apply(&current, project, redo)?;
				Ok((patch.scene_id.clone(), next, selection))
			})
			.collect()
	}

	pub fn retain_entity_keys(&self, keys: &mut HashSet<EntityKey>) {
		for patch in self
			.undo
			.iter()
			.chain(self.redo.iter())
			.flat_map(Patch::all)
		{
			for change in &patch.changes {
				keys.insert(change.key.clone());
				for (_, entity) in change.before.iter().chain(change.after.iter()) {
					if let Some(parent) = &entity.parent {
						keys.insert(parent.clone());
					}
				}
			}
		}
	}
	pub fn has_grouped_edits(&self) -> bool {
		self.undo
			.iter()
			.chain(&self.redo)
			.any(|patch| !patch.related.is_empty())
	}

	pub fn entries(&self) -> (usize, Vec<(&str, &str)>) {
		let entries = self
			.undo
			.iter()
			.chain(self.redo.iter().rev())
			.map(|patch| (patch.scene_id.as_str(), patch.label.as_str()))
			.collect();
		(self.undo.len(), entries)
	}
	pub fn can_undo(&self) -> bool {
		!self.undo.is_empty()
	}
	pub fn can_redo(&self) -> bool {
		!self.redo.is_empty()
	}
	pub fn record(&mut self, patch: Patch) -> Result<(), String> {
		self.record_after(patch, || Ok(()))
	}

	pub(super) fn record_after(
		&mut self,
		patch: Patch,
		publish: impl FnOnce() -> Result<(), String>,
	) -> Result<(), String> {
		if patch.empty() {
			return Ok(());
		}
		if patch.bytes > HISTORY_PAYLOAD_BUDGET {
			return Err("Edit exceeds the 16 MiB undo budget; split the operation".into());
		}
		publish()?;
		for discarded in self.redo.drain(..) {
			self.bytes -= discarded.bytes;
		}
		// Evict before pushing, so a full 128-slot deque never grows to 256
		// merely to discard its oldest record immediately afterwards.
		while self.undo.len() + self.redo.len() >= MAX_HISTORY_RECORDS
			|| self.bytes + patch.bytes > HISTORY_PAYLOAD_BUDGET
		{
			self.bytes -= self
				.undo
				.pop_front()
				.expect("history has a record to evict")
				.bytes;
		}
		self.bytes += patch.bytes;
		self.undo.push_back(patch);
		Ok(())
	}
	/// Move the record only after its prepared restoration passes workspace checks.
	/// The caller holds the session exclusively between preview and commit.
	pub fn commit_restore(&mut self, redo: bool) {
		if redo {
			self.undo
				.push_back(self.redo.pop().expect("prepared redo record exists"));
		} else {
			self.redo
				.push(self.undo.pop_back().expect("prepared undo record exists"));
		}
	}
}
