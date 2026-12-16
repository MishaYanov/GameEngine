//! Reference calculations and GPU input layout for the HDR exposure passes.

const MAX_DELTA_SECONDS: f32 = 0.25;
#[cfg(test)]
const METER_EXTENT: [u32; 2] = [16, 9];
#[cfg(test)]
const METER_TAPS: [u32; 2] = [1, 3];
#[cfg(test)]
const HDR_LIMIT: f32 = 65_504.0;
#[cfg(test)]
const BLACK_FLOOR: f32 = 1.0e-6;
#[cfg(test)]
const MIDDLE_GREY: f32 = 0.18;
#[cfg(test)]
const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];

/// Scene exposure and tone-mapping mode for a presentation view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ExposureSettings {
	/// Draw directly to the display attachment.
	Legacy,
	/// Apply a fixed multiplier of two raised to the given EV before tone mapping.
	Manual { compensation_ev: f32 },
	/// Adapt exposure to the measured scene luminance before tone mapping.
	Adaptive(AdaptiveExposure),
}

impl ExposureSettings {
	pub fn validate(self) -> Result<(), &'static str> {
		match self {
			Self::Legacy => Ok(()),
			Self::Manual { compensation_ev } if !valid_ev(compensation_ev) => {
				Err("Manual exposure requires EV from -8 to +8")
			}
			Self::Manual { .. } => Ok(()),
			Self::Adaptive(settings) => settings.validate(),
		}
	}
}

/// World-only effects in the Manual and Adaptive exposure composite.
/// The default profile preserves the ordinary tone-mapped image.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PostProcessSettings {
	/// Zero produces grayscale. One preserves the tone-mapped chroma.
	pub saturation: f32,
	/// Contrast around 18% display-linear gray.
	pub contrast: f32,
	/// Per-channel gain in display-linear RGB.
	pub tint: [f32; 3],
	/// Strength of the smooth edge darkening within the content rectangle.
	pub vignette: f32,
	/// Strength of a two-pixel bloom filter. Zero skips all neighbor reads.
	pub bloom_intensity: f32,
	/// Scene-linear luminance above which energy contributes to bloom.
	pub bloom_threshold: f32,
}

impl Default for PostProcessSettings {
	fn default() -> Self {
		Self {
			saturation: 1.0,
			contrast: 1.0,
			tint: [1.0; 3],
			vignette: 0.0,
			bloom_intensity: 0.0,
			bloom_threshold: 1.0,
		}
	}
}

impl PostProcessSettings {
	pub(crate) fn validate(self) -> Result<(), &'static str> {
		let gain = |value| (0.0..=2.0).contains(&value);
		if !gain(self.saturation) || !gain(self.contrast) || !self.tint.into_iter().all(gain) {
			return Err("Saturation, contrast and tint must be between 0 and 2");
		}
		if !(0.0..=1.0).contains(&self.vignette) {
			return Err("Vignette must be between 0 and 1");
		}
		if !gain(self.bloom_intensity) || !(0.0..=16.0).contains(&self.bloom_threshold) {
			return Err("Bloom intensity must be between 0 and 2 and threshold between 0 and 16");
		}
		Ok(())
	}

	pub(crate) fn active(self) -> bool {
		self.bloom_intensity != 0.0
			|| self.saturation != 1.0
			|| self.contrast != 1.0
			|| self.tint != [1.0; 3]
			|| self.vignette != 0.0
	}
}

/// Exposure bounds and first-order response in seconds for a metered view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AdaptiveExposure {
	pub compensation_ev: f32,
	pub minimum_ev: f32,
	pub maximum_ev: f32,
	pub brighten_seconds: f32,
	pub darken_seconds: f32,
}

