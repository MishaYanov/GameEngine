//! Device-independent decisions for Audio Sources at committed scene boundaries.
use crate::{
	EntityKey, SceneData,
	animation::MarkerId,
	asset_catalog::AssetId,
	command::PlayStatusDto,
	components::{
		AudioEventBinding, AudioSourceBus, AudioSourcePlayback, AudioSourceSpatial, ComponentId,
		LegacyCombatCue,
	},
	gameplay_events::Signal,
	world::RuntimeWorld,
};
use serde::{Deserialize, Serialize};

mod footsteps;
pub(crate) use footsteps::Footsteps;

pub const MAX_SCENE_VOICES: usize = 16;
const MAX_AUDIO_ONSETS_PER_STEP: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SceneAudioOwner {
	pub run_id: String,
	pub scene_generation: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneAudioVoice {
	pub entity: EntityKey,
	pub component: ComponentId,
	pub clip: AssetId,
	pub gain: f32,
	pub looping: bool,
	pub bus: AudioSourceBus,
	pub spatial: AudioSourceSpatial,
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	pub occlusion: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AudioOnsetCause {
	StartLoop {
		name: String,
		position: [f32; 3],
		fade_in_ms: u16,
	},
	StopLoop {
		name: String,
		fade_out_ms: u16,
	},
	Footstep {
		actor: EntityKey,
		surface: EntityKey,
		position: [f32; 3],
		pitch_cents: i16,
	},
	ProjectEvent {
		name: String,
		position: [f32; 3],
		occurrence: u32,
	},
	VariedProjectEvent {
		name: String,
		position: [f32; 3],
		occurrence: u32,
		pitch_cents: i16,
	},
	GameplaySignal {
		signal: Signal,
	},
	Sequence {
		instance: EntityKey,
		cue: u32,
	},
	AnimationMarker {
		clip: AssetId,
		marker: MarkerId,
		playback: u64,
		loop_index: u64,
	},
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommittedAudioOnset {
	pub voice: SceneAudioVoice,
	pub tick: u64,
	pub cause: AudioOnsetCause,
	pub replaces_cue: Option<LegacyCombatCue>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SceneAudioOp {
	Start {
		owner: SceneAudioOwner,
		voice: SceneAudioVoice,
	},
	Trigger {
		owner: SceneAudioOwner,
		onset: CommittedAudioOnset,
	},
	StopOwner {
		owner: SceneAudioOwner,
	},
}

#[derive(Default)]
pub struct SceneAudioState {
	owner: Option<SceneAudioOwner>,
}

impl SceneAudioOwner {
	pub fn from_play(status: &PlayStatusDto) -> Self {
		Self {
			run_id: status.run_id.clone(),
			scene_generation: status.scene_generation,
		}
	}
}

impl SceneAudioState {
	pub fn sync(&mut self, next: Option<(SceneAudioOwner, &SceneData)>) -> Vec<SceneAudioOp> {
		if self.owner.as_ref() == next.as_ref().map(|(owner, _)| owner) {
			return Vec::new();
		}
		let mut changes = Vec::new();
		if let Some(owner) = self.owner.take() {
			changes.push(SceneAudioOp::StopOwner { owner });
		}
		if let Some((owner, scene)) = next {
			changes.extend(
				entry_voices(scene)
					.into_iter()
					.map(|voice| SceneAudioOp::Start {
						owner: owner.clone(),
						voice,
					}),
			);
			self.owner = Some(owner);
		}
		changes
	}

	pub fn owns(&self, owner: &SceneAudioOwner) -> bool {
		self.owner.as_ref() == Some(owner)
	}
}

pub(crate) fn available_onsets(output: &[CommittedAudioOnset], tick: u64) -> usize {
	MAX_AUDIO_ONSETS_PER_STEP.saturating_sub(
		output
			.iter()
			.rev()
			.take_while(|onset| onset.tick == tick)
			.count(),
	)
}

/// Called only while applying new actions in a tick candidate. A rejected
/// candidate drops its onsets together with all other simulation outputs.
pub(crate) fn record_project_events(
	world: &RuntimeWorld,
	events: &[crate::game_progress::SpatialEvent],
	tick: u64,
	output: &mut Vec<CommittedAudioOnset>,
) -> Result<(), String> {
	if events.is_empty() {
		return Ok(());
	}
	let mut bindings = std::collections::BTreeMap::<_, Vec<_>>::new();
	for entity in &world.data().entities {
		let Some(source) = entity.audio_source.as_ref().filter(|source| source.enabled) else {
			continue;
		};
		if let Some(AudioEventBinding::ProjectEvent { name }) = &source.settings.event {
			bindings
				.entry(name.as_str())
				.or_default()
				.push((&entity.key, &source.settings));
			if let Some(stop) = &source.settings.stop_event {
				bindings
					.entry(stop.as_str())
					.or_default()
					.push((&entity.key, &source.settings));
			}
		}
	}
	for event in events {
		if !crate::game_progress::valid_value_key(&event.name)
			|| !event.position.iter().all(|v| v.is_finite())
		{
			return Err("Invalid spatial gameplay event".into());
		}
		let Some(keys) = bindings.get(event.name.as_str()) else {
			continue;
		};
		let occurrence = (MAX_AUDIO_ONSETS_PER_STEP - available_onsets(output, tick)) as u32;
		for &(key, settings) in keys {
			let cause = if settings.r#loop {
				// Only the last command for this loop in a simulation step matters.
				if let Some(index) = output
					.iter()
					.enumerate()
					.rev()
					.take_while(|(_, item)| item.tick == tick)
					.find_map(|(i, item)| {
						(item.voice.entity == *key && item.voice.looping).then_some(i)
					}) {
					output.remove(index);
				}
				if settings.stop_event.as_ref() == Some(&event.name) {
					if available_onsets(output, tick) == 0 {
						// Never strand an existing loop behind a burst of one-shots.
						let index = output
							.iter()
							.rposition(|item| {
								item.tick == tick
									&& !matches!(item.cause, AudioOnsetCause::StopLoop { .. })
							})
							.ok_or("Too many simultaneous audio loop stops")?;
						output.remove(index);
					}
					AudioOnsetCause::StopLoop {
						name: event.name.clone(),
						fade_out_ms: settings.fade_out_ms,
					}
				} else {
					AudioOnsetCause::StartLoop {
						name: event.name.clone(),
						position: event.position,
						fade_in_ms: settings.fade_in_ms,
					}
				}
			} else {
				AudioOnsetCause::ProjectEvent {
					name: event.name.clone(),
					position: event.position,
					occurrence,
				}
			};
			record_onset(world, key, tick, cause, output);
		}
	}
	Ok(())
}

pub(crate) fn record_onset(
	world: &RuntimeWorld,
	key: &EntityKey,
	tick: u64,
	cause: AudioOnsetCause,
	output: &mut Vec<CommittedAudioOnset>,
) {
	if available_onsets(output, tick) == 0 {
		return;
	}
	let Some(entity) = world.entity_index(key).map(|i| &world.data().entities[i]) else {
		return;
	};
	let Some(source) = entity.audio_source.as_ref().filter(|source| source.enabled) else {
		return;
	};
	let settings = &source.settings;
	let matches = match (&settings.event, &cause) {
		(
			Some(AudioEventBinding::ProjectEvent { name: expected }),
			AudioOnsetCause::ProjectEvent { name, .. } | AudioOnsetCause::StartLoop { name, .. },
		) => expected == name,
		(Some(AudioEventBinding::ProjectEvent { .. }), AudioOnsetCause::StopLoop { name, .. }) => {
			settings.stop_event.as_ref() == Some(name)
		}
		(
			Some(AudioEventBinding::Footstep { actor, surface, .. }),
			AudioOnsetCause::Footstep {
				actor: source,
				surface: hit,
				..
			},
		) => actor == source && surface.as_ref().is_none_or(|expected| expected == hit),
		(
			Some(AudioEventBinding::GameplaySignal { signal: expected }),
			AudioOnsetCause::GameplaySignal { signal },
		) => expected == signal,
		(
			Some(AudioEventBinding::AnimationMarker {
				clip: expected_clip,
				marker: expected_marker,
			}),
			AudioOnsetCause::AnimationMarker { clip, marker, .. },
		) => expected_clip == clip && expected_marker == marker,
		_ => false,
	};
	let Some(clip) = settings.clip.as_ref() else {
		return;
	};
	if settings.playback != AudioSourcePlayback::OnEvent || !matches {
		return;
	}
	let (gain, cause) = vary_event(settings, key, tick, cause);
	if output
		.iter()
		.rev()
		.take_while(|onset| onset.tick == tick)
		.any(|onset| onset.voice.entity == *key && onset.cause == cause)
	{
		return;
	}
	output.push(CommittedAudioOnset {
		voice: SceneAudioVoice {
			entity: key.clone(),
			component: source.id.clone(),
			clip: clip.asset.clone(),
			gain,
			looping: settings.r#loop,
			bus: settings.bus,
			spatial: settings.spatial,
			occlusion: settings.occlusion,
		},
		tick,
		replaces_cue: if matches!(cause, AudioOnsetCause::StopLoop { .. }) {
			None
		} else {
			settings.replaces_cue
		},
		cause,
	});
}

fn vary_event(
	settings: &crate::components::AudioSourceSettings,
	key: &EntityKey,
	tick: u64,
	cause: AudioOnsetCause,
) -> (f32, AudioOnsetCause) {
	if settings.gain_reduction_percent == 0 && settings.pitch_variation_cents == 0 {
		return (settings.gain, cause);
	}
	let (name, occurrence) = match &cause {
		AudioOnsetCause::ProjectEvent {
			name, occurrence, ..
		} => (name.as_str(), *occurrence),
		AudioOnsetCause::Footstep { surface, .. } => (surface.as_str(), 0),
		_ => return (settings.gain, cause),
	};
	// Stable FNV-1a seed and SplitMix64 finalizer keep both draws independent
	// of device timing, clip cache hits and the simulation's random stream.
	let seed = key
		.as_str()
		.bytes()
		.chain([0])
		.chain(name.bytes())
		.chain(tick.to_le_bytes())
		.chain(occurrence.to_le_bytes())
		.fold(0xcbf29ce484222325_u64, |hash, byte| {
			(hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
		});
	let seed = (seed ^ (seed >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
	let seed = (seed ^ (seed >> 27)).wrapping_mul(0x94d049bb133111eb);
	let seed = seed ^ (seed >> 31);
	let reduction = f32::from(seed as u16) / f32::from(u16::MAX)
		* f32::from(settings.gain_reduction_percent.min(100))
		/ 100.0;
	let range = settings.pitch_variation_cents.min(200);
	let pitch_cents = ((seed >> 32) % u64::from(range * 2 + 1)) as i16 - range as i16;
	(
		settings.gain * (1.0 - reduction),
		match cause {
			AudioOnsetCause::ProjectEvent {
				name,
				position,
				occurrence,
			} => AudioOnsetCause::VariedProjectEvent {
				name,
				position,
				occurrence,
				pitch_cents,
			},
			AudioOnsetCause::Footstep {
				actor,
				surface,
				position,
				..
			} => AudioOnsetCause::Footstep {
				actor,
				surface,
				position,
				pitch_cents,
			},
			other => other,
		},
	)
}

pub fn entry_voices(scene: &SceneData) -> Vec<SceneAudioVoice> {
	use std::collections::BTreeMap;

	let mut music = None;
	let mut effects = BTreeMap::new();
	for entity in &scene.entities {
		let Some(source) = entity.audio_source.as_ref() else {
			continue;
		};
		let settings = &source.settings;
		if !source.enabled || settings.playback != AudioSourcePlayback::OnSceneEnter {
			continue;
		}
		let Some(clip) = settings.clip.as_ref() else {
			continue;
		};
		let candidate = (&entity.key, source, clip);
		match settings.bus {
			AudioSourceBus::Music => {
				if music.is_none_or(|(current, _, _)| &entity.key < current) {
					music = Some(candidate);
				}
			}
			AudioSourceBus::Effects => {
				effects.insert(&entity.key, candidate);
				if effects.len() > MAX_SCENE_VOICES {
					effects.pop_last();
				}
			}
		}
	}
	music
		.into_iter()
		.chain(effects.into_values())
		.take(MAX_SCENE_VOICES)
		.map(|(key, source, clip)| SceneAudioVoice {
			entity: key.clone(),
			component: source.id.clone(),
			clip: clip.asset.clone(),
			gain: source.settings.gain,
			looping: source.settings.r#loop,
			bus: source.settings.bus,
			spatial: source.settings.spatial,
			occlusion: source.settings.occlusion,
		})
		.collect()
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::{
		audio_clip::AudioClipRef,
		components::{AudioSourceComponent, AudioSourceSettings},
		scene_data::{CURRENT_SCHEMA_VERSION, EntityData},
	};

	#[test]
	fn loop_commands_coalesce_and_reject_ambiguous_stops() {
		let mut settings = AudioSourceSettings {
			playback: AudioSourcePlayback::OnEvent,
			clip: Some(AudioClipRef {
				asset: AssetId::generate(),
			}),
			r#loop: true,
			event: Some(AudioEventBinding::ProjectEvent { name: "run".into() }),
			fade_in_ms: 50,
			fade_out_ms: 90,
			..Default::default()
		};
		assert!(settings.validate().is_err());
		settings.stop_event = Some("run".into());
		assert!(settings.validate().is_err());
		settings.stop_event = Some("rest".into());
		settings.validate().unwrap();
		let mut entity = EntityData::new(EntityKey::new("motor").unwrap(), "motor", "unused.glb");
		entity.audio_source = Some(Box::new(AudioSourceComponent {
			id: ComponentId::new("motor").unwrap(),
			enabled: true,
			settings,
		}));
		let world = RuntimeWorld::new(std::sync::Arc::new(SceneData {
			schema_version: CURRENT_SCHEMA_VERSION,
			entities: vec![entity],
			bindings: Default::default(),
			camera: Default::default(),
			default_game_camera: None,
			lights: Vec::new(),
			organization: Default::default(),
			navigation: None,
			environment: Default::default(),
		}))
		.unwrap();
		let event = |name: &str| crate::game_progress::SpatialEvent {
			name: name.into(),
			position: [1., 2., 3.],
			value: 1,
		};
		let mut output = Vec::new();
		record_project_events(&world, &[event("run")], 1, &mut output).unwrap();
		assert!(output[0].voice.looping);
		assert!(matches!(
			output[0].cause,
			AudioOnsetCause::StartLoop { fade_in_ms: 50, .. }
		));
		record_project_events(&world, &[event("run"), event("rest")], 2, &mut output).unwrap();
		assert_eq!(output.len(), 2);
		assert!(matches!(
			output[1].cause,
			AudioOnsetCause::StopLoop {
				fade_out_ms: 90,
				..
			}
		));
	}

	#[test]
	fn project_event_variation_is_bounded_and_replayable() {
		let key = EntityKey::new("footstep").unwrap();
		let mut settings = AudioSourceSettings {
			gain: 0.8,
			playback: AudioSourcePlayback::OnEvent,
			event: Some(AudioEventBinding::ProjectEvent {
				name: "step".into(),
			}),
			..Default::default()
		};
		let event = |occurrence| AudioOnsetCause::ProjectEvent {
			name: "step".into(),
			position: [1., 2., 3.],
			occurrence,
		};
		assert_eq!(vary_event(&settings, &key, 3, event(0)), (0.8, event(0)));
		let legacy = serde_json::to_value(&settings).unwrap();
		assert!(legacy.get("pitch_variation_cents").is_none());
		assert!(legacy.get("gain_reduction_percent").is_none());
		assert_eq!(
			serde_json::from_value::<AudioSourceSettings>(legacy).unwrap(),
			settings
		);
		settings.pitch_variation_cents = 200;
		settings.gain_reduction_percent = 25;
		settings.validate().unwrap();
		let sample = |tick, index| vary_event(&settings, &key, tick, event(index));
		for i in 0..32 {
			let (gain, cause) = sample(3, i);
			assert!((0.6..=0.8).contains(&gain));
			assert!(
				matches!(cause, AudioOnsetCause::VariedProjectEvent {pitch_cents: -200..=200, occurrence, ..} if occurrence == i)
			);
			assert_eq!(sample(3, i), (gain, cause));
		}
		assert_ne!(sample(3, 0).0, sample(3, 1).0);
		assert_ne!(sample(3, 0).1, sample(4, 0).1);
		settings.pitch_variation_cents = 201;
		assert!(settings.validate().is_err());
		settings.pitch_variation_cents = 0;
		settings.gain_reduction_percent = 101;
		assert!(settings.validate().is_err());
		settings.gain_reduction_percent = 10;
		settings.event = None;
		assert!(settings.validate().is_err());
	}

	#[test]
	fn scene_entries_are_capped_ordered_and_reset_with_the_owner() {
		let clip_id = AssetId::generate();
		let make = |key: String, bus, enabled| {
			let mut entity = EntityData::new(EntityKey::new(&key).unwrap(), key, "unused.glb");
			entity.audio_source = Some(Box::new(AudioSourceComponent {
				id: ComponentId::new("source").unwrap(),
				enabled,
				settings: AudioSourceSettings {
					clip: Some(AudioClipRef {
						asset: clip_id.clone(),
					}),
					bus,
					r#loop: true,
					..Default::default()
				},
			}));
			entity
		};
		let mut entities = (0..32)
			.rev()
			.map(|i| make(format!("effect-{i:02}"), AudioSourceBus::Effects, true))
			.collect::<Vec<_>>();
		entities.extend([
			make("music-b".into(), AudioSourceBus::Music, true),
			make("music-a".into(), AudioSourceBus::Music, true),
			make("disabled".into(), AudioSourceBus::Effects, false),
		]);
		let scene = SceneData {
			schema_version: CURRENT_SCHEMA_VERSION,
			entities,
			bindings: Default::default(),
			camera: Default::default(),
			default_game_camera: None,
			lights: Vec::new(),
			organization: Default::default(),
			navigation: None,
			environment: Default::default(),
		};
		let mut state = SceneAudioState::default();
		let first = SceneAudioOwner {
			run_id: "initial".into(),
			scene_generation: 1,
		};
		let second = SceneAudioOwner {
			run_id: "restart".into(),
			scene_generation: 1,
		};
		let starts = state.sync(Some((first.clone(), &scene)));
		assert_eq!(starts.len(), MAX_SCENE_VOICES);
		assert!(
			matches!(&starts[0], SceneAudioOp::Start { voice, .. } if voice.entity.as_str() == "music-a")
		);
		assert!(
			matches!(&starts[15], SceneAudioOp::Start { voice, .. } if voice.entity.as_str() == "effect-14")
		);
		assert!(state.sync(Some((first.clone(), &scene))).is_empty());
		let changes = state.sync(Some((second.clone(), &scene)));
		assert!(matches!(&changes[0], SceneAudioOp::StopOwner { owner } if owner == &first));
		assert_eq!(changes.len(), MAX_SCENE_VOICES + 1);
		assert!(!state.owns(&first));
		assert!(state.owns(&second));
		assert_eq!(
			state.sync(None),
			[SceneAudioOp::StopOwner { owner: second }]
		);
	}
}
