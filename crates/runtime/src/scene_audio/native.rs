//! Windows scene audio admission, acoustic observations, and output lifecycle.

use std::{
	collections::BTreeMap,
	path::Path,
	sync::Arc,
	time::{Duration, Instant},
};

use bridge::audio_clip::AudioClip;
use engine_core::{
	EntityKey, SceneData,
	asset_catalog::{AssetCatalog, AssetId},
	components::{AudioSourceBus, AudioSourceSpatial},
	scene_audio::{MAX_SCENE_VOICES, SceneAudioOp, SceneAudioState, SceneAudioVoice},
	sequence::SequenceEvent,
};

use crate::assets::project_assets::{load_audio_clip, load_catalog};

use super::{
	CommittedAudioOnset, SceneAudioOwner, SceneAudioPresentation, VoiceObservation,
	mixer::{SceneMixer, VoiceAcoustics, VoiceId},
	winmm::{MixerOutput, WinmmError},
};
use onsets::{ColdOnsets, belongs_to};

mod onsets;

const OCCLUSION_INTERVAL: Duration = Duration::from_millis(100);
const OCCLUDED_GAIN: f32 = 0.45;
const OCCLUDED_CUTOFF_HZ: f32 = 900.0;

#[derive(Default)]
pub(super) struct WindowsSceneAudio {
	state: SceneAudioState,
	owner: Option<SceneAudioOwner>,
	mixer: SceneMixer,
	voices: Vec<Voice>,
	pending: Option<(SceneAudioOwner, Vec<CommittedAudioOnset>)>,
	cold_onsets: ColdOnsets,
	clips: BTreeMap<AssetId, Arc<AudioClip>>,
	output: Option<MixerOutput>,
	output_failed: bool,
	authored_music: bool,
	bypass_acoustics: bool,
}

impl WindowsSceneAudio {
	pub(super) fn synchronize(
		&mut self,
		next: Option<(SceneAudioOwner, &SceneData, &Path)>,
		presentation: SceneAudioPresentation,
		is_current: impl Fn(&SceneAudioOwner) -> bool,
		mut observe: impl FnMut(&SceneAudioVoice, Option<[f32; 3]>, bool) -> VoiceObservation,
	) {
		let next = next.filter(|(owner, _, _)| is_current(owner));
		let changes = self.state.sync(
			next.as_ref()
				.map(|(owner, scene, _)| (owner.clone(), *scene)),
		);
		if self.owner.as_ref() != next.as_ref().map(|(owner, _, _)| owner) {
			self.replace_owner(next.as_ref().map(|(owner, _, _)| owner.clone()));
		}
		let Some((owner, scene, root)) = next else {
			self.pending = None;
			return;
		};
		if self.output_failed {
			self.pending = None;
			return;
		}
		self.apply_entries(changes, root);
		self.prune_loops(scene, &owner);
		self.apply_pending(root, &owner, presentation.audible);
		// Scene-entry reads happen after resetting the output and outside the
		// editor lock. Reject samples for a scene that changed while collecting assets.
		if !is_current(&owner) {
			self.state = SceneAudioState::default();
			self.replace_owner(None);
			return;
		}
		let room = if self.bypass_acoustics {
			None
		} else {
			presentation
				.listener_position
				.and_then(|position| scene.environment.acoustics.as_ref()?.zone_at(position))
				.map(|zone| zone.room)
		};
		if let Err(error) = self.mixer.set_room(&owner, room) {
			engine_logger::warn!(target: "audio::scene", "Cannot update scene room acoustics: {error}");
		}
		self.mixer.set_mix(presentation.mix);
		self.mixer.set_paused(!presentation.audible);
		if let Some(output) = &mut self.output
			&& let Err(error) = output.set_paused(!presentation.audible)
		{
			self.disable_output(error);
			return;
		}
		if presentation.audible {
			self.update_voices(&owner, &mut observe);
			if !is_current(&owner) {
				self.state = SceneAudioState::default();
				self.replace_owner(None);
				return;
			}
			self.refill(Instant::now());
		}
	}