impl AdaptiveExposure {
	pub(crate) fn validate(self) -> Result<(), &'static str> {
		if ![self.compensation_ev, self.minimum_ev, self.maximum_ev]
			.into_iter()
			.all(valid_ev)
			|| self.minimum_ev > self.maximum_ev
		{
			return Err(
				"Adaptive exposure requires ordered EV bounds and compensation from -8 to +8",
			);
		}
		if ![self.brighten_seconds, self.darken_seconds]
			.into_iter()
			.all(|seconds| (0.05..=10.0).contains(&seconds))
		{
			return Err("Exposure adaptation time constants must be between 0.05 and 10 seconds");
		}
		Ok(())
	}

	/// Match the compute pass for qualification and comparison against GPU readback.
	#[cfg(test)]
	fn advance(
		self,
		current_ev: f32,
		metered_log_luminance: f32,
		frame_seconds: f32,
		reset: bool,
	) -> f32 {
		let initial_ev = self.compensation_ev.clamp(self.minimum_ev, self.maximum_ev);
		if reset || !current_ev.is_finite() {
			return initial_ev;
		}
		let current_ev = current_ev.clamp(self.minimum_ev, self.maximum_ev);
		let log_luminance = if metered_log_luminance.is_finite() {
			metered_log_luminance.clamp(BLACK_FLOOR.log2(), HDR_LIMIT.log2())
		} else {
			BLACK_FLOOR.log2()
		};
		let target_ev = (MIDDLE_GREY.log2() - log_luminance + self.compensation_ev)
			.clamp(self.minimum_ev, self.maximum_ev);
		let time = if target_ev > current_ev {
			self.brighten_seconds
		} else {
			self.darken_seconds
		};
		let weight = -(-frame_delta(frame_seconds) / time).exp_m1();
		current_ev + (target_ev - current_ev) * weight
	}
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct MeterPush {
	content_rect: [u32; 4],
	ev_parameters: [f32; 4],
	response: [f32; 2],
	reset: u32,
	_padding: u32,
}

impl MeterPush {
	pub(crate) const BYTE_LEN: u32 = 48;

	/// Coordinates are origin X/Y and extent W/H in the full HDR surface.
	pub(crate) fn new(
		settings: AdaptiveExposure,
		surface: [u32; 2],
		content_rect: [u32; 4],
		frame_seconds: f32,
		reset: bool,
	) -> Result<Self, &'static str> {
		settings.validate()?;
		validate_rect(surface, content_rect)?;
		Ok(Self {
			content_rect,
			ev_parameters: [
				settings.minimum_ev,
				settings.maximum_ev,
				settings.compensation_ev,
				frame_delta(frame_seconds),
			],
			response: [settings.brighten_seconds, settings.darken_seconds],
			reset: u32::from(reset),
			_padding: 0,
		})
	}

	pub(crate) fn to_bytes(self) -> [u8; Self::BYTE_LEN as usize] {
		let mut words = [0; 12];
		words[..4].copy_from_slice(&self.content_rect);
		words[4..8].copy_from_slice(&self.ev_parameters.map(f32::to_bits));
		words[8..10].copy_from_slice(&self.response.map(f32::to_bits));
		words[10] = self.reset;
		let mut bytes = [0; Self::BYTE_LEN as usize];
		for (word, output) in words.into_iter().zip(bytes.chunks_exact_mut(4)) {
			output.copy_from_slice(&word.to_ne_bytes());
		}
		bytes
	}
}

#[derive(Clone, Copy)]
pub(crate) struct PresentPush {
	// std430: exposure and flags, content rectangle, grade and bloom, tint and vignette.
	words: [u32; 16],
}

impl PresentPush {
	pub(crate) const BYTE_LEN: u32 = 64;

