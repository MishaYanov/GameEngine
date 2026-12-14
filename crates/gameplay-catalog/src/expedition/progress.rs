use engine_core::{
	EntityKey, SceneData,
	game_progress::{GameProgress, ProgressAction},
	project::ProjectData,
};
use serde::{Deserialize, Serialize};

use super::{ID, Settings};

const SAVE_VERSION: u8 = 1;

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Stage {
	MeetKeeper,
	Gather,
	Relight,
	Complete,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct Inventory {
	pub timber: u8,
	pub oil: u8,
	pub herbs: u8,
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Environment {
	/// Local solar time in [0,24).
	pub hour: f32,
	/// Solar intensity and precipitation are independent, both normalized.
	pub daylight: f32,
	pub rain: f32,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Rules {
	hz: u32,
	day_seconds: u32,
	max_health: u16,
	resource_target: u8,
	weather: bool,
	wildlife: bool,
	schedules: bool,
}

impl Rules {
	fn new(project: &ProjectData, settings: &Settings) -> Result<Self, String> {
		if project.gameplay_module.as_deref() != Some(ID) {
			return Err("Expected an expedition project".into());
		}
		let rules = Self {
			hz: project.fixed_hz,
			day_seconds: settings.day_seconds,
			max_health: settings.max_health,
			resource_target: settings.resource_target,
			// Authored weather replaces the generated sky. Never apply cold
			// damage from a hidden procedural storm.
			weather: settings.weather
				&& project
					.environment_profile_for(&project.startup_scene_id)
					.is_none(),
			wildlife: settings.wildlife,
			schedules: settings.schedules,
		};
		rules.validate()?;
		Ok(rules)
	}

	fn validate(self) -> Result<(), String> {
		if !(1..=1000).contains(&self.hz)
			|| !(20..=3600).contains(&self.day_seconds)
			|| !(10..=1000).contains(&self.max_health)
			|| !(1..=2).contains(&self.resource_target)
		{
			return Err("Invalid expedition rules in checkpoint".into());
		}
		Ok(())
	}
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) enum Message {
	Welcome,
	NeedKeeper,
	NeedSupplies,
	Timber,
	Oil,
	Herbs,
	Healing,
	Rest,
	RangerGift,
	RangerThanks,
	Cold,
	NoHerbs,
	Healthy,
	Reward,
	TooFar,
}

/// Fixed-size state. Stage, trust, weather and remaining supplies are derived
/// from a single set of facts, including when a save is loaded.
#[derive(Debug, Copy, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExpeditionProgress {
	version: u8,
	rules: Rules,
	tick: u64,
	health: u16,
	exposure: u32,
	#[serde(skip)]
	sheltered: bool,
	pub(super) met_keeper: bool,
	pub(super) ranger_gift: bool,
	pub(super) timber: bool,
	pub(super) oil: bool,
	pub(super) herbs: bool,
	herbs_used: u8,
	pub(super) lit: bool,
	#[serde(skip)]
	pub(super) restoring_visuals: bool,
	checkpoint_id: u32,
	checkpoint: Option<[f32; 3]>,
	#[serde(skip)]
	pub(super) inventory_open: bool,
	#[serde(skip)]
	pub(super) message: Option<Message>,
	#[serde(skip)]
	message_left: u32,
}

impl ExpeditionProgress {
	pub const MAX_SAVE_BYTES: usize = 4096;

	pub(super) fn new(project: &ProjectData, settings: &Settings) -> Result<Self, String> {
		Ok(Self {
			version: SAVE_VERSION,
			rules: Rules::new(project, settings)?,
			tick: 0,
			health: settings.max_health,
			exposure: 0,
			sheltered: false,
			met_keeper: false,
			ranger_gift: false,
			timber: false,
			oil: false,
			herbs: false,
			herbs_used: 0,
			lit: false,
			restoring_visuals: false,
			checkpoint_id: 0,
			checkpoint: None,
			inventory_open: false,
			message: None,
			message_left: 0,
		})
	}

	pub fn stage(&self) -> Stage {
		if self.lit {
			Stage::Complete
		} else if !self.met_keeper {
			Stage::MeetKeeper
		} else if self.supplies() < self.rules.resource_target {
			Stage::Gather
		} else {
			Stage::Relight
		}
	}

	pub fn complete(&self) -> bool {
		self.lit
	}

	fn supplies(&self) -> u8 {
		u8::from(self.timber) + u8::from(self.oil)
	}

	pub fn inventory(&self) -> Inventory {
		Inventory {
			timber: u8::from(self.timber && !self.lit),
			oil: u8::from(self.oil && !self.lit),
			herbs: (u8::from(self.herbs) + u8::from(self.ranger_gift))
				.saturating_sub(self.herbs_used),
		}
	}

	/// The keeper's introduction grants access to the ranger. The returning
	/// caravan awards two additional points with the village.
	pub fn village_trust(&self) -> u8 {
		u8::from(self.met_keeper) + 2 * u8::from(self.lit)
	}

	/// The ranger teaches allies to approach grazing wildlife quietly.
	pub fn ranger_trust(&self) -> u8 {
		u8::from(self.ranger_gift)
	}

	pub fn trust(&self) -> u8 {
		self.village_trust() + self.ranger_trust()
	}

	pub fn health(&self) -> u16 {
		self.health
	}

	pub fn sheltered(&self) -> bool {
		self.sheltered
	}

	pub fn max_health(&self) -> u16 {
		self.rules.max_health
	}

	pub fn checkpoint_id(&self) -> u32 {
		self.checkpoint_id
	}

	pub fn checkpoint(&self) -> Option<[f32; 3]> {
		self.checkpoint
	}

	/// Create a manual save at the current player position without mutating the
	/// live checkpoint or triggering autosave. to_bytes validates this copy.
	pub fn at_position(mut self, position: [f32; 3]) -> Self {
		self.checkpoint = Some(position);
		self.checkpoint_id = self.checkpoint_id.max(1);
		self
	}

	pub(super) fn mark_checkpoint(&mut self, position: [f32; 3]) {
		self.checkpoint_id = self.checkpoint_id.saturating_add(1);
		self.checkpoint = Some(position);
	}

	pub fn environment(&self) -> Environment {
		let day_ticks = u64::from(self.rules.hz) * u64::from(self.rules.day_seconds);
		let fraction = (self.tick % day_ticks.max(1)) as f32 / day_ticks.max(1) as f32;
		let hour = (10.0 + fraction * 24.0) % 24.0;
		let sun = ((hour - 6.0) * std::f32::consts::PI / 12.0).sin();
		// A front passes late in the day. Short ramps avoid lighting jumps.
		let rain = if self.rules.weather {
			((hour - 14.0).min(20.0 - hour) * 2.0).clamp(0.0, 1.0)
		} else {
			0.0
		};
		Environment {
			hour,
			daylight: (sun * 0.84 + 0.16).clamp(0.0, 1.0),
			rain,
		}
	}

	pub(super) fn notify(&mut self, message: Message) {
		self.message = Some(message);
		self.message_left = self.rules.hz * 4;
	}

	pub(super) fn advance(&mut self, sheltered: bool) {
		self.sheltered = sheltered;
		self.tick = self.tick.saturating_add(1);
		self.message_left = self.message_left.saturating_sub(1);
		if self.message_left == 0 {
			self.message = None;
		}
		if sheltered || self.lit || self.environment().rain < 0.5 {
			self.exposure = 0;
			return;
		}
		self.exposure += 1;
		if self.exposure == self.rules.hz * 4 {
			self.exposure = 0;
			// Exposure can weaken a traveller, but never strand them far from camp.
			self.health = self
				.health
				.saturating_sub(self.max_health().div_ceil(10))
				.max(1);
			if self.message.is_none() {
				self.notify(Message::Cold);
			}
		}
	}

	pub(super) fn recover(&mut self) {
		self.health = self.max_health();
		self.exposure = 0;
	}

	pub(super) fn heal(&mut self) -> bool {
		if self.health == self.max_health() {
			self.notify(Message::Healthy);
			return false;
		}
		if self.inventory().herbs == 0 {
			self.notify(Message::NoHerbs);
			return false;
		}
		self.herbs_used += 1;
		self.health = (self.health + self.max_health().div_ceil(2)).min(self.max_health());
		self.notify(Message::Healing);
		true
	}

	pub fn to_bytes(&self) -> Result<Vec<u8>, String> {
		self.validate()?;
		serde_json::to_vec(self).map_err(|error| error.to_string())
	}

	pub fn from_bytes(bytes: &[u8], project: &ProjectData) -> Result<Self, String> {
		if bytes.len() > Self::MAX_SAVE_BYTES {
			return Err(format!(
				"Expedition checkpoint exceeds {} bytes",
				Self::MAX_SAVE_BYTES
			));
		}
		let state: Self = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
		state.validate()?;
		// Leave headroom for future updates before adopting an external save.
		if state.tick > i64::MAX as u64 {
			return Err("Invalid expedition checkpoint time".into());
		}
		if state.rules != Rules::new(project, &Settings::from_project(project)?)? {
			return Err("Expedition checkpoint does not match the current project rules".into());
		}
		Ok(state)
	}

	/// For an already prepared player. A controller-owned transform must be
	/// restored before preparation using restored_document.
	pub fn restore_action(&self) -> Result<ProgressAction, String> {
		self.validate()?;
		// Unlike a fresh scene load, applying an old checkpoint in place can
		// leave a later state’s hidden pickups and lit beacon in the world.
		ProgressAction::new::<Self>(Advance(Self {
			restoring_visuals: true,
			..*self
		}))
	}

	/// Rebuild the Play copy from authored data without persisting runtime edits.
	pub fn restored_document(&self, authored: &SceneData) -> Result<SceneData, String> {
		self.validate()?;
		let mut scene = authored.clone();
		if let Some(position) = self.checkpoint {
			let player = scene
				.entities
				.iter_mut()
				.find(|entity| entity.is_local_player())
				.ok_or("Cannot restore an expedition without a local player")?;
			player.transform.position = position;
		}
		Ok(scene)
	}
}

pub struct Advance(pub(super) ExpeditionProgress);

impl GameProgress for ExpeditionProgress {
	type Action = Advance;

	fn validate(&self) -> Result<(), String> {
		self.rules.validate()?;
		let achievements = u32::from(self.met_keeper)
			+ u32::from(self.supplies())
			+ u32::from(self.herbs)
			+ u32::from(self.ranger_gift)
			+ u32::from(self.lit);
		if self.version != SAVE_VERSION
			|| self.tick == u64::MAX
			|| !(1..=self.max_health()).contains(&self.health)
			|| self.exposure >= self.rules.hz * 4
			|| (!self.rules.weather && (self.health != self.max_health() || self.exposure != 0))
			|| (self.lit && self.exposure != 0)
			|| self.herbs_used > u8::from(self.herbs) + u8::from(self.ranger_gift)
			|| (!self.met_keeper && (self.ranger_gift || self.timber || self.oil))
			|| self.supplies() > self.rules.resource_target
			|| (self.lit
				&& (self.supplies() != self.rules.resource_target
					|| self.health != self.max_health()))
			|| self.checkpoint_id < achievements
			|| u64::from(self.checkpoint_id) > self.tick.saturating_add(1)
			|| self.checkpoint.is_some() != (self.checkpoint_id != 0)
			|| self.checkpoint.is_some_and(|point| {
				point
					.iter()
					.any(|n| !n.is_finite() || n.abs() > 1_000_000.0)
			}) {
			return Err("Invalid or incompatible expedition checkpoint".into());
		}
		Ok(())
	}

	fn retained_bytes(&self) -> usize {
		size_of::<Self>()
	}

	fn action_bytes(_: &Advance) -> usize {
		size_of::<Advance>()
	}

	fn apply(&mut self, action: &Advance) -> Result<(), String> {
		if self.rules != action.0.rules {
			return Err("Cannot apply an expedition checkpoint with different rules".into());
		}
		*self = action.0;
		Ok(())
	}

	fn ui_health(&self, _: &EntityKey, local: bool) -> Option<(f32, f32)> {
		local.then_some((f32::from(self.health), f32::from(self.max_health())))
	}
}
