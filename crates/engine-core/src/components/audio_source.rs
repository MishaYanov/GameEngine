use super::ComponentId;
use crate::{
	animation::MarkerId, asset_catalog::AssetId, audio_clip::AudioClipRef, gameplay_events::Signal,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioSourcePlayback {
	OnSceneEnter,
	OnEvent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioSourceBus {
	Effects,
	Music,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LegacyCombatCue {
	Swing,
	Hit,
	Hurt,
	Victory,
	Defeat,
}

impl LegacyCombatCue {
	pub fn id(self) -> &'static str {
		match self {
			Self::Swing => "swing",
			Self::Hit => "hit",
			Self::Hurt => "hurt",
			Self::Victory => "victory",
			Self::Defeat => "defeat",
		}
	}
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AudioEventBinding {
	ProjectEvent {
		name: String,
	},
	Footstep {
		actor: crate::EntityKey,
		#[serde(default, skip_serializing_if = "Option::is_none")]
		surface: Option<crate::EntityKey>,
		step_cm: u16,
	},
	GameplaySignal {
		signal: Signal,
	},
	AnimationMarker {
		clip: AssetId,
		marker: MarkerId,
	},
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum AudioSourceSpatial {
	#[default]
	TwoD,
	Spatial {
		near: f32,
		far: f32,
	},
}

impl AudioSourceSpatial {
	fn is_two_d(&self) -> bool {
		matches!(self, Self::TwoD)
	}

	fn validate(self) -> Result<(), String> {
		match self {
			Self::TwoD => Ok(()),
			Self::Spatial { near, far }
				if near.is_finite()
					&& far.is_finite()
					&& near >= 0.0 && far > near
					&& far <= 10_000.0 =>
			{
				Ok(())
			}
			Self::Spatial { .. } => {
				Err("Spatial Audio Source distances require 0 ≤ near < far ≤ 10000".into())
			}
		}
	}
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudioSourceSettings {
	pub clip: Option<AudioClipRef>,
	pub gain: f32,
	#[serde(default, skip_serializing_if = "is_zero")]
	pub gain_reduction_percent: u8,
	#[serde(default, skip_serializing_if = "is_zero")]
	pub pitch_variation_cents: u16,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub stop_event: Option<String>,
	#[serde(default, skip_serializing_if = "is_zero")]
	pub fade_in_ms: u16,
	#[serde(default, skip_serializing_if = "is_zero")]
	pub fade_out_ms: u16,
	pub r#loop: bool,
	pub playback: AudioSourcePlayback,
	pub bus: AudioSourceBus,
	#[serde(default, skip_serializing_if = "AudioSourceSpatial::is_two_d")]
	pub spatial: AudioSourceSpatial,
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	pub occlusion: bool,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub event: Option<AudioEventBinding>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub replaces_cue: Option<LegacyCombatCue>,
}

fn is_zero<T: Default + PartialEq>(value: &T) -> bool {
	*value == T::default()
}

impl Default for AudioSourceSettings {
	fn default() -> Self {
		Self {
			clip: None,
			gain: 1.0,
			gain_reduction_percent: 0,
			pitch_variation_cents: 0,
			stop_event: None,
			fade_in_ms: 0,
			fade_out_ms: 0,
			r#loop: false,
			playback: AudioSourcePlayback::OnSceneEnter,
			bus: AudioSourceBus::Effects,
			spatial: AudioSourceSpatial::TwoD,
			occlusion: false,
			event: None,
			replaces_cue: None,
		}
	}
}

impl AudioSourceSettings {
	pub fn validate(&self) -> Result<(), String> {
		if self.gain_reduction_percent > 100 || self.pitch_variation_cents > 200 {
			return Err("Audio variation permits up to 100% gain reduction and ±200 cents".into());
		}
		if (self.gain_reduction_percent != 0 || self.pitch_variation_cents != 0)
			&& (self.r#loop
				|| !matches!(
					self.event,
					Some(
						AudioEventBinding::ProjectEvent { .. } | AudioEventBinding::Footstep { .. }
					)
				)) {
			return Err("Audio variation requires a one-shot project event or footstep".into());
		}
		if let Some(AudioEventBinding::Footstep {
			actor,
			surface,
			step_cm,
		}) = &self.event
		{
			actor.validate()?;
			if let Some(surface) = surface {
				surface.validate()?;
			}
			if !(10..=500).contains(step_cm) {
				return Err("Footstep spacing must be 10–500 cm".into());
			}
		}
		if let Some(AudioEventBinding::ProjectEvent { name }) = &self.event
			&& self.r#loop
		{
			if !self
				.stop_event
				.as_ref()
				.is_some_and(|stop| stop != name && crate::game_progress::valid_value_key(stop))
			{
				return Err("A looping project event needs a distinct stop event".into());
			}
			if self.fade_in_ms > 10000 || self.fade_out_ms > 10000 {
				return Err("Loop fades must be 0–10000 ms".into());
			}
		} else if self.stop_event.is_some() || self.fade_in_ms != 0 || self.fade_out_ms != 0 {
			return Err("Stop events and fades require a looping project event".into());
		}
		if let Some(AudioEventBinding::ProjectEvent { name }) = &self.event
			&& !crate::game_progress::valid_value_key(name)
		{
			return Err(
				"Project event names require 1–64 letters, digits, dots, dashes or underscores"
					.into(),
			);
		}
		if self.occlusion && (self.spatial.is_two_d() || self.bus != AudioSourceBus::Effects) {
			return Err("Audio occlusion requires a spatial Effects source".into());
		}
		if self.event.is_some()
			&& (self.playback != AudioSourcePlayback::OnEvent
				|| (self.r#loop
					&& !matches!(self.event, Some(AudioEventBinding::ProjectEvent { .. })))
				|| self.bus != AudioSourceBus::Effects)
		{
			return Err(
				"Audio events require On Event and Effects. Only project events can loop".into(),
			);
		}
		if self.replaces_cue.is_some() && (self.event.is_none() || self.clip.is_none()) {
			return Err("Replacing a legacy cue requires an event and Audio Clip".into());
		}
		if self.gain.is_finite() && (0.0..=1.0).contains(&self.gain) {
			self.spatial.validate()
		} else {
			Err("Audio Source gain requires a finite value from 0 to 1".into())
		}
	}
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudioSourceComponent {
	pub id: ComponentId,
	pub enabled: bool,
	pub settings: AudioSourceSettings,
}