	pub(crate) fn new(
		settings: ExposureSettings,
		encode_srgb: bool,
		surface: [u32; 2],
		content_rect: [u32; 4],
	) -> Result<Option<Self>, &'static str> {
		settings.validate()?;
		let (manual_ev, adaptive) = match settings {
			ExposureSettings::Legacy => return Ok(None),
			ExposureSettings::Manual { compensation_ev } => (compensation_ev, false),
			ExposureSettings::Adaptive(_) => (0.0, true),
		};
		validate_rect(surface, content_rect)?;
		let mut words = [0; 16];
		words[0] = manual_ev.to_bits();
		words[1] = u32::from(adaptive);
		words[2] = u32::from(encode_srgb);
		words[4..8].copy_from_slice(&content_rect);
		Ok(Some(Self { words }))
	}

	pub(crate) fn with_post_process(mut self, settings: PostProcessSettings) -> Self {
		self.words[3] = u32::from(settings.active());
		self.words[8] = settings.saturation.to_bits();
		self.words[9] = settings.contrast.to_bits();
		self.words[10] = settings.bloom_intensity.to_bits();
		self.words[11] = settings.bloom_threshold.to_bits();
		self.words[12..15].copy_from_slice(&settings.tint.map(f32::to_bits));
		self.words[15] = settings.vignette.to_bits();
		self
	}

	pub(crate) fn to_bytes(self) -> [u8; Self::BYTE_LEN as usize] {
		let mut bytes = [0; Self::BYTE_LEN as usize];
		for (word, output) in self.words.into_iter().zip(bytes.chunks_exact_mut(4)) {
			output.copy_from_slice(&word.to_ne_bytes());
		}
		bytes
	}
}

pub(crate) fn frame_delta(seconds: f32) -> f32 {
	if seconds.is_finite() {
		seconds.clamp(0.0, MAX_DELTA_SECONDS)
	} else {
		0.0
	}
}

fn valid_ev(ev: f32) -> bool {
	(-8.0..=8.0).contains(&ev)
}

fn validate_rect([width, height]: [u32; 2], [x, y, w, h]: [u32; 4]) -> Result<(), &'static str> {
	if w == 0
		|| h == 0
		|| x.checked_add(w).is_none_or(|end| end > width)
		|| y.checked_add(h).is_none_or(|end| end > height)
	{
		return Err("Exposure needs a nonempty content rectangle within the HDR surface");
	}
	Ok(())
}

#[cfg(test)]
fn metered_log_luminance(
	pixels: &[[f32; 3]],
	surface: [u32; 2],
	content_rect: [u32; 4],
) -> Result<f32, &'static str> {
	validate_rect(surface, content_rect)?;
	let [width, height] = surface.map(|side| side as usize);
	if width.checked_mul(height) != Some(pixels.len()) {
		return Err("HDR scanline data does not match the surface extent");
	}
	let [left, top, content_width, content_height] = content_rect;
	let coordinate = |cell: u32, tap: u32, size: u32, cells: u32| {
		(u64::from(4 * cell + tap) * u64::from(size) / u64::from(4 * cells)) as usize
	};
	let mut sum = 0.0;
	for row in 0..METER_EXTENT[1] {
		for column in 0..METER_EXTENT[0] {
			for y in METER_TAPS {
				for x in METER_TAPS {
					let x = left as usize + coordinate(column, x, content_width, METER_EXTENT[0]);
					let y = top as usize + coordinate(row, y, content_height, METER_EXTENT[1]);
					let pixel = pixels[y * width + x].map(sanitize_radiance);
					sum += luminance(pixel).max(BLACK_FLOOR).log2();
				}
			}
		}
	}
	Ok(sum / (METER_EXTENT[0] * METER_EXTENT[1] * 4) as f32)
}

#[cfg(test)]
pub(super) fn tone_map(rgb: [f32; 3], ev: f32) -> [f32; 3] {
	let ev = if ev.is_finite() {
		ev.clamp(-8.0, 8.0)
	} else {
		0.0
	};
	let rgb = rgb.map(|sample| sanitize_radiance(sample) * ev.exp2());
	let radiance = luminance(rgb);
	let white = radiance / (1.0 + radiance);
	let mapped = rgb.map(|sample| sample / (1.0 + radiance));
	let peak = mapped.into_iter().fold(0.0, f32::max);
	let chroma = if peak > 1.0 {
		(1.0 - white) / (peak - white)
	} else {
		1.0
	};
	mapped.map(|sample| (white + (sample - white) * chroma).clamp(0.0, 1.0))
}

