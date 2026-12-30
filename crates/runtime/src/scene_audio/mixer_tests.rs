use std::{fs, path::PathBuf};

use engine_core::{EntityKey, asset_catalog::AssetId, components::ComponentId};

use super::*;

fn clip(samples: &[i16]) -> Arc<AudioClip> {
	let source = include_bytes!("../../../../projects/cinder-oath/assets/audio/blade-hit.wav");
	let pcm_bytes = (samples.len() * 2) as u32;
	let mut wave = source[..44].to_vec();
	wave[4..8].copy_from_slice(&(pcm_bytes + 36).to_le_bytes());
	wave[40..44].copy_from_slice(&pcm_bytes.to_le_bytes());
	wave.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
	let path =
		std::env::temp_dir().join(format!("audio-mixer-{}.wav", AssetId::generate().as_str()));
	fs::write(&path, wave).unwrap();
	struct TempClip(PathBuf);
	impl Drop for TempClip {
		fn drop(&mut self) {
			let _ = fs::remove_file(&self.0);
		}
	}
	let file = TempClip(path);
	Arc::new(bridge::audio_clip::read_external(&file.0).unwrap())
}

fn spec(spatial: bool, looping: bool, bus: AudioSourceBus) -> SceneAudioVoice {
	SceneAudioVoice {
		entity: EntityKey::new("fixture-emitter").unwrap(),
		component: ComponentId::new("audio").unwrap(),
		clip: AssetId::generate(),
		gain: 1.0,
		looping,
		occlusion: false,
		bus,
		spatial: if spatial {
			AudioSourceSpatial::Spatial {
				near: 1.0,
				far: 10.0,
			}
		} else {
			AudioSourceSpatial::TwoD
		},
	}
}

fn scoped_mixer() -> (SceneMixer, SceneAudioOwner) {
	let owner = SceneAudioOwner {
		run_id: "fixture".into(),
		scene_generation: 1,
	};
	let mut mixer = SceneMixer::default();
	mixer.replace_owner(Some(owner.clone()));
	(mixer, owner)
}

#[test]
fn loop_envelope_survives_mix_changes_pause_and_release() {
	let (mut mixer, owner) = scoped_mixer();
	let id = mixer
		.start(
			&owner,
			clip(&[16000; 20]),
			&spec(false, true, AudioSourceBus::Effects),
			VoiceAcoustics::default(),
		)
		.unwrap();
	mixer.fade_loop(&owner, id, 32, false).unwrap();
	let mut block = [0; BLOCK_SAMPLES];
	mixer.render(&mut block);
	assert!((1..100).contains(&block[0]));
	assert_eq!(block[BLOCK_SAMPLES - 1], 8000);
	mixer.set_paused(true);
	mixer.render(&mut block);
	assert_eq!(block, [0; BLOCK_SAMPLES]);
	mixer.set_paused(false);
	mixer.render(&mut block);
	assert_eq!(block[BLOCK_SAMPLES - 1], 16000);
	mixer.fade_loop(&owner, id, 32, true).unwrap();
	mixer.render(&mut block);
	assert_eq!(block[BLOCK_SAMPLES - 1], 8000);
	mixer.set_mix(SceneAudioMix {
		effects_percent: 50,
		..Default::default()
	});
	assert_eq!(mixer.render(&mut block).finished_voices, 1);
	assert_eq!(block[BLOCK_SAMPLES - 1], 0);
	assert!(!mixer.is_playing(id));
}

#[test]
fn pitch_interpolates_across_blocks_and_changes_duration() {
	let source = clip(&(1..=400).map(|n| n * 50).collect::<Vec<i16>>());
	for pitch in [-200, 0, 200] {
		let (mut mixer, owner) = scoped_mixer();
		let id = mixer
			.start_pitched(
				&owner,
				source.clone(),
				&spec(false, false, AudioSourceBus::Effects),
				VoiceAcoustics::default(),
				pitch,
			)
			.unwrap();
		let mut block = [0; BLOCK_SAMPLES];
		assert_eq!(mixer.render(&mut block).active_voices, 1);
		assert_eq!(mixer.render(&mut block).finished_voices, 1);
		assert!(!mixer.is_playing(id));
		let rate = 2_f64.powf(f64::from(pitch) / 1200.);
		assert!((f64::from(block[0]) - (256. * rate + 1.) * 50.).abs() < 1.);
		assert_eq!(block[0], block[1]);
		assert_eq!(
			block.iter().take_while(|&&v| v != 0).count() / 2,
			(400. / rate).ceil() as usize - BLOCK_FRAMES
		);
	}
}

