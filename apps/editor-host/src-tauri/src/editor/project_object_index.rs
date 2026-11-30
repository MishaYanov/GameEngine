//! Revision-scoped search over retained project documents, including unsaved drafts.

use super::{agent_proposals::SceneTargets, EditorWorkspace};
use runtime::{scene_catalog::SceneId, scene_data::SceneData, EntityKey};
use serde::Serialize;
use std::{
	collections::HashMap,
	sync::{Arc, Mutex, Weak},
};

const MAX_QUERY_BYTES: usize = 256;
const MAX_RESULTS: usize = 64;

#[derive(Default)]
pub(super) struct ProjectObjectIndex {
	revision: u64,
	by_scene: HashMap<SceneId, IndexedScene>,
}

struct IndexedScene {
	source: Weak<SceneData>,
	objects: Vec<IndexedObject>,
}

struct IndexedObject {
	key: EntityKey,
	display_name: String,
	hierarchy_path: String,
	key_search: String,
	name_search: String,
	path_search: String,
}

pub(crate) struct ProjectObjectSearch {
	workspace_generation: u64,
	revision: u64,
	index: Arc<Mutex<ProjectObjectIndex>>,
	documents: Vec<(SceneId, Arc<SceneData>)>,
}

#[derive(Debug, Serialize)]
pub struct ProjectObjectSearchResult {
	pub workspace_generation: u64,
	pub revision: u64,
	pub hits: Vec<ProjectObjectHit>,
	pub truncated: bool,
}

#[derive(Debug, Serialize)]
pub struct ProjectObjectHit {
	pub scene_id: SceneId,
	pub object_key: EntityKey,
	pub display_name: String,
	pub hierarchy_path: String,
}

impl EditorWorkspace {
	pub(crate) fn capture_project_object_search(&self) -> Result<ProjectObjectSearch, String> {
		let session = self.backend.session();
		let mut documents = session
			.project()
			.scenes
			.iter()
			.map(|scene| {
				let id = scene.id();
				session.scene_document(id).map(|data| (id.clone(), data))
			})
			.collect::<Result<Vec<_>, _>>()?;
		documents.sort_unstable_by(|(left, _), (right, _)| left.as_str().cmp(right.as_str()));
		Ok(ProjectObjectSearch {
			workspace_generation: self.generation,
			revision: session.revision(),
			index: Arc::clone(&self.project_object_index),
			documents,
		})
	}
}

impl ProjectObjectSearch {
	pub(crate) fn run(self, input: &str) -> Result<ProjectObjectSearchResult, String> {
		if input.len() > MAX_QUERY_BYTES || input.chars().any(char::is_control) {
			return Err("Search text exceeds 256 bytes or contains control characters".into());
		}
		let mut result = ProjectObjectSearchResult {
			workspace_generation: self.workspace_generation,
			revision: self.revision,
			hits: Vec::new(),
			truncated: false,
		};
		let query = input.trim().to_lowercase();
		if query.is_empty() {
			return Ok(result);
		}
		let mut index = self.index.lock().map_err(|_| "Object index lock failed")?;
		index.refresh(self.revision, &self.documents)?;
		let mut ranked: [_; 6] = std::array::from_fn(|_| Vec::new());
		let mut matches = 0;
		for (id, _) in &self.documents {
			let scene_name = id.as_str().to_lowercase();
			let scene = index
				.by_scene
				.get(id)
				.ok_or("Scene object index is missing")?;
			for object in &scene.objects {
				let Some(rank) = object.rank(&query, &scene_name) else {
					continue;
				};
				matches += 1;
				if ranked[rank].len() < MAX_RESULTS {
					ranked[rank].push((id, object));
				}
			}
		}
		result.truncated = matches > MAX_RESULTS;
		result.hits = ranked
			.into_iter()
			.flatten()
			.take(MAX_RESULTS)
			.map(|(id, object)| ProjectObjectHit {
				scene_id: id.clone(),
				object_key: object.key.clone(),
				display_name: object.display_name.clone(),
				hierarchy_path: object.hierarchy_path.clone(),
			})
			.collect();
		Ok(result)
	}
}