	pub(super) fn queue_onsets(
		&mut self,
		owner: SceneAudioOwner,
		onsets: Vec<CommittedAudioOnset>,
	) {
		if onsets.is_empty()
			|| self.output_failed
			|| self.owner.as_ref().is_some_and(|active| {
				active.run_id == owner.run_id && active.scene_generation > owner.scene_generation
			}) {
			return;
		}
		use engine_core::scene_audio::AudioOnsetCause;
		let mut pending = self.pending.take().filter(|(queued, _)| queued == &owner)
			.map(|(_, items)| items).unwrap_or_default();
		for onset in onsets {
			if matches!(onset.cause, AudioOnsetCause::StartLoop { .. } | AudioOnsetCause::StopLoop { .. }) {
				let stop = match &onset.cause {
					AudioOnsetCause::StopLoop { fade_out_ms, .. } => Some(*fade_out_ms),
					_ => None,
				};
				let key = &onset.voice.entity;
				pending.retain(|item| !(item.voice.looping && item.voice.entity == *key));
				if self.owner.as_ref() == Some(&owner) {
					self.cold_onsets.retain_loops(|spec| spec.entity != *key);
					self.release_loops(&owner, |spec| spec.entity == *key, stop.unwrap_or(0));
				}
				if stop.is_some() {
					continue;
				}
			}
			if pending.len() < MAX_SCENE_VOICES {
				pending.push(onset);
			}
		}
		self.pending = (!pending.is_empty()).then_some((owner, pending));
	}

	fn prune_loops(&mut self, scene: &SceneData, owner: &SceneAudioOwner) {
		let live = |spec: &SceneAudioVoice| scene.entities.iter().any(|entity| {
			entity.key == spec.entity && entity.audio_source.as_ref().is_some_and(|source| {
				source.enabled && source.id == spec.component && source.settings.stop_event.is_some()
					&& source.settings.clip.as_ref().is_some_and(|clip| clip.asset == spec.clip)
			})
		});
		if let Some((_, items)) = &mut self.pending {
			items.retain(|item| !item.voice.looping || live(&item.voice));
		}
		self.cold_onsets.retain_loops(live);
		self.release_loops(owner, |spec| !live(spec), 0);
	}

	fn release_loops(&mut self, owner: &SceneAudioOwner, matches: impl Fn(&SceneAudioVoice) -> bool, fade_ms: u16) {
		self.voices.retain(|voice| {
			if voice.fade_in_ms.is_none() || !matches(&voice.spec) {
				return true;
			}
			if let Playback::Mixed(id) = voice.playback {
				if fade_ms > 0 && self.mixer.fade_loop(owner, id, fade_ms, true).is_ok() {
					return true;
				}
				let _ = self.mixer.stop(owner, id);
			}
			false
		});
	}

	pub(super) fn settle_sequences(&mut self, events: &[SequenceEvent]) {
		for event in events {
			let instance = match event {
				SequenceEvent::Finished { instance, .. }
				| SequenceEvent::Skipped { instance, .. }
				| SequenceEvent::Cancelled { instance, .. } => instance,
				_ => continue,
			};
			if let Some(owner) = &self.owner {
				self.voices.retain(|voice| {
					if voice.sequence.as_ref() != Some(instance) {
						return true;
					}
					if let Playback::Mixed(id) = voice.playback {
						let _ = self.mixer.stop(owner, id);
					}
					false
				});
			}
			if let Some((_, pending)) = &mut self.pending {
				pending.retain(|onset| !belongs_to(onset, instance));
			}
			self.cold_onsets.settle_sequence(instance);
		}
	}

	pub(super) fn authored_music(&self) -> bool {
		self.authored_music
	}

	pub(super) fn refill_deadline(&self) -> Option<Instant> {
		self.output
			.as_ref()
			.and_then(MixerOutput::next_refill)
			.into_iter()
			.chain(self.cold_onsets.deadline())
			.min()
	}

