use super::{STEP, emitter, simulator};
use engine_core::{
	asset_catalog::AssetId,
	components::{
		ParticleEmitterSettings, ParticleSpriteBlend, ParticleSpritePlayback, ParticleSpriteSheet,
		ParticleVariation,
	},
};

fn sheet() -> ParticleSpriteSheet {
	ParticleSpriteSheet {
		columns: 2,
		rows: 2,
		frame_count: 3,
		frames_per_second: 30.0,
		playback: ParticleSpritePlayback::Once,
	}
}

#[test]
fn sprite_sheets_advance_from_particle_birth_and_stop_or_loop_on_fixed_ticks() {
	for (playback, expected) in [
		(ParticleSpritePlayback::Once, [0, 0, 1, 1, 2, 2, 2, 2]),
		(ParticleSpritePlayback::Loop, [0, 0, 1, 1, 2, 2, 0, 0]),
	] {
		let settings = ParticleEmitterSettings {
			rate_per_second: 60.0,
			pool_capacity: Some(1),
			sprite_asset_id: Some(AssetId::generate()),
			sprite_blend: ParticleSpriteBlend::Alpha,
			sprite_sheet: Some(ParticleSpriteSheet {
				playback,
				..sheet()
			}),
			..Default::default()
		};
		let mut run = simulator(vec![emitter("flipbook", [0.0; 3], settings)]);
		for frame in expected {
			run.tick(STEP).unwrap();
			let sample = run.particles().next().unwrap();
			let sprite_frame = sample.sprite_frame.unwrap();
			assert_eq!((sprite_frame.columns, sprite_frame.rows), (2, 2));
			assert_eq!(sprite_frame.index, frame);
			assert_eq!(sample.sprite_blend, ParticleSpriteBlend::Alpha);
		}
	}
}

#[test]
fn seeded_variation_is_repeatable_and_changes_speed_size_roll_and_expiry() {
	let settings = ParticleEmitterSettings {
		rate_per_second: 60.0,
		lifetime_seconds: 0.4,
		size: 0.5,
		gravity: 0.0,
		spread_degrees: 0.0,
		variation: Some(ParticleVariation {
			speed: 0.5,
			lifetime: 0.5,
			size: 0.5,
			rotation_degrees: 45.0,
		}),
		..Default::default()
	};
	let mut a = simulator(vec![emitter("effect", [0.0; 3], settings.clone())]);
	let mut b = simulator(vec![emitter("effect", [0.0; 3], settings.clone())]);
	let mut legacy = simulator(vec![emitter(
		"effect",
		[0.0; 3],
		ParticleEmitterSettings {
			variation: None,
			..settings
		},
	)]);
	for _ in 0..40 {
		a.tick(STEP).unwrap();
		b.tick(STEP).unwrap();
		legacy.tick(STEP).unwrap();
	}
	let samples = a.particles().collect::<Vec<_>>();
	assert_eq!(samples, b.particles().collect::<Vec<_>>());
	let legacy = legacy.particles().collect::<Vec<_>>();
	assert_ne!(samples.len(), legacy.len());
	let latest = samples.last().unwrap();
	assert!((0.25..0.75).contains(&latest.size));
	assert_ne!(latest.size, 0.5);
	assert!((0.0..=45.0_f32.to_radians()).contains(&latest.rotation_radians.abs()));
	assert_ne!(latest.rotation_radians, 0.0);
	let just_before = &samples[samples.len() - 2];
	assert!((1.0 / 60.0..3.0 / 60.0).contains(&just_before.position[1]));
	assert_ne!(
		just_before.position[1],
		legacy[legacy.len() - 2].position[1]
	);
}

#[test]
fn sprite_and_variation_limits_preserve_legacy_saved_defaults() {
	let mut settings = ParticleEmitterSettings::default();
	let legacy = serde_json::to_value(&settings).unwrap();
	assert!(legacy.get("sprite_sheet").is_none());
	assert!(legacy.get("sprite_blend").is_none());
	assert!(legacy.get("variation").is_none());
	assert_eq!(
		serde_json::from_value::<ParticleEmitterSettings>(legacy).unwrap(),
		settings
	);
	settings.sprite_sheet = Some(sheet());
	assert!(settings.validate().is_err());
	settings.sprite_asset_id = Some(AssetId::generate());
	assert!(settings.validate().is_ok());
	settings.sprite_sheet.as_mut().unwrap().columns = u16::MAX;
	assert!(settings.validate().is_err());
	settings.sprite_sheet = Some(sheet());
	settings.variation = Some(ParticleVariation {
		lifetime: f32::NAN,
		..Default::default()
	});
	assert!(settings.validate().is_err());
}
