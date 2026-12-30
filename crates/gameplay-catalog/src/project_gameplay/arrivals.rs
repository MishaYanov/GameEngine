//! Resolve named entrances against live scene keys before the first camera sample.
use super::{Settings, progress::valid_id};
use engine_core::{EntityKey, project::ProjectData, scene_catalog::SceneId};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Entrance {
	scene: SceneId,
	name: String,
	actor: EntityKey,
	marker: EntityKey,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arrival {
	pub(super) scene: SceneId,
	pub(super) name: String,
}

impl Arrival {
	pub(super) fn bytes(&self) -> usize {
		self.name.len() + self.scene.as_str().len()
	}
	pub(super) fn resolve(&self, settings: &Settings) -> Result<(EntityKey, EntityKey), String> {
		let entrance = settings
			.entrances
			.iter()
			.find(|entry| entry.scene == self.scene && entry.name == self.name)
			.ok_or_else(|| format!("Unknown entrance {} in {}", self.name, self.scene.as_str()))?;
		Ok((entrance.actor.clone(), entrance.marker.clone()))
	}
}

pub(super) fn validate(settings: &Settings, project: &ProjectData) -> Result<(), String> {
	let mut seen = std::collections::HashSet::new();
	if settings.entrances.len() > 128 {
		return Err("Expected at most 128 gameplay entrances".into());
	}
	for entry in &settings.entrances {
		project.scene_path(&entry.scene)?;
		if !valid_id(&entry.name)
			|| !seen.insert((&entry.scene, &entry.name))
			|| entry.actor == entry.marker
			|| ![&entry.actor, &entry.marker]
				.iter()
				.all(|k| settings.objects.contains(k))
		{
			return Err("An entrance requires a unique scene and name, with distinct declared actor and marker keys".into());
		}
	}
	Ok(())
}