	fn refill(&mut self, now: Instant) {
		if self.output_failed
			|| self.owner.is_none()
			|| self
				.output
				.as_ref()
				.and_then(MixerOutput::next_refill)
				.is_some_and(|deadline| now < deadline)
		{
			return;
		}
		if self.output.is_none() && self.mixer.has_pending_audio() {
			match MixerOutput::open() {
				Ok(output) => self.output = Some(output),
				Err(error) => {
					self.disable_output(error);
					return;
				}
			}
		}
		if let Some(output) = &mut self.output
			&& let Err(error) = output.pump(&mut self.mixer, now)
		{
			self.disable_output(error);
			return;
		}
		self.reap();
	}

	pub(super) fn set_acoustics_bypass(&mut self, bypass: bool) {
		self.bypass_acoustics = bypass;
	}

	fn replace_owner(&mut self, owner: Option<SceneAudioOwner>) {
		if let Some(output) = &mut self.output
			&& let Err(error) = output.reset()
		{
			self.disable_output(error);
		}
		if owner.is_none() {
			self.close_output();
		}
		self.mixer.replace_owner(owner.clone());
		self.owner = owner;
		self.clips.clear();
		self.voices.clear();
		self.cold_onsets.clear();
		self.authored_music = false;
	}

	fn apply_entries(&mut self, changes: Vec<SceneAudioOp>, root: &Path) {
		let mut catalog = None;
		for change in changes {
			let SceneAudioOp::Start { voice, .. } = change else {
				continue;
			};
			let music = voice.bus == AudioSourceBus::Music;
			let clip = self.load_entry_clip(root, &mut catalog, &voice.clip);
			if self.admit_clip(voice, None, clip) && music {
				self.authored_music = true;
			}
		}
	}

	fn load_entry_clip(
		&self,
		root: &Path,
		catalog: &mut Option<Result<AssetCatalog, String>>,
		clip: &AssetId,
	) -> Result<Arc<AudioClip>, String> {
		self.clips.get(clip).cloned().map_or_else(
			|| {
				let catalog = catalog
					.get_or_insert_with(|| load_catalog(root))
					.as_ref()
					.map_err(Clone::clone)?;
				let asset = catalog
					.by_id(clip)
					.ok_or("Audio Clip is absent from the asset catalog")?;
				load_audio_clip(root, asset).map(Arc::new)
			},
			Ok,
		)
	}

	fn admit_clip(
		&mut self,
		spec: SceneAudioVoice,
		cause: Option<engine_core::scene_audio::AudioOnsetCause>,
		clip: Result<Arc<AudioClip>, String>,
	) -> bool {
		if self.voices.len() == MAX_SCENE_VOICES {
			return false;
		}
		match clip {
			Ok(clip) => {
				if self.clips.len() < MAX_SCENE_VOICES {
					self.clips
						.entry(spec.clip.clone())
						.or_insert_with(|| Arc::clone(&clip));
				}
				use engine_core::scene_audio::AudioOnsetCause;
				let fade_in_ms = match &cause {
					Some(AudioOnsetCause::StartLoop { fade_in_ms, .. }) => Some(*fade_in_ms),
					Some(AudioOnsetCause::StopLoop { .. }) => return false,
					_ => None,
				};
				let (sequence, position, pitch_cents) = match cause {
					Some(AudioOnsetCause::Sequence { instance, .. }) => (Some(instance), None, 0),
					Some(AudioOnsetCause::ProjectEvent { position, .. } | AudioOnsetCause::StartLoop { position, .. }) => (None, Some(position), 0),
					Some(AudioOnsetCause::VariedProjectEvent { position, pitch_cents, .. } | AudioOnsetCause::Footstep { position, pitch_cents, .. }) => {
						(None, Some(position), pitch_cents)
					}
					_ => (None, None, 0),
				};
				self.voices.push(Voice {
					fade_in_ms,
					pitch_cents,
					position,
					spec,
					sequence,
					playback: Playback::Ready(clip),
					occlusion: Default::default(),
				});
				true
			}
			Err(error) => {
				engine_logger::warn!(target: "audio::scene", "Scene Audio Source {} cannot play: {error}", spec.entity.as_str());
				false
			}
		}
	}

