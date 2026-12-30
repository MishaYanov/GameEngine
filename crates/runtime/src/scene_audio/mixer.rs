//! Fixed-block stereo mixing for the runtime Audio Source path.

use std::{fmt, sync::Arc};

use bridge::audio_clip::AudioClip;
use engine_core::{
	audio_clip::AUDIO_CLIP_SAMPLE_RATE_HZ,
	components::{AudioSourceBus, AudioSourceSpatial, RoomAcoustics},
	scene_audio::{MAX_SCENE_VOICES, SceneAudioOwner, SceneAudioVoice},
};

use super::SceneAudioMix;

pub(crate) const BLOCK_FRAMES: usize = 256;
pub(crate) const BLOCK_SAMPLES: usize = BLOCK_FRAMES * 2;
const SAMPLE_RATE: f32 = AUDIO_CLIP_SAMPLE_RATE_HZ as f32;
const RAMP_FRAMES: u16 = (AUDIO_CLIP_SAMPLE_RATE_HZ / 20) as u16;
const PCM_AMPLITUDE: f32 = 32768.0;
const FRAME_UNIT: u32 = 1 << 16;
const ROOM_DELAYS: [usize; 4] = [379, 601, 503, 691];
const NO_ROOM: RoomAcoustics = RoomAcoustics {
	dry_gain: 1.0,
	wet_gain: 0.0,
	decay_seconds: 0.1,
	damping: 0.0,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct VoiceId(u64);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct VoiceAcoustics {
	/// Equal-power distance and stereo gains from the existing listener projection.
	pub stereo_gain: [f32; 2],
	pub obstruction_gain: f32,
	/// A first-order filter in Hz. Omission passes the mono signal through directly.
	pub low_pass_hz: Option<f32>,
}

impl Default for VoiceAcoustics {
	fn default() -> Self {
		Self {
			stereo_gain: [1.0; 2],
			obstruction_gain: 1.0,
			low_pass_hz: None,
		}
	}
}

impl VoiceAcoustics {
	fn validate(self) -> Result<(), MixerError> {
		if !self
			.stereo_gain
			.into_iter()
			.chain([self.obstruction_gain])
			.all(unit)
			|| self
				.low_pass_hz
				.is_some_and(|hz| !(20.0..=SAMPLE_RATE / 2.0).contains(&hz))
		{
			return Err(MixerError::Acoustics);
		}
		Ok(())
	}
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum MixerError {
	StaleOwner,
	UnknownVoice,
	VoiceLimit,
	VoiceIdsExhausted,
	EmptyClip,
	Acoustics,
	Room,
}

impl fmt::Display for MixerError {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		formatter.write_str(match self {
			Self::StaleOwner => "Audio update belongs to a different scene session",
			Self::UnknownVoice => "The Audio Source voice is no longer active",
			Self::VoiceLimit => "Scene audio supports up to 16 simultaneous voices",
			Self::VoiceIdsExhausted => "Scene audio has exhausted its voice identities",
			Self::EmptyClip => "An Audio Source needs a clip with at least one PCM frame",
			Self::Acoustics => {
				"Voice requires finite unit gains and a low-pass cutoff from 20 to 8000 Hz"
			}
			Self::Room => {
				"A room requires finite unit gains and damping and a decay time from 0.1 to 8 seconds"
			}
		})
	}
}

impl std::error::Error for MixerError {}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct MixReport {
	pub active_voices: usize,
	pub finished_voices: usize,
	pub clipped_samples: usize,
	pub room_tail: bool,
}

pub(crate) struct SceneMixer {
	owner: Option<SceneAudioOwner>,
	voices: [Option<Voice>; MAX_SCENE_VOICES],
	next_id: u64,
	room: RoomResponse,
	mix: SceneAudioMix,
	paused: bool,
}

impl SceneMixer {
	/// A new scene owner starts with clean delay lines and no voice cursors.
	pub(crate) fn replace_owner(&mut self, owner: Option<SceneAudioOwner>) {
		if self.owner != owner {
			self.voices.fill_with(|| None);
			self.room = RoomResponse::default();
			self.owner = owner;
		}
	}

	#[cfg(test)]
	pub(crate) fn start(
		&mut self,
		owner: &SceneAudioOwner,
		clip: Arc<AudioClip>,
		spec: &SceneAudioVoice,
		acoustics: VoiceAcoustics,
	) -> Result<VoiceId, MixerError> {
		self.start_pitched(owner, clip, spec, acoustics, 0)
	}

	/// Starts immediately at the supplied mix and panning. Later changes ramp.
	pub(crate) fn start_pitched(
		&mut self,
		owner: &SceneAudioOwner,
		clip: Arc<AudioClip>,
		spec: &SceneAudioVoice,
		acoustics: VoiceAcoustics,
		pitch_cents: i16,
	) -> Result<VoiceId, MixerError> {
		self.check_owner(owner)?;
		acoustics.validate()?;
		if !unit(spec.gain) {
			return Err(MixerError::Acoustics);
		}
		if clip.pcm_bytes().is_empty() {
			return Err(MixerError::EmptyClip);
		}
		let index = self
			.voices
			.iter()
			.position(|voice| voice.as_ref().is_none_or(Voice::finished))
			.ok_or(MixerError::VoiceLimit)?;
		let id = VoiceId(self.next_id);
		self.next_id = self
			.next_id
			.checked_add(1)
			.ok_or(MixerError::VoiceIdsExhausted)?;
		self.voices[index] = Some(Voice::new(id, clip, spec, acoustics, self.mix, pitch_cents));
		Ok(id)
	}

	pub(crate) fn update(
		&mut self,
		owner: &SceneAudioOwner,
		id: VoiceId,
		acoustics: VoiceAcoustics,
	) -> Result<(), MixerError> {
		self.check_owner(owner)?;
		acoustics.validate()?;
		let voice = self
			.voices
			.iter_mut()
			.flatten()
			.find(|voice| voice.id == id && !voice.finished())
			.ok_or(MixerError::UnknownVoice)?;
		voice.acoustics = acoustics;
		voice.apply_mix(self.mix);
		Ok(())
	}

	/// Explicit cancellation releases the voice and clip on the control path.
	pub(crate) fn stop(&mut self, owner: &SceneAudioOwner, id: VoiceId) -> Result<(), MixerError> {
		self.check_owner(owner)?;
		let slot = self
			.voices
			.iter_mut()
			.find(|slot| slot.as_ref().is_some_and(|voice| voice.id == id))
			.ok_or(MixerError::UnknownVoice)?;
		*slot = None;
		Ok(())
	}

	/// Loop gain has a separate envelope so changes in listener or bus gain
	/// cannot restart a fade or keep a released voice alive.
	pub(crate) fn fade_loop(
		&mut self,
		owner: &SceneAudioOwner,
		id: VoiceId,
		duration_ms: u16,
		release: bool,
	) -> Result<(), MixerError> {
		self.check_owner(owner)?;
		let voice = self
			.voices
			.iter_mut()
			.flatten()
			.find(|v| v.id == id && v.looping && !v.finished())
			.ok_or(MixerError::UnknownVoice)?;
		let frames = AUDIO_CLIP_SAMPLE_RATE_HZ * u32::from(duration_ms) / 1000;
		if release {
			voice.envelope.retarget_frames([0.], frames);
		} else {
			voice.envelope = Ramp::new([0.]);
			voice.envelope.retarget_frames([1.], frames);
		}
		Ok(())
	}

	pub(crate) fn set_mix(&mut self, mix: SceneAudioMix) {
		if self.mix.master_percent == mix.master_percent
			&& self.mix.music_percent == mix.music_percent
			&& self.mix.effects_percent == mix.effects_percent
		{
			return;
		}
		self.mix = mix;
		for voice in self.voices.iter_mut().flatten() {
			voice.apply_mix(mix);
		}
	}

	pub(crate) fn set_room(
		&mut self,
		owner: &SceneAudioOwner,
		room: Option<RoomAcoustics>,
	) -> Result<(), MixerError> {
		self.check_owner(owner)?;
		let room = room.unwrap_or(NO_ROOM);
		room.validate().map_err(|_| MixerError::Room)?;
		self.room.set_room(room);
		Ok(())
	}

	/// Pause audio time, preserving clip cursors, ramps, and room delays.
	pub(crate) fn set_paused(&mut self, paused: bool) {
		self.paused = paused;
	}

	pub(crate) fn reap_finished(&mut self) {
		for slot in &mut self.voices {
			if slot.as_ref().is_some_and(Voice::finished) {
				*slot = None;
			}
		}
	}

	pub(crate) fn is_playing(&self, id: VoiceId) -> bool {
		self.voices
			.iter()
			.flatten()
			.any(|voice| voice.id == id && !voice.finished())
	}

	pub(crate) fn has_pending_audio(&self) -> bool {
		!self.paused
			&& (self.room.tail_frames > 0
				|| self.voices.iter().flatten().any(|voice| !voice.finished()))
	}

	/// Overwrite one stereo block. Voices reaching their end remain in their
	/// slots until the control path reaps or reuses them.
	pub(crate) fn render(&mut self, output: &mut [i16; BLOCK_SAMPLES]) -> MixReport {
		if self.paused {
			output.fill(0);
			return MixReport::default();
		}
		let mut direct = [[0.0; 2]; BLOCK_FRAMES];
		let mut spatial = [[0.0; 2]; BLOCK_FRAMES];
		let mut report = MixReport::default();
		for voice in self
			.voices
			.iter_mut()
			.flatten()
			.filter(|voice| !voice.finished())
		{
			if voice.room_eligible {
				voice.render(&mut spatial);
			} else {
				voice.render(&mut direct);
			}
			if voice.finished() {
				report.finished_voices += 1;
			} else {
				report.active_voices += 1;
			}
		}
		for ((out, direct), spatial) in output.chunks_exact_mut(2).zip(direct).zip(spatial) {
			let spatial = self.room.process(spatial);
			for (index, channel) in out.iter_mut().enumerate() {
				let sample = (direct[index] + spatial[index]) * PCM_AMPLITUDE;
				if !(f32::from(i16::MIN)..=f32::from(i16::MAX)).contains(&sample) {
					report.clipped_samples += 1;
				}
				*channel = sample.round() as i16;
			}
		}
		report.room_tail = self.room.tail_frames > 0;
		report
	}

	fn check_owner(&self, owner: &SceneAudioOwner) -> Result<(), MixerError> {
		if self.owner.as_ref() == Some(owner) {
			Ok(())
		} else {
			Err(MixerError::StaleOwner)
		}
	}
}

impl Default for SceneMixer {
	fn default() -> Self {
		Self {
			owner: None,
			voices: std::array::from_fn(|_| None),
			next_id: 0,
			room: RoomResponse::default(),
			mix: SceneAudioMix::default(),
			paused: false,
		}
	}
}

struct Voice {
	id: VoiceId,
	clip: Arc<AudioClip>,
	cursor: usize,
	frame_step: u32,
	fraction: u32,
	bus: AudioSourceBus,
	gain: f32,
	acoustics: VoiceAcoustics,
	room_eligible: bool,
	looping: bool,
	gain_filter: Ramp<3>,
	envelope: Ramp<1>,
	previous_filtered: f32,
}

impl Voice {
	fn new(
		id: VoiceId,
		clip: Arc<AudioClip>,
		spec: &SceneAudioVoice,
		acoustics: VoiceAcoustics,
		mix: SceneAudioMix,
		pitch_cents: i16,
	) -> Self {
		let room_eligible = spec.bus == AudioSourceBus::Effects
			&& matches!(spec.spatial, AudioSourceSpatial::Spatial { .. });
		Self {
			id,
			clip,
			cursor: 0,
			frame_step: if pitch_cents == 0 || spec.looping {
				FRAME_UNIT
			} else {
				(f64::from(FRAME_UNIT)
					* 2_f64.powf(f64::from(pitch_cents.clamp(-200, 200)) / 1200.))
				.round() as u32
			},
			fraction: 0,
			bus: spec.bus,
			gain: spec.gain,
			acoustics,
			room_eligible,
			looping: spec.looping,
			envelope: Ramp::new([1.]),
			gain_filter: Ramp::new(Self::coefficients(
				spec.bus,
				spec.gain,
				room_eligible,
				acoustics,
				mix,
			)),
			previous_filtered: 0.0,
		}
	}

	fn finished(&self) -> bool {
		self.cursor == self.clip.pcm_bytes().len()
			|| self.envelope.remaining == 0 && self.envelope.target == [0.]
	}

	fn apply_mix(&mut self, mix: SceneAudioMix) {
		self.gain_filter.retarget(Self::coefficients(
			self.bus,
			self.gain,
			self.room_eligible,
			self.acoustics,
			mix,
		));
	}

	fn render(&mut self, output: &mut [[f32; 2]; BLOCK_FRAMES]) {
		let clip = self.clip.pcm_bytes();
		let mut mix = |out: &mut [f32; 2], sample: f32| {
			let [left, right, alpha] = self.gain_filter.next();
			let filtered = self.previous_filtered * (1.0 - alpha) + sample * alpha;
			self.previous_filtered = normal_or_zero(filtered);
			let [gain] = self.envelope.next();
			out[0] += filtered * gain * left;
			out[1] += filtered * gain * right;
		};
		if self.frame_step != FRAME_UNIT {
			// One-shots interpolate adjacent mono frames. Carry the fractional
			// position across blocks and hold the final sample to the clip end.
			let read = |i: usize| f32::from(i16::from_le_bytes([clip[i], clip[i + 1]]));
			for out in output {
				let a = read(self.cursor);
				let b = read((self.cursor + 2).min(clip.len() - 2));
				let t = self.fraction as f32 / FRAME_UNIT as f32;
				mix(out, (a + (b - a) * t) / PCM_AMPLITUDE);
				self.fraction += self.frame_step;
				self.cursor += (self.fraction / FRAME_UNIT) as usize * 2;
				self.fraction %= FRAME_UNIT;
				if self.cursor >= clip.len() {
					self.cursor = clip.len();
					break;
				}
			}
			return;
		}
		let mut remaining = output.as_mut_slice();
		while !remaining.is_empty() {
			let count = remaining.len().min((clip.len() - self.cursor) / 2);
			let end = self.cursor + count * 2;
			let (destination, tail) = remaining.split_at_mut(count);
			for (out, bytes) in destination
				.iter_mut()
				.zip(clip[self.cursor..end].chunks_exact(2))
			{
				let sample = f32::from(i16::from_le_bytes([bytes[0], bytes[1]])) / PCM_AMPLITUDE;
				mix(out, sample);
			}
			self.cursor = end;
			if end == clip.len() {
				if !self.looping {
					break;
				}
				self.cursor = 0;
			}
			remaining = tail;
		}
	}

	fn coefficients(
		bus: AudioSourceBus,
		gain: f32,
		room_eligible: bool,
		acoustics: VoiceAcoustics,
		mix: SceneAudioMix,
	) -> [f32; 3] {
		let bus_percent = match bus {
			AudioSourceBus::Effects => mix.effects_percent,
			AudioSourceBus::Music => mix.music_percent,
		};
		let scale = gain * f32::from(mix.master_percent.min(100)) * f32::from(bus_percent.min(100))
			/ 10_000.0;
		let obstruction = if room_eligible {
			acoustics.obstruction_gain
		} else {
			1.0
		};
		let low_pass = if room_eligible {
			acoustics.low_pass_hz
		} else {
			None
		};
		let [left, right] = acoustics
			.stereo_gain
			.map(|channel| channel * scale * obstruction);
		let alpha = low_pass.map_or(1.0, |hz| {
			1.0 - (-std::f32::consts::TAU * hz / SAMPLE_RATE).exp()
		});
		[left, right, alpha]
	}
}

struct RoomResponse {
	room: RoomAcoustics,
	coefficients: Ramp<7>,
	left_short: Delay<{ ROOM_DELAYS[0] }>,
	left_long: Delay<{ ROOM_DELAYS[1] }>,
	right_short: Delay<{ ROOM_DELAYS[2] }>,
	right_long: Delay<{ ROOM_DELAYS[3] }>,
	tail_frames: u32,
	tail_budget: u32,
}

impl RoomResponse {
	fn set_room(&mut self, room: RoomAcoustics) {
		if room != self.room {
			self.coefficients.retarget(room_coefficients(room));
			self.tail_budget = (room.decay_seconds * SAMPLE_RATE) as u32 + ROOM_DELAYS[3] as u32;
			self.room = room;
		}
	}

	fn process(&mut self, spatial: [f32; 2]) -> [f32; 2] {
		let [dry, wet, damping, first, second, third, fourth] = self.coefficients.next();
		if wet == 0.0 || (spatial == [0.0; 2] && self.tail_frames == 0) {
			if self.tail_frames != 0 && self.coefficients.remaining == 0 {
				self.reset_delays();
			}
			return spatial.map(|value| value * dry);
		}
		// Reserve feedback headroom when several loud sources share one room.
		let excitation = ((spatial[0] + spatial[1]) * 0.5).clamp(-1.0, 1.0);
		let left = self.left_short.process(excitation, first, damping)
			+ self.left_long.process(excitation, second, damping);
		let right = self.right_short.process(excitation, third, damping)
			+ self.right_long.process(excitation, fourth, damping);
		if excitation.abs() > 1.0e-5 {
			self.tail_frames = self.tail_budget;
		} else if self.tail_frames != 0 {
			self.tail_frames -= 1;
			if self.tail_frames == 0 {
				self.reset_delays();
			}
		}
		[
			spatial[0] * dry + left * (wet * 0.5),
			spatial[1] * dry + right * (wet * 0.5),
		]
	}

	fn reset_delays(&mut self) {
		self.left_short.reset();
		self.left_long.reset();
		self.right_short.reset();
		self.right_long.reset();
		self.tail_frames = 0;
	}
}

impl Default for RoomResponse {
	fn default() -> Self {
		Self {
			room: NO_ROOM,
			coefficients: Ramp::new(room_coefficients(NO_ROOM)),
			left_short: Delay::default(),
			left_long: Delay::default(),
			right_short: Delay::default(),
			right_long: Delay::default(),
			tail_frames: 0,
			tail_budget: 0,
		}
	}
}

struct Delay<const LENGTH: usize> {
	samples: [f32; LENGTH],
	cursor: usize,
	feedback_sample: f32,
}

impl<const LENGTH: usize> Delay<LENGTH> {
	fn process(&mut self, input: f32, feedback: f32, damping: f32) -> f32 {
		let output = self.samples[self.cursor];
		self.feedback_sample =
			normal_or_zero(output * (1.0 - damping) + self.feedback_sample * damping);
		self.samples[self.cursor] = (input + self.feedback_sample * feedback).clamp(-1.0, 1.0);
		self.cursor += 1;
		if self.cursor == LENGTH {
			self.cursor = 0;
		}
		output
	}

	fn reset(&mut self) {
		self.samples.fill(0.0);
		self.cursor = 0;
		self.feedback_sample = 0.0;
	}
}

impl<const LENGTH: usize> Default for Delay<LENGTH> {
	fn default() -> Self {
		Self {
			samples: [0.0; LENGTH],
			cursor: 0,
			feedback_sample: 0.0,
		}
	}
}

struct Ramp<const CHANNELS: usize> {
	current: [f32; CHANNELS],
	target: [f32; CHANNELS],
	step: [f32; CHANNELS],
	remaining: u32,
}

impl<const CHANNELS: usize> Ramp<CHANNELS> {
	fn new(values: [f32; CHANNELS]) -> Self {
		Self {
			current: values,
			target: values,
			step: [0.0; CHANNELS],
			remaining: 0,
		}
	}

	fn retarget(&mut self, target: [f32; CHANNELS]) {
		self.retarget_frames(target, u32::from(RAMP_FRAMES));
	}

	fn retarget_frames(&mut self, target: [f32; CHANNELS], frames: u32) {
		if frames == 0 {
			*self = Self::new(target);
		} else if target != self.target {
			self.target = target;
			self.step =
				std::array::from_fn(|index| (target[index] - self.current[index]) / frames as f32);
			self.remaining = frames;
		}
	}

	fn next(&mut self) -> [f32; CHANNELS] {
		if self.remaining > 0 {
			self.remaining -= 1;
			if self.remaining == 0 {
				self.current = self.target;
			} else {
				for (sample, step) in self.current.iter_mut().zip(self.step) {
					*sample += step;
				}
			}
		}
		self.current
	}
}

fn unit(value: f32) -> bool {
	(0.0..=1.0).contains(&value)
}

fn room_coefficients(room: RoomAcoustics) -> [f32; 7] {
	let mut values = [0.0; 7];
	values[0] = room.dry_gain;
	values[1] = room.wet_gain;
	values[2] = room.damping * 0.95;
	// This estimates a 60 dB decay after the authored time without damping.
	for (value, delay) in values[3..].iter_mut().zip(ROOM_DELAYS) {
		*value = 10.0_f32.powf(-3.0 * delay as f32 / (SAMPLE_RATE * room.decay_seconds));
	}
	values
}

fn normal_or_zero(value: f32) -> f32 {
	// Subnormal filter state wastes audio time and is below any PCM sample.
	if value.abs() < 1.0e-20 { 0.0 } else { value }
}

#[cfg(test)]
#[path = "mixer_tests.rs"]
mod tests;