impl ProjectObjectIndex {
	fn refresh(
		&mut self,
		revision: u64,
		documents: &[(SceneId, Arc<SceneData>)],
	) -> Result<(), String> {
		if revision < self.revision {
			return Err("The project changed while preparing object search".into());
		}
		self.by_scene
			.retain(|id, _| documents.iter().any(|(current, _)| current == id));
		for (id, data) in documents {
			let source = Arc::downgrade(data);
			if self
				.by_scene
				.get(id)
				.is_some_and(|current| Weak::ptr_eq(&current.source, &source))
			{
				continue;
			}
			let targets = SceneTargets::new(data);
			let mut objects: Vec<_> = data
				.entities
				.iter()
				.map(|entity| {
					let hierarchy_path = targets.path(entity);
					IndexedObject {
						key: entity.key.clone(),
						display_name: entity.name.clone(),
						key_search: entity.key.as_str().to_lowercase(),
						name_search: entity.name.to_lowercase(),
						path_search: hierarchy_path.to_lowercase(),
						hierarchy_path,
					}
				})
				.collect();
			objects.sort_unstable_by(|a, b| {
				a.name_search
					.cmp(&b.name_search)
					.then_with(|| a.key.cmp(&b.key))
			});
			self.by_scene
				.insert(id.clone(), IndexedScene { source, objects });
		}
		self.revision = revision;
		Ok(())
	}
}

impl IndexedObject {
	fn rank(&self, query: &str, scene: &str) -> Option<usize> {
		[
			self.key_search == query,
			self.name_search == query,
			self.name_search.starts_with(query) || self.key_search.starts_with(query),
			self.name_search.contains(query) || self.key_search.contains(query),
			self.path_search.contains(query),
			scene.contains(query),
		]
			.into_iter()
			.position(|matched| matched)
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use runtime::{
		project::{RegionBounds, WorldGridCell},
		scene_data::FolderRecord,
	};

	fn document(name: &str, key: &str) -> Arc<SceneData> {
		let scene_id = SceneId::new("test").unwrap();
		let mut data = WorldGridCell {
			scene_id,
			asset_path: "test.json".into(),
			bounds: RegionBounds {
				min: [0.; 3],
				max: [10.; 3],
			},
		}
			.blank_scene()
			.unwrap();
		data.entities[0].name = name.into();
		data.entities[0].key = EntityKey::new(key).unwrap();
		let folder_id = runtime::scene_data::FolderId::new("forest").expect("test folder");
		data.organization.folders.push(FolderRecord {
			id: folder_id,
			parent: None,
			name: "Old Woods".into(),
		});
		data.organization.root_membership.insert(
			data.entities[0].key.clone(),
			data.organization.folders[0].id.clone(),
		);
		Arc::new(data)
	}

	#[test]
	fn finds_duplicate_names_and_reindexes_only_the_changed_draft() {
		let east = SceneId::new("east").unwrap();
		let west = SceneId::new("west").unwrap();
		let oak_east = document("Oak", "tree-e01");
		let oak_west = document("Oak", "tree-w01");
		let index = Arc::new(Mutex::new(ProjectObjectIndex::default()));
		let search = |revision, draft: &Arc<SceneData>, query| {
			ProjectObjectSearch {
				workspace_generation: 1,
				revision,
				index: Arc::clone(&index),
				documents: vec![
					(east.clone(), Arc::clone(draft)),
					(west.clone(), Arc::clone(&oak_west)),
				],
			}
				.run(query)
				.unwrap()
		};

		let same_names = search(1, &oak_east, "oak");
		assert_eq!(same_names.hits.len(), 2);
		assert_eq!(same_names.hits[0].hierarchy_path, "Old Woods / Oak");
		assert_eq!(search(1, &oak_east, "tree-w01").hits[0].scene_id, west);
		let renamed = document("Ash", "tree-e01");
		assert_eq!(search(2, &renamed, "ash").hits[0].scene_id, east);
		assert_eq!(search(2, &renamed, "oak").hits.len(), 1);
		assert_eq!(search(2, &renamed, "old woods").hits.len(), 2);
	}
}
