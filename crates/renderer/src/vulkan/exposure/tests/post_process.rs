//! Native display-space checks use a nonzero viewport offset and deliberately bright bars.

use super::*;
use crate::vulkan::PostProcessSettings;

const CENTER: vk::Rect2D = vk::Rect2D {
	offset: vk::Offset2D { x: 6, y: 3 },
	extent: vk::Extent2D {
		width: 1,
		height: 1,
	},
};

fn rgb(pixels: &[u8; BYTE_COUNT], x: usize, y: usize) -> [u8; 3] {
	let start = (y * EXTENT.width as usize + x) * 4;
	pixels[start..start + 3].try_into().unwrap()
}

#[test]
#[ignore = "requires a Vulkan 1.3 GPU and validation-layer SDK"]
fn post_process_grades_the_world_and_bounds_bloom_without_touching_overlays() {
	with_validation(|instance, device| {
		let target = ExposureTarget::new(
			instance,
			device,
			EXTENT,
			DISPLAY,
			vk::Format::UNDEFINED,
			true,
		)
		.unwrap();
		let mut resources = (target, Readback::new(device));
		let neutral = PostProcessSettings::default();
		let gray = PostProcessSettings {
			saturation: 0.0,
			..neutral
		};
		let grade = PostProcessSettings {
			contrast: 0.0,
			tint: [1.0, 0.5, 0.25],
			..neutral
		};
		let vignette = PostProcessSettings {
			vignette: 1.0,
			..neutral
		};
		let bloom = PostProcessSettings {
			bloom_intensity: 1.0,
			..neutral
		};
		let high_threshold = PostProcessSettings {
			bloom_threshold: 16.0,
			..bloom
		};
		let mut overlay = None;
		for mode in [
			ExposureSettings::Manual {
				compensation_ev: 0.0,
			},
			ExposureSettings::Adaptive(AdaptiveExposure {
				compensation_ev: 0.0,
				minimum_ev: -5.0,
				maximum_ev: 5.0,
				brighten_seconds: 1.0,
				darken_seconds: 0.5,
			}),
		] {
			let mut baseline = None;
			for profile in [neutral, gray, grade, vignette, bloom, high_threshold, neutral] {
				resources = upload::submit(device, resources, |(target, output), raw, command| {
					target.prepare_attachment(command);
					begin_color(raw, command, target.view(), [64.0, 64.0, 64.0, 1.0]);
					if profile.bloom_intensity > 0.0 {
						clear_rect(raw, command, CONTENT, [0.0, 0.0, 0.0, 1.0]);
						clear_rect(raw, command, CENTER, [8.0, 8.0, 8.0, 1.0]);
					} else {
						clear_rect(raw, command, CONTENT, [1.0, 0.125, 0.03125, 1.0]);
					}
					unsafe { raw.cmd_end_rendering(command) };
					let (meter, present) = target.inputs(mode, CONTENT, 0.0, true).unwrap();
					target.prepare_sample(command, meter);
					output.record(command, target, present.with_post_process(profile));
				})
				.unwrap();
				let pixels = resources.1.pixels();
				let center = rgb(&pixels, 6, 3);
				let corner = rgb(&pixels, 9, 6);
				assert_eq!(rgb(&pixels, 0, 0), [0; 3]);
				assert_eq!(rgb(&pixels, 3, 1), *overlay.get_or_insert(rgb(&pixels, 3, 1)));
				if profile == neutral {
					assert!(center[0] > center[1] && center[1] > center[2]);
					assert_eq!(center, corner);
					assert_eq!(center, *baseline.get_or_insert(center));
				} else if profile == gray {
					assert_eq!(center, [center[0]; 3]);
					assert!(center[0] > 0);
				} else if profile == grade {
					// A contrast of zero produces the 18% pivot, followed by tint and sRGB.
					for (actual, expected) in center.into_iter().zip([118, 85, 60]) {
						assert!(actual.abs_diff(expected) <= 1, "{center:?}");
					}
				} else if profile == vignette {
					assert_eq!(center, baseline.unwrap());
					assert_eq!(corner, [0; 3]);
				} else {
					// The bars and the opposite side of this viewport must not contribute.
					assert_eq!(corner, [0; 3]);
					assert_eq!(rgb(&pixels, 3, 3), [0; 3]);
					let near = rgb(&pixels, 5, 3)[0];
					let far = rgb(&pixels, 4, 3)[0];
					if profile == bloom {
						assert!(center[0] > near && near > far && far > 0);
					} else {
						assert_eq!((near, far), (0, 0));
					}
				}
			}
		}
	});
}