	fn update_voices(
		&mut self,
		owner: &SceneAudioOwner,
		observe: &mut impl FnMut(&SceneAudioVoice, Option<[f32; 3]>, bool) -> VoiceObservation,
	) {
		let now = Instant::now();
		self.reap();
		self.voices.retain_mut(|voice| {
			let occlusion_enabled = !self.bypass_acoustics && voice.spec.occlusion
				&& voice.spec.bus == AudioSourceBus::Effects
				&& matches!(voice.spec.spatial, AudioSourceSpatial::Spatial { .. });
			let request = occlusion_enabled && voice.occlusion.should_check(now);
			let observed = observe(&voice.spec, voice.position, request);
			if request {
				voice.occlusion.observe(now, observed.obstructed);
			}
			let obstructed = occlusion_enabled && voice.occlusion.obstructed;
			let acoustics = VoiceAcoustics {
				stereo_gain: observed.stereo_gain,
				obstruction_gain: if obstructed { OCCLUDED_GAIN } else { 1.0 },
				low_pass_hz: obstructed.then_some(OCCLUDED_CUTOFF_HZ),
			};
			let result = match &voice.playback {
				Playback::Ready(clip) => self.mixer.start_pitched(owner, Arc::clone(clip), &voice.spec, acoustics, voice.pitch_cents).map(|id| {
					if let Some(ms) = voice.fade_in_ms.filter(|ms| *ms > 0) {
						let _ = self.mixer.fade_loop(owner, id, ms, false);
					}
					voice.playback = Playback::Mixed(id);
				}),
				Playback::Mixed(id) => self.mixer.update(owner, *id, acoustics),
			};
			if let Err(error) = result {
				if let Playback::Mixed(id) = voice.playback {
					let _ = self.mixer.stop(owner, id);
				}
				engine_logger::warn!(target: "audio::scene", "Scene Audio Source {} could not update: {error}", voice.spec.entity.as_str());
				return false;
			}
			true
		});
	}

	fn reap(&mut self) {
		self.voices.retain(|voice| match voice.playback {
			Playback::Ready(_) => true,
			Playback::Mixed(id) => self.mixer.is_playing(id),
		});
		self.mixer.reap_finished();
	}

	fn disable_output(&mut self, error: WinmmError) {
		engine_logger::warn!(target: "audio::scene", "Scene audio output stopped: {error}");
		self.close_output();
		self.output_failed = true;
		self.voices.clear();
		self.mixer.replace_owner(None);
		self.pending = None;
		self.cold_onsets.clear();
		self.authored_music = false;
	}

	fn close_output(&mut self) {
		if let Some(output) = self.output.take() {
			let stats = output.stats();
			engine_logger::debug!(target: "audio::scene", "Scene audio output closed: submitted_blocks={}, completed_blocks={}, underruns={}, peak_refill_ns={}", stats.submitted_blocks, stats.completed_blocks, stats.underruns, stats.peak_refill_ns);
			if let Err(error) = output.close() {
				engine_logger::warn!(target: "audio::scene", "Scene audio output could not close cleanly: {error}");
				self.output_failed = true;
			}
		}
	}
}

impl Drop for WindowsSceneAudio {
	fn drop(&mut self) {
		self.close_output();
	}
}

struct Voice {
	/// Present only for loops started by an event, including instant attack.
	fade_in_ms: Option<u16>,
	pitch_cents: i16,
	position: Option<[f32; 3]>,
	spec: SceneAudioVoice,
	sequence: Option<EntityKey>,
	playback: Playback,
	occlusion: OcclusionObservation,
}

enum Playback {
	Ready(Arc<AudioClip>),
	Mixed(VoiceId),
}

#[derive(Default)]
struct OcclusionObservation {
	last_check: Option<Instant>,
	obstructed: bool,
}

impl OcclusionObservation {
	fn should_check(&self, now: Instant) -> bool {
		self.last_check
			.is_none_or(|last| now.saturating_duration_since(last) >= OCCLUSION_INTERVAL)
	}

	fn observe(&mut self, now: Instant, obstructed: Option<bool>) {
		self.last_check = Some(now);
		if let Some(obstructed) = obstructed {
			self.obstructed = obstructed;
		}
	}
}