#[test]
fn dry_nonspatial_playback_matches_pcm_and_releases_clips_on_control_path() {
	let (mut mixer, owner) = scoped_mixer();
	let clip = clip(&[i16::MIN, -1037, 1, i16::MAX]);
	let id = mixer
		.start(
			&owner,
			Arc::clone(&clip),
			&spec(false, false, AudioSourceBus::Effects),
			VoiceAcoustics::default(),
		)
		.unwrap();
	let mut block = [0; BLOCK_SAMPLES];
	let report = mixer.render(&mut block);
	assert_eq!(
		&block[..8],
		&[i16::MIN, i16::MIN, -1037, -1037, 1, 1, i16::MAX, i16::MAX]
	);
	assert!(block[8..].iter().all(|&sample| sample == 0));
	assert_eq!(
		report,
		MixReport {
			finished_voices: 1,
			..MixReport::default()
		}
	);
	assert!(!mixer.is_playing(id));
	assert_eq!(Arc::strong_count(&clip), 2);
	mixer.reap_finished();
	assert_eq!(Arc::strong_count(&clip), 1);
}

#[test]
fn loop_continues_across_blocks_and_resumes_in_place_after_pause() {
	let (mut mixer, owner) = scoped_mixer();
	let params = VoiceAcoustics {
		stereo_gain: [0.5, 1.0],
		..VoiceAcoustics::default()
	};
	let id = mixer
		.start(
			&owner,
			clip(&[2000, 4000, 6000]),
			&spec(true, true, AudioSourceBus::Effects),
			params,
		)
		.unwrap();
	let mut block = [0; BLOCK_SAMPLES];
	assert_eq!(mixer.render(&mut block).active_voices, 1);
	assert_eq!(
		&block[..8],
		&[1000, 2000, 2000, 4000, 3000, 6000, 1000, 2000]
	);
	assert_eq!(&block[BLOCK_SAMPLES - 2..], &[1000, 2000]);
	mixer.set_paused(true);
	mixer.render(&mut block);
	assert_eq!(block, [0; BLOCK_SAMPLES]);
	mixer.set_paused(false);
	mixer.render(&mut block);
	assert_eq!(&block[..4], &[2000, 4000, 3000, 6000]);
	mixer.stop(&owner, id).unwrap();
	mixer.render(&mut block);
	assert_eq!(block, [0; BLOCK_SAMPLES]);
}

#[test]
fn capacity_clipping_and_stale_owner_checks_are_explicit() {
	let (mut mixer, owner) = scoped_mixer();
	let voice = spec(true, true, AudioSourceBus::Effects);
	let params = VoiceAcoustics::default();
	let source = clip(&[i16::MIN, i16::MAX]);
	let first = mixer
		.start(&owner, Arc::clone(&source), &voice, params)
		.unwrap();
	for _ in 1..MAX_SCENE_VOICES {
		mixer
			.start(&owner, Arc::clone(&source), &voice, params)
			.unwrap();
	}
	assert_eq!(
		mixer.start(&owner, Arc::clone(&source), &voice, params),
		Err(MixerError::VoiceLimit)
	);
	let mut block = [0; BLOCK_SAMPLES];
	let report = mixer.render(&mut block);
	assert_eq!(report.active_voices, MAX_SCENE_VOICES);
	assert_eq!(report.clipped_samples, BLOCK_SAMPLES);
	assert_eq!(&block[..4], &[i16::MIN, i16::MIN, i16::MAX, i16::MAX]);
	let next = SceneAudioOwner {
		scene_generation: 2,
		..owner.clone()
	};
	mixer.replace_owner(Some(next.clone()));
	assert_eq!(
		mixer.update(&owner, first, params),
		Err(MixerError::StaleOwner)
	);
	assert_eq!(mixer.stop(&next, first), Err(MixerError::UnknownVoice));
	assert_eq!(mixer.set_room(&owner, None), Err(MixerError::StaleOwner));
	assert_eq!(Arc::strong_count(&source), 1);
	let second = mixer.start(&next, source, &voice, params).unwrap();
	assert_ne!(first, second);
}

