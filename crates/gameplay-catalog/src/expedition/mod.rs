//! A configurable, single-scene expedition. The project owns the fiction and
//! controls, scene bindings identify the cast, and Play owns all mutable state.

mod actors;
mod progress;
mod quest;
mod status;

use std::sync::Arc;

use engine_core::{
	command::{GameplayModuleDescriptorDto, GameplayRoleDescriptorDto},
	game_progress::ProgressState,
	project::ProjectData,
	scene_catalog::SceneId,
	simulation_session::{
		ConfiguredBehaviorFactory, GameModule, GameModuleFactory, ModuleSettingReferences,
		PreparedModuleConfig,
	},
};
use serde::{Deserialize, Serialize};

pub use actors::{INTERACTION_RANGE, visible_distance_squared};
pub use progress::{Environment, ExpeditionProgress, Inventory, Stage};

pub const ID: &str = "expedition";

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
	pub day_seconds: u32,
	pub max_health: u16,
	/// One accepts either supply, two requires both.
	pub resource_target: u8,
	pub weather: bool,
	pub wildlife: bool,
	pub schedules: bool,
	pub keeper_name: String,
	pub greeting: String,
	pub ending: String,
}

impl Default for Settings {
	fn default() -> Self {
		Self {
			day_seconds: 120,
			max_health: 100,
			resource_target: 2,
			weather: true,
			wildlife: true,
			schedules: true,
			keeper_name: "Mira".into(),
			greeting: "Our last caravan is still out there. Light the beacon to guide them home."
				.into(),
			ending: "The caravan follows your light home. You are now a keeper of the Crossroads."
				.into(),
		}
	}
}

impl Settings {
	pub fn from_project(project: &ProjectData) -> Result<Self, String> {
		let settings: Self = project
			.gameplay_settings
			.as_ref()
			.map(Self::deserialize)
			.transpose()
			.map_err(|error| format!("Invalid expedition settings. {error}"))?
			.unwrap_or_default();
		settings.validate()?;
		Ok(settings)
	}

	pub fn validate(&self) -> Result<(), String> {
		if !(20..=3600).contains(&self.day_seconds) {
			return Err("Expedition day_seconds must be 20..=3600".into());
		}
		if !(10..=1000).contains(&self.max_health) {
			return Err("Expedition max_health must be 10..=1000".into());
		}
		if !(1..=2).contains(&self.resource_target) {
			return Err("Expedition resource_target must be 1 or 2".into());
		}
		for (name, value, limit) in [
			("keeper_name", &self.keeper_name, 24),
			("greeting", &self.greeting, 96),
			("ending", &self.ending, 128),
		] {
			if value.trim().is_empty()
				|| value.len() > limit
				|| value
					.chars()
					.any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
			{
				return Err(format!(
					"Expedition {name} must be a single line of 1..={limit} UTF-8 bytes"
				));
			}
		}
		Ok(())
	}
}

const ROLES: &[(&str, &str, &str)] = &[
	(
		"keeper",
		"Village keeper",
		"Active actor root at chest height without a collider.",
	),
	(
		"timber",
		"Timber",
		"Visible supply mesh without a collider.",
	),
	("oil", "Lamp oil", "Visible supply mesh without a collider."),
	(
		"beacon",
		"Beacon",
		"Visible flame mesh that turns gold on completion.",
	),
	("camp", "Rest camp", "Optional shelter and recovery point."),
	(
		"herbs",
		"Healing herbs",
		"Optional visible herb mesh without a collider.",
	),
	(
		"ranger",
		"Village ranger",
		"Optional actor root with a one-time gift for allies.",
	),
	(
		"deer",
		"Deer",
		"Optional actor root above ground. Leave two metres free on each side along Z.",
	),
];

pub fn descriptor() -> GameplayModuleDescriptorDto {
	GameplayModuleDescriptorDto {
		id: ID.into(),
		label: "Expedition".into(),
		description: "Meet the keeper, gather supplies and rekindle a beacon in a living village."
			.into(),
		default_roles: ROLES
			.iter()
			.map(|&(name, label, hint)| GameplayRoleDescriptorDto {
				name: name.into(),
				label: label.into(),
				requirement_hint: hint.into(),
			})
			.collect(),
		scene_roles: Default::default(),
	}
}

pub(super) fn resolve(project: &ProjectData) -> Result<Arc<dyn GameModuleFactory>, String> {
	let settings = Settings::from_project(project)?;
	let initial = ExpeditionProgress::new(project, &settings)?;
	Ok(Arc::new(Factory { settings, initial }))
}

struct Factory {
	settings: Settings,
	initial: ExpeditionProgress,
}

impl GameModuleFactory for Factory {
	fn create_progress(&self) -> Result<ProgressState, String> {
		ProgressState::new(self.initial)
	}

	fn prefab_references(&self, _: &serde_json::Value) -> Result<ModuleSettingReferences, String> {
		Ok(ModuleSettingReferences::default())
	}

	fn create(&self, _: &ProjectData, _: &SceneId) -> Result<Box<dyn GameModule>, String> {
		Err("Expedition requires a prepared scene with gameplay bindings".into())
	}

	fn create_prepared(
		&self,
		config: PreparedModuleConfig<'_>,
	) -> Result<Box<dyn GameModule>, String> {
		if config.scene_id() != &config.project().startup_scene_id {
			return ConfiguredBehaviorFactory.create_prepared(config);
		}
		let cast = actors::Cast::bind(config.document())?;
		let controls = status::Controls::new(None, config.project().input_profile.as_ref());
		Ok(Box::new(quest::Expedition {
			base: ConfiguredBehaviorFactory.create_prepared(config)?,
			cast,
			controls,
			settings: self.settings.clone(),
		}))
	}
}
