use engine_core::{project::ProjectData, simulation_session::GameplayStatus};

use super::{ExpeditionProgress, Stage, actors::Target, progress::Message, quest::Expedition};

pub(super) struct Controls {
	interact: String,
	heal: String,
	inventory: String,
}

impl Controls {
	pub fn new(project: &ProjectData) -> Self {
		let binding = |id: &str| {
			if let Some(profile) = &project.input_profile {
				if let Some(binding) = profile.actions.iter().find(|entry| entry.id == id) {
					let code = binding.key.physical_code();
					let label = code.strip_prefix("Key").unwrap_or(&code);
					// Keep three prompts and the live status within the 128-byte
					// engine limit even with long physical keyboard scan codes.
					if label.len() <= 16 {
						return label.to_owned();
					}
				}
				if let Some(binding) = profile.mouse_actions.iter().find(|entry| entry.id == id) {
					return format!("{:?}", binding.button);
				}
			}
			id.to_owned()
		};
		Self {
			interact: binding("interact"),
			heal: binding("heal"),
			inventory: binding("inventory"),
		}
	}
}

impl Expedition {
	fn prompt(&self, target: Target, state: &ExpeditionProgress) -> &'static str {
		match target {
			Target::Keeper => "Talk to keeper",
			Target::Camp => "Rest and save",
			Target::Ranger => "Talk to ranger",
			Target::Herbs => "Pick herbs",
			_ if !state.met_keeper => "Meet the keeper first",
			Target::Timber => "Collect timber",
			Target::Oil => "Collect oil",
			Target::Beacon if state.stage() == Stage::Relight => "Light beacon",
			Target::Beacon => "Inspect beacon",
		}
	}

	fn message(&self, message: Message) -> String {
		let keeper = &self.settings.keeper_name;
		match message {
			Message::Welcome => format!("{keeper} — {}", self.settings.greeting),
			Message::NeedKeeper => format!("Find {keeper} at the crossroads first."),
			Message::NeedSupplies => "The beacon still needs fuel.".into(),
			Message::Timber => "Packed dry timber.".into(),
			Message::Oil => "Packed a flask of lamp oil.".into(),
			Message::Herbs => format!(
				"Picked healing herbs. Press {} to recover health.",
				self.controls.heal
			),
			Message::Healing => "You used a bundle of herbs.".into(),
			Message::Rest => "You rest by the fire. Health restored and checkpoint set.".into(),
			Message::RangerGift => {
				format!("Ranger — {keeper} sent you? Take these herbs. I'll show you how to approach deer.")
			}
			Message::RangerThanks => {
				"Ranger — Come in any time. The rain can't reach you here.".into()
			}
			Message::Cold => "Rain is draining your health. Find shelter or use herbs.".into(),
			Message::NoHerbs => "No herbs left. Rest at camp.".into(),
			Message::Healthy => "Already at full health.".into(),
			Message::Reward => "Keeper's badge earned. The rain can no longer hurt you.".into(),
			Message::TooFar => "Move closer and check for a clear path.".into(),
		}
	}

	pub fn describe(&self, state: &ExpeditionProgress, target: Option<Target>) -> GameplayStatus {
		let mut objective = match state.stage() {
			Stage::MeetKeeper => format!("Meet {} at the crossroads", self.settings.keeper_name),
			Stage::Gather if state.timber => "Find the lamp oil".into(),
			Stage::Gather if state.oil => "Find dry timber".into(),
			Stage::Gather if self.settings.resource_target == 1 => {
				"Gather timber or lamp oil".into()
			}
			Stage::Gather => "Gather timber and lamp oil".into(),
			Stage::Relight => "Relight the beacon".into(),
			Stage::Complete => self.settings.ending.clone(),
		};
		if let Some(target) = target
			&& !state.complete()
		{
			objective.push_str(&format!(
				"  [{}] {}",
				self.controls.interact,
				self.prompt(target, state)
			));
		}
		let detail = if state.inventory_open {
			let items = state.inventory();
			format!(
				"Timber {} · Oil {} · Herbs {} · Village {} · Rangers {} · [{}] Heal · [{}] Close",
				items.timber,
				items.oil,
				items.herbs,
				state.village_trust(),
				state.ranger_trust(),
				self.controls.heal,
				self.controls.inventory
			)
		} else if let Some(message) = state.message {
			self.message(message)
		} else {
			let sky = state.environment();
			let minutes = (sky.hour * 60.).floor() as u32;
			let weather = if state.sheltered() {
				"Sheltered"
			} else if sky.rain > 0. {
				"Rain"
			} else {
				"Clear"
			};
			format!(
				"{:02}:{:02} {} · HP {}/{} · Trust {} · [{}] Interact  [{}] Pack  [{}] Heal",
				minutes / 60,
				minutes % 60,
				weather,
				state.health(),
				state.max_health(),
				state.trust(),
				self.controls.interact,
				self.controls.inventory,
				self.controls.heal
			)
		};
		GameplayStatus {
			objective,
			detail: Some(detail),
			completed: state.complete(),
			score: Some(i32::from(state.trust())),
		}
	}
}