#[test]
fn updates_ramp_for_exactly_fifty_milliseconds_and_preserve_bus_levels() {
	let (mut mixer, owner) = scoped_mixer();
	mixer.set_mix(SceneAudioMix {
		master_percent: 80,
		effects_percent: 50,
		music_percent: 100,
	});
	let source = clip(&[20_000]);
	let effects = mixer
		.start(
			&owner,
			Arc::clone(&source),
			&spec(true, true, AudioSourceBus::Effects),
			VoiceAcoustics {
				stereo_gain: [1.0, 0.0],
				..VoiceAcoustics::default()
			},
		)
		.unwrap();
	mixer
		.start(
			&owner,
			source,
			&spec(false, true, AudioSourceBus::Music),
			VoiceAcoustics {
				stereo_gain: [0.0, 1.0],
				..VoiceAcoustics::default()
			},
		)
		.unwrap();
	let mut block = [0; BLOCK_SAMPLES];
	mixer.render(&mut block);
	assert_eq!(&block[..2], &[8000, 16000]);
	let obstructed = VoiceAcoustics {
		stereo_gain: [1.0, 0.0],
		obstruction_gain: 0.0,
		low_pass_hz: None,
	};
	mixer.update(&owner, effects, obstructed).unwrap();
	for _ in 0..3 {
		// Repeating the same observed target does not restart the ramp.
		mixer.update(&owner, effects, obstructed).unwrap();
		mixer.render(&mut block);
	}
	assert!((310..=330).contains(&block[BLOCK_SAMPLES - 2]));
	mixer.render(&mut block);
	assert!(block[60] > 0);
	assert!(
		block[62..]
			.chunks_exact(2)
			.all(|frame| frame == [0, 16_000])
	);
}

#[test]
fn low_pass_attenuates_high_frequencies_and_music_bypasses_acoustics() {
	let (mut mixer, owner) = scoped_mixer();
	let high = clip(&[10_000, -10_000]);
	let obstructed = VoiceAcoustics {
		stereo_gain: [1.0, 0.0],
		obstruction_gain: 0.5,
		low_pass_hz: Some(800.0),
	};
	let spatial = spec(true, true, AudioSourceBus::Effects);
	let mute = RoomAcoustics {
		dry_gain: 0.0,
		wet_gain: 0.0,
		decay_seconds: 0.5,
		damping: 0.4,
	};
	mixer.set_room(&owner, Some(mute)).unwrap();
	mixer
		.start(&owner, Arc::clone(&high), &spatial, obstructed)
		.unwrap();
	mixer
		.start(
			&owner,
			high,
			&spec(true, true, AudioSourceBus::Music),
			VoiceAcoustics {
				stereo_gain: [0.0, 1.0],
				..obstructed
			},
		)
		.unwrap();
	let mut block = [0; BLOCK_SAMPLES];
	for _ in 0..5 {
		mixer.render(&mut block);
	}
	assert!(
		block
			.chunks_exact(2)
			.all(|frame| frame[0] == 0 && frame[1].abs() == 10_000)
	);
	mixer.set_room(&owner, None).unwrap();
	for _ in 0..5 {
		mixer.render(&mut block);
	}
	assert!(
		block
			.chunks_exact(2)
			.all(|frame| (700..=850).contains(&frame[0].abs()))
	);
	assert!(block.chunks_exact(2).all(|frame| frame[1].abs() == 10_000));
}

#[test]
fn room_impulses_decay_with_distinct_left_and_right_delays_and_clear_on_switch() {
	let (mut mixer, owner) = scoped_mixer();
	let room = RoomAcoustics {
		dry_gain: 1.0,
		wet_gain: 1.0,
		decay_seconds: 0.2,
		damping: 0.0,
	};
	mixer.set_room(&owner, Some(room)).unwrap();
	let mut block = [0; BLOCK_SAMPLES];
	for _ in 0..4 {
		mixer.render(&mut block);
	}
	let impulse = clip(&[20_000]);
	let voice = spec(true, false, AudioSourceBus::Effects);
	mixer
		.start(
			&owner,
			Arc::clone(&impulse),
			&voice,
			VoiceAcoustics::default(),
		)
		.unwrap();
	let response: Vec<_> = (0..16)
		.flat_map(|_| {
			mixer.render(&mut block);
			block
		})
		.collect();
	assert_eq!(&response[..2], &[20000, 20000]);
	assert!(response[2..379 * 2].iter().all(|&sample| sample == 0));
	assert_eq!(&response[379 * 2..379 * 2 + 2], &[10000, 0]);
	assert_eq!(&response[503 * 2..503 * 2 + 2], &[0, 10000]);
	assert!(response[379 * 4] > 0 && response[379 * 4] < 10000);
	assert!(
		response[15 * BLOCK_SAMPLES..]
			.iter()
			.all(|&sample| sample == 0)
	);
	mixer
		.start(&owner, impulse, &voice, VoiceAcoustics::default())
		.unwrap();
	assert!(mixer.render(&mut block).room_tail);
	mixer.replace_owner(None);
	assert!(!mixer.render(&mut block).room_tail);
	assert_eq!(block, [0; BLOCK_SAMPLES]);
}