#[cfg(test)]
mod tests {
	use std::fs;

	use engine_core::{
		audio_clip::AudioClipRef,
		collider::ColliderInteraction,
		collision::CollisionWorld,
		components::{
			AcousticZone, AudioSourceComponent, AudioSourceSettings, ComponentId, RoomAcoustics,
			SceneAcoustics, SceneEnvironment,
		},
		project::RegionBounds,
		scene_audio::AudioOnsetCause,
		scene_data::{CURRENT_SCHEMA_VERSION, ColliderData, EntityData, TransformData},
		world::RuntimeWorld,
	};

	use super::*;
	use crate::assets::project_assets::prepare_audio_clip_import;

	struct TempProject(std::path::PathBuf);
	impl TempProject {
		fn create() -> Self {
			let root =
				std::env::temp_dir().join(format!("scene-audio-{}", AssetId::generate().as_str()));
			fs::create_dir(&root).unwrap();
			Self(root.canonicalize().unwrap())
		}

		fn import_clip(&self, destination: &str) -> AssetId {
			let source = Path::new(env!("CARGO_MANIFEST_DIR"))
				.join("../../projects/cinder-oath/assets/audio/blade-hit.wav")
				.canonicalize()
				.unwrap();
			prepare_audio_clip_import(&self.0, &source, destination)
				.unwrap()
				.publish()
				.unwrap()
				.id
		}
	}

	impl Drop for TempProject {
		fn drop(&mut self) {
			if self
				.0
				.canonicalize()
				.is_ok_and(|canonical| canonical == self.0)
			{
				let _ = fs::remove_dir_all(&self.0);
			}
		}
	}

