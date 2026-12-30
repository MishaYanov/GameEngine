//! Bounded cold-clip admission while the native output queue stays serviced.

use std::{
	path::Path,
	sync::Arc,
	time::{Duration, Instant},
};

use bridge::audio_clip::AudioClip;
use engine_core::{EntityKey, scene_audio::AudioOnsetCause};

use super::{CommittedAudioOnset, SceneAudioOwner, WindowsSceneAudio};
use crate::scene_audio::clip_loader::{ClipBatch, ClipLoader};

const LOAD_POLL_INTERVAL: Duration = Duration::from_millis(8);
type LoadedOnset = (CommittedAudioOnset, Result<Arc<AudioClip>, String>);

#[derive(Default)]
pub(super) struct ColdOnsets {
	loader: Option<ClipLoader>,
	loading: bool,
	unavailable: bool,
	onsets: Vec<CommittedAudioOnset>,
	next_poll: Option<Instant>,
}

impl ColdOnsets {
	pub(super) fn clear(&mut self) {
		self.onsets.clear();
		self.next_poll = None;
	}

	pub(super) fn settle_sequence(&mut self, instance: &EntityKey) {
		self.onsets.retain(|onset| !belongs_to(onset, instance));
	}

	pub(super) fn retain_loops(&mut self, keep: impl Fn(&super::SceneAudioVoice) -> bool) {
		self.onsets
			.retain(|item| !item.voice.looping || keep(&item.voice));
	}

	pub(super) fn deadline(&self) -> Option<Instant> {
		self.next_poll
	}

	fn collect(&mut self, owner: &SceneAudioOwner) -> Vec<LoadedOnset> {
		let Some(loader) = self.loader.as_ref().filter(|_| self.loading) else {
			return Vec::new();
		};
		let batch = match loader.poll() {
			Ok(Some(batch)) => batch,
			Ok(None) => return Vec::new(),
			Err(error) => {
				self.disable(error);
				return Vec::new();
			}
		};
		self.loading = false;
		if &batch.owner != owner {
			return Vec::new();
		}
		let mut ready = Vec::new();
		for onset in std::mem::take(&mut self.onsets) {
			if let Some((_, clip)) = batch.clips.iter().find(|(id, _)| *id == onset.voice.clip) {
				ready.push((onset, clip.clone()));
			} else {
				self.onsets.push(onset);
			}
		}
		ready
	}

	fn schedule(&mut self, owner: &SceneAudioOwner, root: &Path) {
		if self.onsets.is_empty() || self.unavailable {
			self.next_poll = None;
			return;
		}
		if !self.loading {
			if self.loader.is_none() {
				match ClipLoader::spawn() {
					Ok(loader) => self.loader = Some(loader),
					Err(error) => {
						self.disable(error);
						return;
					}
				}
			}
			let Some(batch) = ClipBatch::new(
				owner.clone(),
				root.to_owned(),
				self.onsets
					.iter()
					.map(|onset| onset.voice.clip.clone())
					.collect(),
			) else {
				return;
			};
			if let Err(error) = self
				.loader
				.as_ref()
				.expect("started audio clip worker")
				.submit(batch)
			{
				self.disable(error);
				return;
			}
			self.loading = true;
		}
		self.next_poll = Some(Instant::now() + LOAD_POLL_INTERVAL);
	}

	fn disable(&mut self, error: impl std::fmt::Display) {
		engine_logger::warn!(target: "audio::scene", "Cannot load cold audio event clips: {error}");
		self.unavailable = true;
		self.loading = false;
		self.loader = None;
		self.clear();
	}
}

impl WindowsSceneAudio {
	pub(super) fn apply_pending(&mut self, root: &Path, owner: &SceneAudioOwner, audible: bool) {
		let ready = self.cold_onsets.collect(owner);
		if !ready.is_empty() || self.pending.is_some() {
			self.reap();
		}
		for (onset, clip) in ready {
			self.admit_clip(onset.voice, Some(onset.cause), clip);
		}
		if let Some((queued_owner, pending)) = self.pending.take()
			&& &queued_owner == owner
			&& audible
		{
			let admitted = self.voices.len() + self.cold_onsets.onsets.len();
			for onset in pending
				.into_iter()
				.take(super::MAX_SCENE_VOICES.saturating_sub(admitted))
			{
				if let Some(clip) = self.clips.get(&onset.voice.clip).cloned() {
					self.admit_clip(onset.voice, Some(onset.cause), Ok(clip));
				} else if !self.cold_onsets.unavailable {
					self.cold_onsets.onsets.push(onset);
				}
			}
		}
		self.cold_onsets.schedule(owner, root);
	}
}

pub(super) fn belongs_to(onset: &CommittedAudioOnset, instance: &EntityKey) -> bool {
	matches!(&onset.cause, AudioOnsetCause::Sequence { instance: owner, .. } if owner == instance)
}