#[test]
fn invalid_acoustics_leave_voice_and_room_unchanged() {
	let (mut mixer, owner) = scoped_mixer();
	let source = clip(&[1000]);
	let voice = spec(true, true, AudioSourceBus::Effects);
	let params = VoiceAcoustics::default();
	let id = mixer.start(&owner, source, &voice, params).unwrap();
	let invalid = VoiceAcoustics {
		obstruction_gain: f32::NAN,
		..params
	};
	assert_eq!(
		mixer.update(&owner, id, invalid),
		Err(MixerError::Acoustics)
	);
	let invalid = RoomAcoustics {
		dry_gain: 0.0,
		damping: f32::INFINITY,
		..NO_ROOM
	};
	assert_eq!(mixer.set_room(&owner, Some(invalid)), Err(MixerError::Room));
	let mut block = [0; BLOCK_SAMPLES];
	mixer.render(&mut block);
	assert_eq!(block, [1000; BLOCK_SAMPLES]);
}

#[test]
#[ignore = "reports local mixer timing for each configuration"]
fn measure_sixteen_voice_dry_and_obstructed_room_mix() {
	use std::{hint::black_box, time::Instant};

	const MEASURED_BLOCKS: usize = 8192;
	let source = clip(&[2000, 4800, 6500, -3100, -1850, 3200, -5100]);
	let voice = spec(true, true, AudioSourceBus::Effects);
	for (label, room) in [
		("dry", None),
		(
			"obstructed room",
			Some(RoomAcoustics {
				dry_gain: 0.8,
				wet_gain: 0.45,
				decay_seconds: 0.9,
				damping: 0.4,
			}),
		),
	] {
		let (mut mixer, owner) = scoped_mixer();
		mixer.set_room(&owner, room).unwrap();
		mixer.set_mix(SceneAudioMix {
			master_percent: 60,
			..SceneAudioMix::default()
		});
		for index in 0..MAX_SCENE_VOICES {
			let pan = index as f32 / (MAX_SCENE_VOICES - 1) as f32;
			let obstructed = room.is_some() && index % 2 == 0;
			mixer
				.start(
					&owner,
					Arc::clone(&source),
					&voice,
					VoiceAcoustics {
						stereo_gain: [pan.sqrt(), (1.0 - pan).sqrt()],
						obstruction_gain: if obstructed { 0.45 } else { 1.0 },
						low_pass_hz: obstructed.then_some(900.0),
					},
				)
				.unwrap();
		}
		let mut block = [0; BLOCK_SAMPLES];
		for _ in 0..32 {
			black_box(mixer.render(&mut block));
		}
		let mut samples = Vec::with_capacity(MEASURED_BLOCKS);
		for _ in 0..MEASURED_BLOCKS {
			let started = Instant::now();
			let report = black_box(mixer.render(black_box(&mut block)));
			samples.push(started.elapsed().as_nanos());
			assert_eq!(report.active_voices, MAX_SCENE_VOICES);
		}
		samples.sort_unstable();
		eprintln!(
			"{label}, {MAX_SCENE_VOICES} voices, {MEASURED_BLOCKS} blocks: p50 {} ns, p95 {} ns, p99 {} ns, {} bytes of mixer state",
			samples[MEASURED_BLOCKS / 2],
			samples[MEASURED_BLOCKS * 95 / 100],
			samples[MEASURED_BLOCKS * 99 / 100],
			size_of::<SceneMixer>(),
		);
	}
}