	#[test]
	fn catalogued_scene_audio_obeys_wall_room_and_bypass() {
		let root = TempProject::create();
		let asset = root.import_clip("fixture.wav");
		let entity = |key| EntityData::new(EntityKey::new(key).unwrap(), key, "unused.glb");
		let source = |name, occlusion| {
			let mut emitter = entity(name);
			emitter.audio_source = Some(Box::new(AudioSourceComponent {
				id: ComponentId::new("audio").unwrap(),
				enabled: true,
				settings: AudioSourceSettings {
					clip: Some(AudioClipRef {
						asset: asset.clone(),
					}),
					r#loop: true,
					occlusion,
					spatial: AudioSourceSpatial::Spatial {
						near: 1.0,
						far: 10.0,
					},
					..AudioSourceSettings::default()
				},
			}));
			emitter
		};
		let mut wall = entity("wall").with_transform(TransformData {
			position: [3.0, 0.0, 0.0],
			..TransformData::default()
		});
		wall.collider = Some(ColliderData::Box {
			half_extents: [0.5, 2.0, 2.0],
			offset: [0.0; 3],
			interaction: ColliderInteraction::default(),
		});
		let document = SceneData {
			schema_version: CURRENT_SCHEMA_VERSION,
			entities: vec![source("dry", false), source("muffled", true), wall],
			bindings: Default::default(),
			camera: Default::default(),
			default_game_camera: None,
			lights: Default::default(),
			organization: Default::default(),
			navigation: None,
			environment: SceneEnvironment {
				acoustics: Some(SceneAcoustics {
					zones: vec![AcousticZone {
						id: EntityKey::new("room").unwrap(),
						bounds: RegionBounds {
							min: [7.0, -1.0, 1.0],
							max: [9.0, 1.0, 3.0],
						},
						priority: 0,
						room: RoomAcoustics {
							dry_gain: 1.0,
							wet_gain: 0.8,
							decay_seconds: 0.9,
							damping: 0.3,
						},
					}],
				}),
				..SceneEnvironment::default()
			},
		};
		let serialized = document.to_json().unwrap();
		assert_eq!(serialized.matches("\"occlusion\"").count(), 1);
		let world =
			RuntimeWorld::new(Arc::new(SceneData::from_json(&serialized).unwrap())).unwrap();
		let collisions = CollisionWorld::new(&world).unwrap();
		let owner = SceneAudioOwner {
			run_id: "fixture".into(),
			scene_generation: 0,
		};
		let mut audio = WindowsSceneAudio::default();
		let set_listener = |audio: &mut WindowsSceneAudio, position| {
			audio.synchronize(
				Some((owner.clone(), world.data(), &root.0)),
				SceneAudioPresentation {
					listener_position: Some(position),
					..Default::default()
				},
				|candidate| candidate == &owner,
				|_, _, _| unreachable!("This fixture renders the mixer directly"),
			);
			audio.mixer.set_paused(false);
		};
		set_listener(&mut audio, [8.0, 0.0, 0.0]);
		assert_eq!(audio.clips.len(), 1);
		let mut requested = Vec::new();
		audio.update_voices(&owner, &mut |voice, _, check_occlusion| {
			if check_occlusion {
				requested.push(voice.entity.clone());
			}
			VoiceObservation {
				stereo_gain: if voice.occlusion {
					[0.0, 1.0]
				} else {
					[1.0, 0.0]
				},
				obstructed: check_occlusion
					.then(|| {
						collisions.audio_occluded(&world, &voice.entity, [None; 2], [8.0, 0.0, 0.0])
					})
					.flatten(),
			}
		});
		assert_eq!(requested, [EntityKey::new("muffled").unwrap()]);
		let mut block = [0; super::super::mixer::BLOCK_SAMPLES];
		let mut peak = [0; 2];
		for _ in 0..24 {
			let report = audio.mixer.render(&mut block);
			assert_eq!(report.active_voices, 2);
			assert!(!report.room_tail);
			for frame in block.chunks_exact(2) {
				for channel in 0..2 {
					peak[channel] = peak[channel].max(frame[channel].unsigned_abs());
				}
			}
		}
		assert!(
			peak[0] > 0 && peak[1] > 0 && u32::from(peak[1]) * 2 < u32::from(peak[0]),
			"{peak:?}"
		);
		set_listener(&mut audio, [8.0, 0.0, 2.0]);
		for _ in 0..8 {
			audio.mixer.render(&mut block);
		}
		assert!(audio.mixer.render(&mut block).room_tail);
		audio.set_acoustics_bypass(true);
		set_listener(&mut audio, [8.0, 0.0, 2.0]);
		audio.update_voices(&owner, &mut |voice, _, check_occlusion| {
			assert!(!check_occlusion);
			VoiceObservation {
				stereo_gain: if voice.occlusion {
					[0.0, 1.0]
				} else {
					[1.0, 0.0]
				},
				obstructed: None,
			}
		});
		for _ in 0..8 {
			audio.mixer.render(&mut block);
		}
		assert!(!audio.mixer.render(&mut block).room_tail);
		assert!(block.chunks_exact(2).all(|frame| frame[0] == frame[1]));
		audio.replace_owner(None);
		audio.mixer.render(&mut block);
		assert_eq!(block, [0; super::super::mixer::BLOCK_SAMPLES]);
	}

