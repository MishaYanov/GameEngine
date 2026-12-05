//! Scene isolation keeps explicit visibility and picking restrictions intact.
use super::*;
use runtime::{scene_data::SceneData, EntityKey};

pub(super) struct SelectionIsolation {
	pub roots: Vec<EntityKey>,
	excluded: Arc<BTreeSet<EntityKey>>,
}

impl SelectionIsolation {
	// Rebuild only when the hierarchy or visibility changes. Resolve descendants
	// iteratively, including transform-only parents and overlapping selections.
	pub fn new(
		document: &SceneData,
		roots: &[EntityKey],
		hidden: &BTreeSet<EntityKey>,
	) -> Option<Self> {
		let mut children = HashMap::<&EntityKey, Vec<&EntityKey>>::new();
		let mut live = HashSet::new();
		for entity in &document.entities {
			live.insert(&entity.key);
			if let Some(parent) = &entity.parent {
				children.entry(parent).or_default().push(&entity.key);
			}
		}
		let roots: Vec<_> = roots
			.iter()
			.filter(|key| live.contains(*key))
			.cloned()
			.collect();
		if roots.is_empty() {
			return None;
		}
		let mut pending: Vec<_> = roots.iter().collect();
		while let Some(key) = pending.pop() {
			if live.remove(key) {
				pending.extend(children.remove(key).unwrap_or_default());
			}
		}
		let mut excluded = hidden.clone();
		excluded.extend(live.into_iter().cloned());
		Some(Self {
			roots,
			excluded: Arc::new(excluded),
		})
	}
}

impl ViewportInteraction {
	pub fn isolating(&self) -> bool {
		!self.playing && self.isolation.is_some()
	}

	pub(super) fn scene_exclusions(&self) -> &Arc<BTreeSet<EntityKey>> {
		self.isolation
			.as_ref()
			.map_or(&self.hidden_meshes, |view| &view.excluded)
	}

	pub(super) fn reset_restricted_targets(&mut self) {
		self.target_revision = None;
		self.click = None;
		self.hovered = None;
		self.hover_handle = None;
	}

	pub(super) fn set_isolation(
		&mut self,
		workspace: &EditorWorkspace,
		enabled: bool,
	) -> Result<(), String> {
		let session = workspace.backend.session();
		self.isolation = if enabled {
			Some(
				SelectionIsolation::new(
					&session.authored_document(),
					session.selection(),
					&self.hidden_meshes,
				)
				.ok_or("Select one or more objects to isolate")?,
			)
		} else {
			None
		};
		self.reset_restricted_targets();
		Ok(())
	}
}
