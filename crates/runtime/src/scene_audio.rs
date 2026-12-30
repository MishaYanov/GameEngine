//! Host-owned playback for committed Audio Sources.

use std::{path::Path, time::Instant};

use engine_core::{SceneData, scene_audio::SceneAudioVoice};

pub use engine_core::scene_audio::{CommittedAudioOnset, SceneAudioOwner};
pub use spatial::{scene_stereo_gains, scene_stereo_gains_at};
#[cfg(windows)]
pub use winmm::{WaveOutput, WinmmError, scaled_pcm};

#[cfg(windows)]
mod clip_loader;
#[cfg(any(windows, test))]
mod mixer;
#[cfg(windows)]
mod native;
mod spatial;
#[cfg(windows)]
mod winmm;

#[derive(Debug, Clone, Copy)]
pub struct SceneAudioMix {
	pub master_percent: u8,
	pub effects_percent: u8,
	pub music_percent: u8,
}

impl Default for SceneAudioMix {
	fn default() -> Self {
		Self {
			master_percent: 100,
			effects_percent: 100,
			music_percent: 100,
		}
	}
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SceneAudioPresentation {
	pub audible: bool,
	pub mix: SceneAudioMix,
	pub listener_position: Option<[f32; 3]>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct VoiceObservation {
	pub stereo_gain: [f32; 2],
	/// An unavailable query keeps the voice's previous obstruction state.
	pub obstructed: Option<bool>,
}

#[derive(Default)]
pub struct NativeSceneAudio {
	#[cfg(windows)]
	windows: native::WindowsSceneAudio,
}

impl NativeSceneAudio {
	pub fn synchronize(
		&mut self,
		next: Option<(SceneAudioOwner, &SceneData, &Path)>,
		presentation: SceneAudioPresentation,
		is_current: impl Fn(&SceneAudioOwner) -> bool,
		mut observe: impl FnMut(&SceneAudioVoice, bool) -> VoiceObservation,
	) {
		self.synchronize_at(next, presentation, is_current, |voice, _, check| {
			observe(voice, check)
		});
	}

	/// The optional world position is fixed at the originating event for the life of the voice.
	pub fn synchronize_at(
		&mut self,
		next: Option<(SceneAudioOwner, &SceneData, &Path)>,
		presentation: SceneAudioPresentation,
		is_current: impl Fn(&SceneAudioOwner) -> bool,
		observe: impl FnMut(&SceneAudioVoice, Option<[f32; 3]>, bool) -> VoiceObservation,
	) {
		#[cfg(windows)]
		self.windows
			.synchronize(next, presentation, is_current, observe);
		#[cfg(not(windows))]
		let _ = (next, presentation, is_current, observe);
	}

	pub fn queue_onsets(&mut self, owner: SceneAudioOwner, onsets: Vec<CommittedAudioOnset>) {
		#[cfg(windows)]
		self.windows.queue_onsets(owner, onsets);
		#[cfg(not(windows))]
		let _ = (owner, onsets);
	}

	pub fn settle_sequences(&mut self, events: &[engine_core::sequence::SequenceEvent]) {
		#[cfg(windows)]
		self.windows.settle_sequences(events);
		#[cfg(not(windows))]
		let _ = events;
	}

	pub fn authored_music(&self) -> bool {
		#[cfg(windows)]
		return self.windows.authored_music();
		#[cfg(not(windows))]
		false
	}

	/// Wake audio independently of animation and rendering when the queue needs service.
	pub fn refill_deadline(&self) -> Option<Instant> {
		#[cfg(windows)]
		return self.windows.refill_deadline();
		#[cfg(not(windows))]
		None
	}

	pub fn set_acoustics_bypass(&mut self, bypass: bool) {
		#[cfg(windows)]
		self.windows.set_acoustics_bypass(bypass);
		#[cfg(not(windows))]
		let _ = bypass;
	}
}