	#[test]
	fn cold_event_results_admit_only_current_uncancelled_onsets() {
		let root = TempProject::create();
		let cue = root.import_clip("first.wav");
		let next_cue = root.import_clip("second.wav");
		let owner = SceneAudioOwner {
			run_id: "cold-fixture".into(),
			scene_generation: 0,
		};
		let following = SceneAudioOwner {
			scene_generation: 1,
			..owner.clone()
		};
		let instance = |id| EntityKey::new(id).unwrap();
		let onset = |clip: &AssetId, sequence| CommittedAudioOnset {
			voice: SceneAudioVoice {
				entity: instance("speaker"),
				component: ComponentId::new("audio").unwrap(),
				clip: clip.clone(),
				gain: 0.0,
				looping: false,
				occlusion: false,
				bus: AudioSourceBus::Effects,
				spatial: AudioSourceSpatial::TwoD,
			},
			tick: 1,
			cause: AudioOnsetCause::Sequence {
				instance: instance(sequence),
				cue: 0,
			},
			replaces_cue: None,
		};
		let mut audio = WindowsSceneAudio::default();
		audio.replace_owner(Some(owner.clone()));
		audio.queue_onsets(owner.clone(), vec![onset(&cue, "old-scene")]);
		audio.apply_pending(&root.0, &owner, true);
		assert!(audio.voices.is_empty());
		assert!(audio.refill_deadline().is_some());
		audio.replace_owner(Some(following.clone()));
		audio.queue_onsets(
			following.clone(),
			vec![onset(&next_cue, "current"), onset(&cue, "cancelled")],
		);
		audio.apply_pending(&root.0, &following, true);
		audio.settle_sequences(&[SequenceEvent::Cancelled {
			instance: instance("cancelled"),
			tick: 2,
		}]);
		let deadline = Instant::now() + Duration::from_secs(5);
		while audio.voices.is_empty() && Instant::now() < deadline {
			std::thread::sleep(Duration::from_millis(1));
			audio.apply_pending(&root.0, &following, true);
		}
		assert_eq!(audio.voices.len(), 1);
		assert_eq!(audio.voices[0].sequence, Some(instance("current")));
		assert_eq!(audio.voices[0].spec.clip, next_cue);
		assert!(audio.refill_deadline().is_none());
		let mut event = onset(&next_cue, "unused");
		event.cause = AudioOnsetCause::ProjectEvent {
			name: "impact".into(),
			position: [2., 3., 4.],
			occurrence: 0,
		};
		audio.queue_onsets(following.clone(), vec![event]);
		audio.apply_pending(&root.0, &following, true);
		assert_eq!(audio.voices[1].position, Some([2., 3., 4.]));
		assert_eq!(audio.voices[1].sequence, None);
		assert_eq!(audio.voices[1].pitch_cents, 0);
		let mut varied = onset(&next_cue, "unused");
		varied.cause = AudioOnsetCause::VariedProjectEvent {
			name: "impact".into(),
			position: [5., 6., 7.],
			occurrence: 1,
			pitch_cents: -95,
		};
		audio.queue_onsets(following.clone(), vec![varied]);
		audio.apply_pending(&root.0, &following, true);
		assert_eq!(audio.voices[2].position, Some([5., 6., 7.]));
		assert_eq!(audio.voices[2].pitch_cents, -95);

		let mut start = onset(&next_cue, "unused");
		start.voice.looping = true;
		start.cause = AudioOnsetCause::StartLoop { name: "wind".into(), position: [1., 2., 3.], fade_in_ms: 100 };
		let mut stop = start.clone();
		stop.cause = AudioOnsetCause::StopLoop {name: "calm".into(), fade_out_ms: 0};
		audio.queue_onsets(following.clone(), vec![start.clone(), stop.clone()]);
		assert!(audio.pending.is_none());
		let mut cold = start.clone();
		cold.voice.clip = cue;
		audio.queue_onsets(following.clone(), vec![cold]);
		audio.apply_pending(&root.0, &following, true);
		audio.queue_onsets(following.clone(), vec![stop.clone()]);
		audio.queue_onsets(following.clone(), vec![start.clone(), start]);
		audio.apply_pending(&root.0, &following, true);
		assert_eq!(audio.voices.len(), 4);
		assert_eq!(audio.voices[3].fade_in_ms, Some(100));
		audio.update_voices(&following, &mut |_, _, _| VoiceObservation { stereo_gain: [1.; 2], obstructed: None });
		audio.queue_onsets(following.clone(), vec![stop]);
		assert_eq!(audio.voices.len(), 3);
		assert!(audio.voices.iter().all(|voice| !voice.spec.looping));
	}

