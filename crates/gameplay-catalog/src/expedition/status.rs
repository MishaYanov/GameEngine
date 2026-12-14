use engine_core::{
	input::{ActionBinding, InputActionMap, InputProfile, Key, NativeKeyCode},
	simulation_session::GameplayStatus,
};

use super::{ExpeditionProgress, Stage, actors::Target, progress::Message, quest::Expedition};

pub(super) struct Controls {
	interact: String,
	heal: String,
	inventory: String,
}

impl Controls {
	pub fn new(map: Option<&InputActionMap>, profile: Option<&InputProfile>) -> Self {
		// The active action map owns all prompts, including unbound actions.
		let binding = |id: &str| {
			match map {
				Some(map) => Self::map_label(map, id),
				None => profile.and_then(|p| Self::profile_label(p, id)),
			}
			.unwrap_or_else(|| "Unbound".into())
		};
		Self {
			interact: binding("interact"),
			heal: binding("heal"),
			inventory: binding("inventory"),
		}
	}

	// Keep all three labels within GameplayStatus::MAX_TEXT_BYTES.
	fn keyboard(key: Key) -> String {
		match key {
			Key::MediaTrackPrevious => "PrevTrack".into(),
			Key::Unidentified(NativeKeyCode::Android(id)) => format!("Android {id:X}"),
			_ => {
				let code = key.physical_code();
				code.strip_prefix("Key")
					.unwrap_or(&code)
					.replace("NumpadMemory", "NumMem")
			}
		}
	}

	fn map_label(map: &InputActionMap, id: &str) -> Option<String> {
		let action = map.actions.iter().find(|entry| entry.id == id)?;
		let mut pad = None;
		for binding in &action.bindings {
			match binding {
				ActionBinding::Key { key } => return Some(Self::keyboard(*key)),
				ActionBinding::GamepadButton { button } if pad.is_none() => pad = Some(*button),
				_ => {}
			}
		}
		pad.map(|button| format!("Pad {button:?}"))
	}

	fn profile_label(profile: &InputProfile, id: &str) -> Option<String> {
		if let Some(entry) = profile.actions.iter().find(|entry| entry.id == id) {
			return Some(Self::keyboard(entry.key));
		}
		profile
			.mouse_actions
			.iter()
			.find(|entry| entry.id == id)?
			.button
			.input_code()
			.map(str::to_owned)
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

	fn message(&self, message: Message, controls: &Controls) -> String {
		let keeper = &self.settings.keeper_name;
		match message {
			Message::Welcome => format!("{keeper} — {}", self.settings.greeting),
			Message::NeedKeeper => format!("Find {keeper} at the crossroads first."),
			Message::NeedSupplies => "The beacon still needs fuel.".into(),
			Message::Timber => "Packed dry timber.".into(),
			Message::Oil => "Packed a flask of lamp oil.".into(),
			Message::Herbs => format!(
				"Picked healing herbs. Press {} to recover health.",
				controls.heal
			),
			Message::Healing => "You used a bundle of herbs.".into(),
			Message::Rest => "You rest by the fire. Health restored and checkpoint set.".into(),
			Message::RangerGift => {
				format!(
					"Ranger — {keeper} sent you? Take these herbs. I'll show you how to approach deer."
				)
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

	pub fn describe(
		&self,
		state: &ExpeditionProgress,
		target: Option<Target>,
		controls: &Controls,
	) -> GameplayStatus {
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
				controls.interact,
				self.prompt(target, state)
			));
		}
		let detail = if state.complete() {
			self.message(Message::Reward, controls)
		} else if state.inventory_open {
			let items = state.inventory();
			format!(
				"Timber {} · Oil {} · Herbs {} · Village {} · Rangers {} · [{}] Heal · [{}] Close",
				items.timber,
				items.oil,
				items.herbs,
				state.village_trust(),
				state.ranger_trust(),
				controls.heal,
				controls.inventory
			)
		} else if let Some(message) = state.message {
			self.message(message, controls)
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
				controls.interact,
				controls.inventory,
				controls.heal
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

#[test]
fn effective_action_map_wins_even_when_a_legacy_key_exists() {
	use engine_core::input::{FaceButton, GameInputBinding};
	let mut map = InputActionMap::starter();
	let action = map
		.actions
		.iter_mut()
		.find(|entry| entry.id == "attack")
		.unwrap();
	action.id = "interact".into();
	action.bindings = vec![
		ActionBinding::GamepadButton {
			button: FaceButton::X,
		},
		ActionBinding::Key { key: Key::Q },
	];
	let profile = InputProfile {
		actions: vec![GameInputBinding {
			id: "interact".into(),
			key: Key::E,
			animation_parameter: None,
		}],
		..Default::default()
	};
	assert_eq!(Controls::new(Some(&map), Some(&profile)).interact, "Q");
	map.actions
		.iter_mut()
		.find(|entry| entry.id == "interact")
		.unwrap()
		.bindings
		.pop();
	assert_eq!(Controls::new(Some(&map), Some(&profile)).interact, "Pad X");
}