#[cfg(test)]
fn sanitize_radiance(sample: f32) -> f32 {
	if sample.is_nan() {
		0.0
	} else {
		sample.clamp(0.0, HDR_LIMIT)
	}
}

#[cfg(test)]
fn luminance(rgb: [f32; 3]) -> f32 {
	rgb.into_iter()
		.zip(LUMA)
		.map(|(sample, weight)| sample * weight)
		.sum()
}

#[cfg(test)]
mod tests {
	use super::*;

	fn settings() -> AdaptiveExposure {
		AdaptiveExposure {
			compensation_ev: 0.0,
			minimum_ev: -5.0,
			maximum_ev: 5.0,
			brighten_seconds: 1.0,
			darken_seconds: 0.5,
		}
	}

	#[test]
	fn meter_samples_the_geometric_average_including_every_cell() {
		let white = 1.0;
		let shadow = 0.25;
		let pixels: Vec<_> = (0..17 * 9)
			.map(|index| {
				if index % 17 < 8 {
					[white; 3]
				} else {
					[shadow; 3]
				}
			})
			.collect();
		let average = metered_log_luminance(&pixels, [17, 9], [0, 0, 16, 9]).unwrap();
		assert_eq!(average, -1.0);
		let black = metered_log_luminance(&[[f32::NAN, -1.0, 0.0]], [1, 1], [0, 0, 1, 1]).unwrap();
		assert!((black - BLACK_FLOOR.log2()).abs() < 0.001);
	}

	#[test]
	fn letterbox_and_neighbor_views_do_not_contaminate_metering() {
		let mut pixels = vec![[8.0; 3]; 70 * 44];
		for row in 4..40 {
			pixels[row * 70 + 3..row * 70 + 67].fill([MIDDLE_GREY; 3]);
		}
		let reading = metered_log_luminance(&pixels, [70, 44], [3, 4, 64, 36]).unwrap();
		assert!((reading - MIDDLE_GREY.log2()).abs() < 0.0001);
		assert!(metered_log_luminance(&pixels, [70, 44], [3, 4, 68, 36]).is_err());
		assert!(metered_log_luminance(&pixels, [70, 44], [3, 4, 0, 36]).is_err());
	}

	#[test]
	fn exposure_follows_both_time_constants_and_does_not_jump_at_a_stall() {
		let settings = settings();
		for (meter, count, target) in [
			(MIDDLE_GREY.log2() - 2.0, 4, 2.0),
			(MIDDLE_GREY.log2() + 2.0, 2, -2.0),
		] {
			let ev = (0..count).fold(0.0, |ev, _| settings.advance(ev, meter, 0.25, false));
			assert!((ev - target * (1.0 - (-1.0_f32).exp())).abs() < 1.0e-5);
		}
		assert_eq!(settings.advance(9.0, 0.0, 0.1, true), 0.0);
		assert_eq!(settings.advance(3.0, 0.0, f32::NAN, false), 3.0);
		assert_eq!(
			settings.advance(3.0, 0.0, 100.0, false),
			settings.advance(3.0, 0.0, 0.25, false)
		);
		let bounded = AdaptiveExposure {
			minimum_ev: -1.0,
			maximum_ev: 0.0,
			compensation_ev: 8.0,
			..settings
		};
		assert_eq!(bounded.advance(-1.0, 0.0, 0.1, true), 0.0);
	}

	#[test]
	fn tone_mapping_preserves_luminance_in_the_display_gamut() {
		assert_eq!(tone_map([0.0; 3], 0.0), [0.0; 3]);
		assert_eq!(tone_map([0.5; 3], 1.0), [0.5; 3]);
		let source = [10.0, 2.0, 0.5];
		let mapped = tone_map(source, 2.0);
		let scaled = luminance(source) * 4.0;
		assert!((luminance(mapped) - scaled / (1.0 + scaled)).abs() < 1.0e-6);
		assert!(mapped[0] >= mapped[1] && mapped[1] >= mapped[2]);
		assert!(mapped.iter().all(|sample| (0.0..=1.0).contains(sample)));
		assert!(
			tone_map([f32::NAN, f32::INFINITY, f32::NEG_INFINITY], f32::NAN)
				.iter()
				.all(|sample| (0.0..=1.0).contains(sample))
		);
	}

