use super::arrivals::Arrival;
use super::variables::{self, Value, Values};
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
	#[serde(default, skip_serializing_if = "Option::is_none")]
	arrival: Option<Arrival>,
	#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
	variables: Values,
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
		if save
			.arrival
			.as_ref()
			.is_some_and(|a| a.scene != save.scene || !valid_id(&a.name))
		{
			return Err("Invalid gameplay save entrance".into());
		}
		validate_values(&save.values)?;
		variables::validate(&save.variables)?;
		Ok(save)
	}
	pub fn into_progress(self) -> Progress {
		Progress {
			arrival: self.arrival,
			variables: self.variables,
			values: self.values,
			..Default::default()
		}
	}
}

pub use engine_core::game_progress::SpatialEvent;
#[derive(Clone, PartialEq)]
pub struct Screen {
	pub(super) asset: engine_core::asset_catalog::AssetId,
	pub(super) capture: bool,
	pub(super) scale: f32,
}

#[derive(Default, Clone, PartialEq)]
pub struct Progress {
	pub(super) arrival: Option<Arrival>,
	variables: Values,
	pub(super) temporary: Values,
	screens: Vec<Screen>,
	pub(super) runtime: BTreeMap<String, i32>,
	pub(super) events: Vec<SpatialEvent>,
	event_scene: Option<SceneId>,
	pub(super) effects: super::effects::Timeline,
	history: std::collections::VecDeque<SpatialEvent>,
	pub(super) values: BTreeMap<String, i32>,
	pub(super) hud: Option<GameplayStatus>,
	checkpoint: Option<Arc<Checkpoint>>,
}

impl Progress {
	/// Committed game values for inspectors and deterministic replay comparisons.
	pub fn variables(&self) -> &Values {
		&self.variables
	}
	pub fn temporary_variables(&self) -> &Values {
		&self.temporary
	}
	pub fn values(&self) -> &BTreeMap<String, i32> {
		&self.values
	}

	pub fn screen(&self) -> Option<&engine_core::asset_catalog::AssetId> {
		self.screens.last().map(|s| &s.asset)
	}
	pub fn captures_controls(&self) -> bool {
		self.screens.last().is_some_and(|s| s.capture)
	}
	/// Scale wall-clock time before fixed stepping. Replays use recorded step counts.
	pub fn time_scale(&self) -> f32 {
		self.screens.last().map_or(1., |s| s.scale)
	}
	pub fn runtime(&self) -> &BTreeMap<String, i32> {
		&self.runtime
	}
	pub fn events(&self) -> &[SpatialEvent] {
		&self.events
	}
	pub(super) fn events_for(&self, scene: &SceneId) -> &[SpatialEvent] {
		if self.event_scene.as_ref() == Some(scene) {
			&self.events
		} else {
			&[]
		}
	}
	pub fn recent_events(&self) -> impl Iterator<Item = &SpatialEvent> {
		self.history.iter().rev()
	}
	pub fn checkpoint(&self) -> Option<&Arc<Checkpoint>> {
		self.checkpoint.as_ref()
	}
}

pub enum Change {
	Arrival(Option<Arrival>),
	Variable(String, Value, bool),
	Screen(Option<Screen>),
	Runtime(String, i32),
	Events(SceneId, Vec<SpatialEvent>),
	Effects(super::effects::Timeline),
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
	fn spatial_events(action: &Self::Action) -> &[SpatialEvent] {
		match action {
			Change::Events(_, events) => events,
			_ => &[],
		}
	}
	fn ui_value(&self, key: &str) -> Option<i32> {
		if let Some(Value::Flag(v)) = self.variables.get(key).or_else(|| self.temporary.get(key)) {
			return Some(i32::from(*v));
		}
		self.runtime
			.get(key)
			.or_else(|| self.values.get(key))
			.copied()
	}
	fn validate(&self) -> Result<(), String> {
		variables::validate(&self.variables)?;
		variables::validate(&self.temporary)?;
		validate_values(&self.runtime)?;
		validate_values(&self.values)
	}
	fn retained_bytes(&self) -> usize {
		// Conservative per-node allowance includes keys, map nodes and allocation overhead.
		size_of::<Self>()
			+ self
				.variables
				.values()
				.chain(self.temporary.values())
				.chain(self.checkpoint.iter().flat_map(|s| s.variables.values()))
				.map(Value::bytes)
				.sum::<usize>()
			+ self.arrival.as_ref().map_or(0, Arrival::bytes)
			+ self
				.checkpoint
				.as_ref()
				.and_then(|s| s.arrival.as_ref())
				.map_or(0, Arrival::bytes)
			+ self.screens.capacity() * 80
			+ self.effects.retained_bytes()
			+ self
				.event_scene
				.as_ref()
				.map_or(0, |scene| scene.as_str().len())
			+ 1024 + 128 * (self.events.len() + self.history.capacity())
			+ 192
				* (self.runtime.len()
					+ self.values.len()
					+ self.checkpoint.as_ref().map_or(0, |s| s.values.len()))
	}
	fn action_bytes(action: &Change) -> usize {
		size_of::<Change>()
			+ match action {
				Change::Variable(_, v, _) => v.bytes(),
				Change::Arrival(a) => a.as_ref().map_or(0, Arrival::bytes),
				Change::Screen(_) => 64,
				Change::Effects(t) => t.retained_bytes(),
				Change::Events(scene, events) => scene.as_str().len() + events.len() * 128,
				Change::Runtime(key, _) | Change::Set(key, _) => key.len(),
				Change::Hud(h) => h.objective.len() + h.detail.as_ref().map_or(0, String::len),
				Change::Save(scene, _) => scene.as_str().len(),
			}
	}
	fn apply(&mut self, change: &Change) -> Result<(), String> {
		match change {
			Change::Arrival(a) => {
				self.arrival = a.clone();
				self.screens.clear();
				self.effects = Default::default();
			}
			Change::Variable(key, v, persistent) => {
				let values = if *persistent {
					&mut self.variables
				} else {
					&mut self.temporary
				};
				values.insert(key.clone(), v.clone());
			}
			Change::Screen(Some(id)) => {
				if self.screens.len() >= 8 {
					return Err("Gameplay screen stack exceeds eight screens".into());
				}
				self.screens.push(id.clone());
			}
			Change::Screen(None) => {
				self.screens.pop();
			}
			Change::Effects(t) => self.effects = t.clone(),
			Change::Events(scene, events) => {
				self.event_scene = Some(scene.clone());
				for event in events {
					if self.history.len() == 16 {
						self.history.pop_front();
					}
					self.history.push_back(event.clone());
				}
				self.events = events.clone();
			}
			Change::Runtime(key, value) => {
				self.runtime.insert(key.clone(), *value);
			}
			Change::Set(key, value) => {
				self.values.insert(key.clone(), *value);
			}
			Change::Hud(status) => self.hud = Some(status.clone()),
			Change::Save(scene, version) => {
				let checkpoint = Checkpoint {
					arrival: self.arrival.clone().filter(|a| a.scene == *scene),
					variables: self.variables.clone(),
					scene: scene.clone(),
					version: *version,
					values: self.values.clone(),
				};
				if checkpoint.encode()?.len() > 16384 {
					return Err("Gameplay save exceeds 16 KiB".into());
				}
				self.checkpoint = Some(Arc::new(checkpoint));
			}
		}
		Ok(())
	}
}
