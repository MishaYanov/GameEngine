use super::*;
use glam::camera::rh::{
	proj::vulkan::{orthographic, perspective},
	view::look_at_mat4,
};

fn profile() -> VolumetricFog {
	VolumetricFog {
		tint_linear: [0.85, 0.7, 0.4],
		density: 0.17,
		height_falloff: 0.3,
		base_height: 2.0,
		start_distance: 2.0,
		end_distance: 40.0,
		scattering_intensity: 0.8,
		phase_anisotropy: 0.35,
		quality: VolumetricQuality::Low,
	}
}

fn sunlight() -> FogLighting {
	FogLighting {
		broad_rgb: Vec3::splat(0.1),
		sun_direction: -Vec3::Z,
		sun_rgb: Vec3::splat(3.0),
	}
}

fn close(actual: f32, expected: f32, tolerance: f32) {
	assert!(
		(actual - expected).abs() < tolerance,
		"{actual} differs from {expected} by more than {tolerance}"
	);
}

#[test]
fn homogeneous_transmission_and_radiance_match_beer_lambert() {
	let ray = FogRay {
		origin: Vec3::ZERO,
		direction: Vec3::Z,
		end: 13.0,
	};
	for quality in [VolumetricQuality::Low, VolumetricQuality::High] {
		let fog = VolumetricFog {
			height_falloff: 0.0,
			quality,
			..profile()
		};
		let light = sunlight();
		let t = (-(ray.end - fog.start_distance) * fog.density).exp();
		let phase = phase_henyey_greenstein(1.0, fog.phase_anisotropy);
		let extinction = Vec3::from_array(fog.tint_linear) * fog.scattering_intensity;
		let expected = extinction * (light.broad_rgb + light.sun_rgb * phase) * (1.0 - t);
		let result = ray.integrate(fog, light, |_| 1.0);
		close(result.transmission, t, 1e-6);
		assert!(result.radiance.abs_diff_eq(expected, 1e-6));
		let blocked = ray.integrate(fog, light, |_| 0.0);
		assert_eq!(blocked.transmission, result.transmission);
		assert!(
			blocked
				.radiance
				.abs_diff_eq(extinction * light.broad_rgb * (1.0 - t), 1e-6)
		);
	}
}

#[test]
fn height_profile_has_a_constant_base_and_exact_exponential_tail() {
	let fog = VolumetricFog {
		base_height: 0.0,
		height_falloff: 0.5,
		density: 0.5,
		..profile()
	};
	let expected = 0.5 * (2.0 + (1.0 - (-2.0_f64).exp()) / 0.5);
	assert!((optical_depth(fog, -2.0, 4.0, 6.0) - expected).abs() < 1e-12);
	assert!(
		(optical_depth(fog, -2.0, 0.0, 2.0) + optical_depth(fog, 0.0, 4.0, 4.0) - expected).abs()
			< 1e-12
	);
	let ascending = FogRay {
		origin: Vec3::Y * -2.0,
		direction: Vec3::Y,
		end: 6.0,
	};
	let descending = FogRay {
		origin: Vec3::Y * 4.0,
		direction: -Vec3::Y,
		end: 6.0,
	};
	let fog = VolumetricFog {
		start_distance: 0.0,
		..fog
	};
	for ray in [ascending, descending] {
		close(
			ray.integrate(fog, sunlight(), |_| 0.0).transmission,
			(-expected).exp() as f32,
			1e-6,
		);
	}
}

#[test]
fn vulkan_depth_caps_rays_for_both_projection_modes() {
	let projection = perspective(0.8, 3.0, 0.1, 80.0);
	let view = look_at_mat4(Vec3::new(2.0, 3.0, 7.0), Vec3::new(2.0, 3.0, 0.0), Vec3::Y);
	let combined = projection * view;
	let surface = Vec3::new(4.5, 3.4, -1.2);
	let clip = combined.project_point3(surface);
	let ndc = clip.truncate();
	let depth = clip.z;
	let perspective = FogRay::from_depth(combined.inverse(), true, ndc, depth, 24.0).unwrap();
	assert!(
		perspective
			.origin
			.abs_diff_eq(Vec3::new(2.0, 3.0, 7.0), 1e-4)
	);
	assert!(
		(perspective.origin + perspective.direction * perspective.end).abs_diff_eq(surface, 1e-4)
	);
	let orthographic_view = orthographic(-20.0, 20.0, -7.0, 7.0, 0.1, 80.0) * view;
	let a = FogRay::from_depth(orthographic_view.inverse(), false, Vec2::ZERO, 0.1, 20.0).unwrap();
	let b = FogRay::from_depth(
		orthographic_view.inverse(),
		false,
		Vec2::new(0.95, -0.95),
		0.1,
		20.0,
	)
	.unwrap();
	assert!(a.direction.abs_diff_eq(-Vec3::Z, 1e-5));
	assert_eq!(a.direction, b.direction);
	assert_ne!(a.origin, b.origin);
	close(a.end, 7.99, 1e-4);
	close(b.end, a.end, 1e-4);
	assert_eq!(
		FogRay::from_depth(combined.inverse(), true, ndc, 1.0, 24.0)
			.unwrap()
			.end,
		24.0
	);
	assert_eq!(
		FogRay::from_depth(combined.inverse(), true, ndc, depth, 3.0)
			.unwrap()
			.end,
		3.0
	);
	assert!(FogRay::from_depth(Mat4::ZERO, true, ndc, depth, 24.0).is_none());
}