	#[test]
	fn checked_inputs_match_the_compute_push_layout() {
		assert!(ExposureSettings::Legacy.validate().is_ok());
		assert!(
			ExposureSettings::Manual {
				compensation_ev: f32::INFINITY
			}
			.validate()
			.is_err()
		);
		assert!(
			ExposureSettings::Adaptive(AdaptiveExposure {
				minimum_ev: 5.0,
				maximum_ev: -5.0,
				..settings()
			})
			.validate()
			.is_err()
		);
		assert!(
			MeterPush::new(
				AdaptiveExposure {
					brighten_seconds: 0.0,
					..settings()
				},
				[400, 300],
				[0, 0, 400, 300],
				0.01,
				false
			)
			.is_err()
		);
		let push = MeterPush::new(settings(), [400, 300], [0, 20, 400, 260], 1.0, true).unwrap();
		assert_eq!(push.ev_parameters[3], MAX_DELTA_SECONDS);
		assert_eq!(push.reset, 1);
		assert_eq!(std::mem::size_of::<MeterPush>(), 48);
		assert_eq!(std::mem::offset_of!(MeterPush, response), 32);
		assert_eq!(std::mem::offset_of!(MeterPush, reset), 40);
		let push_bytes = push.to_bytes();
		assert_eq!(push_bytes.len(), MeterPush::BYTE_LEN as usize);
		assert_eq!(&push_bytes[40..44], &1_u32.to_ne_bytes());
		assert_eq!(&push_bytes[44..], &[0; 4]);
		assert!(
			PresentPush::new(ExposureSettings::Legacy, true, [400, 300], [0, 20, 400, 260])
				.unwrap()
				.is_none()
		);
		let display = PresentPush::new(
			ExposureSettings::Manual {
				compensation_ev: -1.5,
			},
			true,
			[400, 300],
			[0, 20, 400, 260],
		)
		.unwrap()
		.unwrap()
		.to_bytes();
		assert_eq!(&display[..4], &(-1.5_f32).to_ne_bytes());
		assert_eq!(&display[4..8], &[0; 4]);
		assert_eq!(&display[8..12], &1_u32.to_ne_bytes());
		assert_eq!(&display[12..16], &[0; 4]);
		assert_eq!(&display[20..24], &20_u32.to_ne_bytes());
		assert_eq!(&display[28..32], &260_u32.to_ne_bytes());
		assert_eq!(&display[32..], &[0; 32]);
	}

	#[test]
	fn post_process_push_matches_fragment_layout_and_checks_manual_content_bounds() {
		let mode = ExposureSettings::Manual { compensation_ev: 1.0 };
		assert!(PresentPush::new(mode, false, [12, 8], [3, 1, 10, 7]).is_err());
		let push = PresentPush::new(mode, false, [12, 8], [3, 1, 7, 6])
			.unwrap()
			.unwrap();
		let profile = PostProcessSettings {
			saturation: 0.25,
			contrast: 0.75,
			tint: [0.5, 1.5, 2.0],
			vignette: 0.125,
			bloom_intensity: 1.25,
			bloom_threshold: 3.0,
		};
		let bytes = push.with_post_process(profile).to_bytes();
		assert_eq!(bytes.len(), 64);
		assert_eq!(&bytes[12..16], &1_u32.to_ne_bytes());
		for (word, expected) in bytes[32..].chunks_exact(4)
			.zip([0.25_f32, 0.75, 1.25, 3.0, 0.5, 1.5, 2.0, 0.125])
		{
			assert_eq!(word, expected.to_ne_bytes());
		}
	}
}
