use engine_core::{
	game_progress::GameProgress, scene_catalog::SceneId, simulation_session::GameplayStatus,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

const MAX_VALUES: usize = 128;

pub(super) use engine_core::game_progress::valid_value_key as valid_id;

#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Checkpoint {
	version: u32,
	scene: SceneId,
	values: BTreeMap<String, i32>,
}

impl Checkpoint {
	pub fn scene(&self) -> &SceneId {
		&self.scene
	}
	pub fn encode(&self) -> Result<Vec<u8>, String> {
		serde_json::to_vec(self).map_err(|e| e.to_string())
	}
	pub fn decode(bytes: &[u8], version: u32) -> Result<Self, String> {
		if bytes.len() > 16384 {
			return Err("Gameplay save exceeds 16 KiB".into());
		}
		let save: Self =
			serde_json::from_slice(bytes).map_err(|e| format!("Invalid gameplay save: {e}"))?;
		if version == 0 || save.version != version {
			return Err("Incompatible gameplay save version".into());
		}
		validate_values(&save.values)?;
		Ok(save)
	}
	pub fn into_progress(self) -> Progress {
		Progress {
			values: self.values,
			..Default::default()
		}
	}
}

#[derive(Default, Clone, PartialEq)]
pub struct Progress {
	pub(super) values: BTreeMap<String, i32>,
	pub(super) hud: Option<GameplayStatus>,
	checkpoint: Option<Arc<Checkpoint>>,
}

impl Progress {
	/// Committed game values for inspectors and deterministic replay comparisons.
	pub fn values(&self) -> &BTreeMap<String, i32> {
		&self.values
	}

	pub fn checkpoint(&self) -> Option<&Arc<Checkpoint>> {
		self.checkpoint.as_ref()
	}
}

pub enum Change {
	Set(String, i32),
	Hud(GameplayStatus),
	Save(SceneId, u32),
}

fn validate_values(values: &BTreeMap<String, i32>) -> Result<(), String> {
	if values.len() > MAX_VALUES || values.keys().any(|k| !valid_id(k)) {
		return Err("Expected at most 128 gameplay values with 1-64 byte identifiers".into());
	}
	Ok(())
}

impl GameProgress for Progress {
	type Action = Change;
	fn ui_value(&self, key: &str) -> Option<i32> {
		self.values.get(key).copied()
	}
	fn validate(&self) -> Result<(), String> {
		validate_values(&self.values)
	}
	fn retained_bytes(&self) -> usize {
		// Conservative per-node allowance includes keys, map nodes and allocation overhead.
		size_of::<Self>()
			+ 1024 + 192 * (self.values.len() + self.checkpoint.as_ref().map_or(0, |s| s.values.len()))
	}
	fn action_bytes(action: &Change) -> usize {
		size_of::<Change>()
			+ match action {
				Change::Set(key, _) => key.len(),
				Change::Hud(h) => h.objective.len() + h.detail.as_ref().map_or(0, String::len),
				Change::Save(scene, _) => scene.as_str().len(),
			}
	}
	fn apply(&mut self, change: &Change) -> Result<(), String> {
		match change {
			Change::Set(key, value) => {
				self.values.insert(key.clone(), *value);
			}
			Change::Hud(status) => self.hud = Some(status.clone()),
			Change::Save(scene, version) => {
				self.checkpoint = Some(Arc::new(Checkpoint {
					scene: scene.clone(),
					version: *version,
					values: self.values.clone(),
				}))
			}
		}
		Ok(())
	}
}
