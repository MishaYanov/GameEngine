//! Shared defaults for Expedition scenes without an authored weather track.
use crate::expedition::ExpeditionProgress;
use engine_core::{
	EntityKey,
	environment_profile::{EnvironmentValues, RuntimeEnvironment},
};
use engine_core::{
	components::ParticleSpriteBlend,
	particles::{MAX_PARTICLES, ParticleSample},
	world::RuntimeWorld,
};
use glam::Vec3;

/// Repeat a small, deterministic volume of drops in world space. Wrapping
/// around the local player avoids attaching drops to camera turns or movement.
pub fn rain(
	progress: &ExpeditionProgress,
	world: Option<&RuntimeWorld>,
	seconds: f64,
	samples: &mut Vec<ParticleSample>,
) {
	let amount = progress.environment().rain;
	if amount <= 0. || progress.sheltered() {
		return;
	}
	let Some(player) = world.and_then(|w| w.data().local_player()) else {
		return;
	};
	let [x, y, z] = player.transform.position;
	let time = seconds.rem_euclid(60.) as f32;
	let count = 288.min(MAX_PARTICLES.saturating_sub(samples.len()) / 3);
	for index in 0..count {
		let seed = (index as u32).wrapping_mul(0x9e3779b9);
		let jitter = |shift: u32| ((seed >> shift) & 1023) as f32 / 1024.;
		let dx = (jitter(0) * 12. + time * 0.8 - x).rem_euclid(12.) - 6.;
		let dz = (jitter(10) * 12. - z).rem_euclid(12.) - 6.;
		let dy = (jitter(20) * 6. - time * 9. - y).rem_euclid(6.);
		if dx * dx + dz * dz < 0.24 {
			continue;
		}
		for tail in [0., 0.029, 0.058] {
			samples.push(ParticleSample {
				position: [x + dx - tail * 0.09, y + dy + tail, z + dz],
				size: 0.025,
				color: [0.63, 0.8, 0.93],
				opacity: amount * (0.48 - tail * 4.),
				sprite_asset_id: None,
				sprite_blend: ParticleSpriteBlend::Alpha,
				sprite_frame: None,
				rotation_radians: 0.,
				sprite_down: None,
			});
		}
	}
}

pub fn sky(progress: &ExpeditionProgress) -> RuntimeEnvironment {
	let weather = progress.environment();
	let day = weather.daylight.clamp(0., 1.);
	let rain = weather.rain.clamp(0., 1.);
	let angle = weather.hour * std::f32::consts::TAU / 24.;
	let twilight = 1. - (day * 2. - 1.).abs();
	let color = |night: [f32; 3], noon: [f32; 3], storm: [f32; 3]| {
		Vec3::from_array(night)
			.lerp(Vec3::from_array(noon), day)
			.lerp(Vec3::from_array(storm) * (0.28 + 0.72 * day), rain)
			.to_array()
	};
	RuntimeEnvironment {
		profile_id: EntityKey::new("expedition-sky").unwrap(),
		phase_ticks: (weather.hour * 3600.) as u32,
		sun: Some(EntityKey::new("directional-light").unwrap()),
		precipitation: None,
		values: EnvironmentValues {
			sun_direction: Vec3::new(angle.sin(), -0.3 - day * 0.7, 0.45)
				.normalize()
				.to_array(),
			sun_color: color([0.46, 0.57, 1.], [1., 0.92, 0.76], [0.75, 0.83, 0.93]),
			sun_intensity: (0.55 + day * 2.7) * (1. - 0.6 * rain),
			sky_zenith: color([0.012, 0.023, 0.09], [0.16, 0.44, 0.85], [0.19, 0.28, 0.37]),
			sky_horizon: color(
				[0.08, 0.12, 0.22],
				[0.84 + 0.5 * twilight, 0.79, 0.65],
				[0.44, 0.54, 0.62],
			),
			sky_exposure_ev: 0.,
			ambient_linear: color([0.12, 0.15, 0.23], [0.43, 0.46, 0.49], [0.32, 0.38, 0.43]),
			fog_density: 0.006 + rain * 0.03,
			precipitation_scale: rain,
			wet_intensity: rain,
		},
	}
}