	#[test]
	#[ignore = "requires a Windows sound device and emits only silent PCM"]
	fn cold_maximum_clip_is_admitted_during_continuous_device_playback() {
		use engine_core::audio_clip::{MAX_AUDIO_CLIP_PCM_BYTES, MAX_AUDIO_CLIP_WAV_BYTES};

		let root = TempProject::create();
		let loop_id = root.import_clip("loop.wav");
		let external = root.0.join("maximum-source.wav");
		let header = include_bytes!("../../../../projects/cinder-oath/assets/audio/blade-hit.wav");
		let mut wave = vec![0; MAX_AUDIO_CLIP_WAV_BYTES];
		wave[..44].copy_from_slice(&header[..44]);
		wave[4..8].copy_from_slice(&((MAX_AUDIO_CLIP_WAV_BYTES - 8) as u32).to_le_bytes());
		wave[40..44].copy_from_slice(&(MAX_AUDIO_CLIP_PCM_BYTES as u32).to_le_bytes());
		fs::write(&external, wave).unwrap();
		let cold_id = prepare_audio_clip_import(&root.0, &external, "maximum.wav")
			.unwrap()
			.publish()
			.unwrap()
			.id;
		let owner = SceneAudioOwner {
			run_id: "cold-device-fixture".into(),
			scene_generation: 0,
		};
		let mut audio = WindowsSceneAudio::default();
		audio.replace_owner(Some(owner.clone()));
		let warm = audio.load_entry_clip(&root.0, &mut None, &loop_id).unwrap();
		for index in 0..MAX_SCENE_VOICES - 1 {
			audio.admit_clip(
				SceneAudioVoice {
					entity: EntityKey::new(format!("emitter-{index}")).unwrap(),
					component: ComponentId::new("audio").unwrap(),
					clip: loop_id.clone(),
					gain: 0.0,
					looping: true,
					occlusion: false,
					bus: AudioSourceBus::Effects,
					spatial: AudioSourceSpatial::TwoD,
				},
				None,
				Ok(Arc::clone(&warm)),
			);
		}
		let mut observe = |_: &SceneAudioVoice, _, _| VoiceObservation::default();
		audio.update_voices(&owner, &mut observe);
		audio.refill(Instant::now());
		audio.queue_onsets(
			owner.clone(),
			vec![CommittedAudioOnset {
				voice: SceneAudioVoice {
					entity: EntityKey::new("cold-emitter").unwrap(),
					component: ComponentId::new("audio").unwrap(),
					clip: cold_id.clone(),
					gain: 0.0,
					looping: false,
					occlusion: false,
					bus: AudioSourceBus::Effects,
					spatial: AudioSourceSpatial::TwoD,
				},
				tick: 1,
				cause: AudioOnsetCause::Sequence {
					instance: EntityKey::new("cold-event").unwrap(),
					cue: 0,
				},
				replaces_cue: None,
			}],
		);
		let started = Instant::now();
		let deadline = started + Duration::from_secs(8);
		let mut admission = None;
		while audio.output.as_ref().unwrap().stats().completed_blocks < 128
			&& Instant::now() < deadline
		{
			audio.apply_pending(&root.0, &owner, true);
			audio.update_voices(&owner, &mut observe);
			if admission.is_none() && audio.clips.contains_key(&cold_id) {
				admission = Some(started.elapsed());
				assert_eq!(audio.voices.len(), MAX_SCENE_VOICES);
			}
			audio.refill(Instant::now());
			std::thread::sleep(Duration::from_millis(2));
		}
		let stats = audio.output.as_ref().unwrap().stats();
		assert!(stats.completed_blocks >= 128, "{stats:?}");
		assert_eq!(stats.underruns, 0, "{stats:?}");
		println!(
			"Cold maximum-length Audio Clip admitted in {:?} while output recycled: {stats:?}",
			admission.unwrap()
		);
		audio.replace_owner(None);
		assert!(audio.output.is_none());
		assert!(!audio.mixer.has_pending_audio());
	}

	#[test]
	fn audio_observations_retain_the_last_result_and_wait_for_the_next_interval() {
		let time = Instant::now();
		let mut observation = OcclusionObservation::default();
		assert!(observation.should_check(time));
		observation.observe(time, Some(true));
		assert!(!observation.should_check(time + Duration::from_millis(99)));
		let next = time + OCCLUSION_INTERVAL;
		assert!(observation.should_check(next));
		observation.observe(next, None);
		assert!(observation.obstructed);
		assert!(!observation.should_check(next));
		observation.observe(next + OCCLUSION_INTERVAL, Some(false));
		assert!(!observation.obstructed);
	}
}