#[test]
fn fog_respects_camera_start_zero_density_and_finite_extreme_inputs() {
	let ray = FogRay {
		origin: Vec3::ZERO,
		direction: Vec3::Z,
		end: 1.9,
	};
	let empty = ray.integrate(profile(), sunlight(), |_| {
		panic!("No samples before the fog starts")
	});
	assert_eq!(empty.radiance, Vec3::ZERO);
	assert_eq!(empty.transmission, 1.0);
	let fog = VolumetricFog {
		density: 0.0,
		..profile()
	};
	let ray = FogRay {
		end: f32::MAX,
		..ray
	};
	let empty = ray.integrate(fog, sunlight(), |_| panic!("No samples in vacuum"));
	assert_eq!(empty.radiance, Vec3::ZERO);
	assert_eq!(empty.transmission, 1.0);
	let fog = VolumetricFog {
		density: 1.0,
		base_height: f32::MAX,
		end_distance: f32::MAX,
		..profile()
	};
	fog.validate().unwrap();
	let bright = FogLighting {
		broad_rgb: Vec3::splat(f32::MAX),
		sun_rgb: Vec3::splat(f32::MAX),
		..sunlight()
	};
	let result = ray.integrate(fog, bright, |_| f32::NAN);
	assert_eq!(result.transmission, 0.0);
	assert!(result.radiance.is_finite());
	assert!(
		result.radiance.cmpge(Vec3::ZERO).all()
			&& result.radiance.cmple(Vec3::splat(HDR_LIMIT)).all()
	);
}

#[test]
fn phase_is_normalized_and_positive_anisotropy_favors_sun_facing_rays() {
	for g in [-0.8, 0.0, 0.8] {
		let samples = 4_096;
		let area = (0..samples)
			.map(|i| {
				let cosine = -1.0 + 2.0 * (i as f32 + 0.5) / samples as f32;
				phase_henyey_greenstein(cosine, g)
			})
			.sum::<f32>()
			* (4.0 * std::f32::consts::PI / samples as f32);
		close(area, 1.0, 5e-5);
	}
	assert!(phase_henyey_greenstein(1.0, 0.8) > 100.0 * phase_henyey_greenstein(-1.0, 0.8));
	assert!(phase_henyey_greenstein(-1.0, -0.8) > 100.0 * phase_henyey_greenstein(1.0, -0.8));
}

#[test]
fn bad_authoring_fails_before_gpu_resource_preparation() {
	for fog in [
		VolumetricFog {
			tint_linear: [1.0, 1.0, 1.01],
			..profile()
		},
		VolumetricFog {
			density: -0.01,
			..profile()
		},
		VolumetricFog {
			height_falloff: f32::NAN,
			..profile()
		},
		VolumetricFog {
			base_height: f32::INFINITY,
			..profile()
		},
		VolumetricFog {
			start_distance: 40.0,
			..profile()
		},
		VolumetricFog {
			start_distance: -1.0,
			..profile()
		},
		VolumetricFog {
			end_distance: f32::INFINITY,
			..profile()
		},
		VolumetricFog {
			scattering_intensity: f32::NAN,
			..profile()
		},
		VolumetricFog {
			phase_anisotropy: 0.81,
			..profile()
		},
	] {
		assert!(fog.validate().is_err(), "{fog:?}");
	}
}

#[test]
fn gpu_layout_packs_camera_region_and_shadow_flags_at_std140_offsets() {
	assert_eq!(size_of::<AtmosphereUniform>(), 256);
	assert_eq!(std::mem::offset_of!(AtmosphereUniform, tint_density), 128);
	assert_eq!(std::mem::offset_of!(AtmosphereUniform, content_rect), 224);
	assert_eq!(
		std::mem::offset_of!(AtmosphereUniform, quality_and_projection),
		240
	);
	let sun = AtmosphereSun {
		radiance: [1.0; 3],
		direction: [0.0, -2.0, 0.0],
		shadow_projection: Some(Mat4::IDENTITY),
	};
	let camera = perspective(1.0, 0.2, 0.1, 90.0);
	let wide =
		AtmosphereUniform::new(profile(), camera, [45, 23, 321, 601], [0.1; 3], Some(sun)).unwrap();
	assert_eq!(wide.quality_and_projection, [16, 1, 1, 0]);
	assert_eq!(wide.content_rect, [45, 23, 321, 601]);
	assert_eq!(wide.sun_direction, [0.0, -1.0, 0.0, 0.0]);
	let invalid_sun = AtmosphereSun {
		direction: [0.0; 3],
		..sun
	};
	let rejected = AtmosphereUniform::new(
		profile(),
		camera,
		[0, 0, 20, 20],
		[0.1; 3],
		Some(invalid_sun),
	)
	.unwrap();
	assert_eq!(rejected.quality_and_projection[2], 0);
	assert_eq!(rejected.sun_radiance, [0.0; 4]);
	assert!(AtmosphereUniform::new(profile(), Mat4::ZERO, [0, 0, 1, 1], [0.0; 3], None).is_err());
	assert!(
		AtmosphereUniform::new(profile(), camera, [0, 0, i32::MAX, 1], [0.0; 3], None).is_err()
	);
}
