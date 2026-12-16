//! Exercise both output channels on a shared draw and compare display pixels.

use std::sync::Arc;

use super::*;
use crate::vulkan::{
	CameraUniform, ExposureSettings, LightingUniform, MaterialSurface, PbrMaterialInput,
	Vertex, VulkanMaterial, VulkanMaterialLayout, VulkanMesh, VulkanPbrBinding, VulkanTexture,
	exposure::{
		ExposureTarget, HDR_COLOR,
		tests::{CONTENT, DISPLAY, EXTENT, Readback, begin_color, with_validation},
	},
	exposure_reference::tone_map,
	pbr_material::PbrMaterialLayout,
	upload,
};

fn display(rgb: [f32; 3]) -> [u8; 3] {
	tone_map(rgb, 0.0).map(|linear| {
		let srgb = if linear <= 0.0031308 {
			linear * 12.92
		} else {
			1.055 * linear.powf(1.0 / 2.4) - 0.055
		};
		(srgb * 255.0).round() as u8
	})
}

fn programs() -> [[[u32; 4]; 17]; 2] {
	let mut invert = [[0; 4]; 17];
	// Mix the saturated material albedo toward its inverse with fract(time).
	invert[..6].copy_from_slice(&[
		[5, 4, 255, 0],
		[1, 0, 0, 0],
		[12, 0, 0, 0],
		[4, 0, 0, 0],
		[13, 2, 0, 0],
		[9, 0, 1, 3],
	]);
	let max = 65504_f32.to_bits();
	// Emission = color * clamp(sin(u + v + world_y * normal_y)). Fill the
	// last register via a mix with a large negative weight, clamped to zero.
	let glow = [
		[16, 255, 15, 0],
		[2, 0, 0, 0],
		[3, 0, 0, 0],
		[5, 0, 0, 0],
		[6, 0, 0, 0],
		[7, 0, 1, 0],
		[8, 2, 3, 0],
		[7, 4, 5, 0],
		[10, 6, 0, 0],
		[11, 7, 0, 0],
		[0, 0, 0.25_f32.to_bits(), 0.5_f32.to_bits()],
		[8, 8, 9, 0],
		[0; 4],
		[0, max, max, max],
		[8, 12, 12, 0],
		[12, 13, 0, 0],
		[9, 10, 11, 14],
	];
	[invert, glow]
}

#[test]
#[ignore = "requires a Vulkan 1.3 GPU and validation-layer SDK"]
fn material_effects_share_a_draw_reject_bad_updates_and_preserve_unbound_outputs() {
	with_validation(|instance, device| {
		let camera = VulkanCamera::new(instance, device).unwrap();
		let uniform = CameraUniform::from_view_projection(glam::Mat4::IDENTITY);
		camera.update(&uniform).unwrap();
		let layout = Arc::new(VulkanMaterialLayout::new(device.raw()).unwrap());
		let pbr_layout = Arc::new(PbrMaterialLayout::new(device.raw()).unwrap());
		let mut pipelines = VulkanMaterialPipelines::new_hdr_world(
			device.raw(), HDR_COLOR, vk::Format::UNDEFINED, camera.descriptor_set_layout(), layout.raw(),
		).unwrap();
		pipelines.prepare_pbr(
			device.raw(), camera.descriptor_set_layout(), layout.raw(), pbr_layout.raw(),
		).unwrap();
		let texture = Arc::new(VulkanTexture::from_rgba8(
			instance, device, layout, 1, 1, &[255, 128, 0, 255],
		).unwrap());
		let emission = [0.125, 0.0, 0.25];
		let binding = VulkanPbrBinding::new(
			instance, device, pbr_layout, &texture, None,
			PbrMaterialInput { metallic_factor: 0.0, emissive_factor: emission, ..Default::default() },
		).unwrap();
		let material = VulkanMaterial::new(texture, true, [0.5, 1., 1., 1.])
			.with_surface(MaterialSurface { emissive_factor: emission, ..Default::default() });
		let pbr = material.clone().with_pbr_binding(binding);
		let vertex = |x, y| Vertex::new([x, y, 0.5], [0.25, 0.5]).with_normal([0.0, 0.6, 0.8]);
		let vertices = [vertex(-1., -1.), vertex(1., -1.), vertex(-1., 1.), vertex(1., 1.)];
		let mesh = VulkanMesh::new(instance, device, &vertices, &[0, 2, 1, 1, 2, 3]).unwrap();
		let target = ExposureTarget::new(
			instance, device, EXTENT, DISPLAY, vk::Format::UNDEFINED, false,
		).unwrap();
		let output = Readback::new(device);
		let view = FrameView {
			uniform: &uniform, region: CONTENT, editor: None, sky: None, shading: None,
			vertex_markers: false, normal_maps: true, local_shadow: None, exposure: None,
			atmosphere: None, atmosphere_transparent: false,
		};
		let mut frame = VulkanFrame::with_image_count(device, 1).unwrap();
		let created = || crate::metrics::snapshot(device.raw()).map(|m| m.totals.created_resources);
		let mut lights = LightingUniform::from_lights(&[]).unwrap();
		lights.set_ambient([1.0; 3]).unwrap();
		let table = programs();
		for shared in [&material, &pbr] {
			let quad = |x| RenderObject::new(
				&mesh, shared, ModelPushConstants::from_3d([x, 0., 0.], [0.; 3], [1. / 3., 1., 1.]),
			);
			assert_eq!(quad(0.).with_material_effect(u32::MAX).material_effect(), 0);
			let objects = [
				quad(-2. / 3.).with_saturation(0.).with_material_effect(1),
				quad(0.).with_material_effect(2),
				quad(2. / 3.).unlit().with_material_effect(1),
			];
			for time in [Some(0.25), Some(0.75), Some(4096.25), None] {
				let before = created();
				if let Some(seconds) = time {
					lights.set_surface_time_seconds(seconds);
					lights.set_material_effects(&table).unwrap();
					let mut invalid = table;
					invalid[0][1] = [0; 4];
					invalid[1][16] = [9, u32::MAX, 0, 0];
					assert!(lights.set_material_effects(&invalid).is_err());
				} else {
					lights.set_material_effects(&[]).unwrap();
				}
				camera.update_lighting(&lights).unwrap();
				frame.prepare_instances(device, &objects, &uniform).unwrap();
				assert_eq!(before, created());
				upload::submit(device, (), |_, raw, command| {
					camera.shadow_map().unwrap().record(command, None::<fn()>);
					camera.local_shadow_map().unwrap().record(command, None::<fn(u32)>);
					target.prepare_attachment(command);
					begin_color(raw, command, target.view(), [0., 0., 0., 1.]);
					unsafe {
						raw.cmd_set_scissor(command, 0, &[CONTENT]);
						raw.cmd_set_viewport(command, 0, &[vk::Viewport {
							x: CONTENT.offset.x as f32, y: CONTENT.offset.y as f32,
							width: CONTENT.extent.width as f32, height: CONTENT.extent.height as f32,
							min_depth: 0., max_depth: 1.,
						}]);
					}
					let previous = std::mem::replace(&mut frame.command_buffer, command);
					let before = created();
					let draws = frame.record_mesh_draws(
						&pipelines, camera.descriptor_set(), &objects, &view, DrawTarget::HdrWorld,
					);
					frame.command_buffer = previous;
					assert_eq!(before, created());
					assert_eq!((draws.draw_calls, draws.instanced_draw_calls), (2, 1));
					unsafe { raw.cmd_end_rendering(command) };
					let (meter, present) = target.inputs(
						ExposureSettings::Manual { compensation_ev: 0. }, CONTENT, 0., false,
					).unwrap();
					target.prepare_sample(command, meter);
					output.record(command, &target, present);
				}).unwrap();
				let pixels = output.pixels();
				let base = [0.5, 0.2158605, 0.0];
				let gray = 0.2126 * base[0] + 0.7152 * base[1];
				let weight = time.unwrap_or_default().fract() as f32;
				let invert = |c| c + (1.0 - 2.0 * c) * weight;
				let glow = if time.is_some() {
					let s = (0.25_f32 + 0.5 + (1.0 / 6.0) * 0.6).sin();
					[0., s * 0.25, s * 0.5]
				} else {
					emission
				};
				for (x, expected) in [
					(4, display(emission.map(|e| invert(gray) + e))),
					(6, display(std::array::from_fn(|i| base[i] + glow[i]))),
					(8, display(std::array::from_fn(|i| invert(base[i]) + emission[i]))),
				] {
					let start = (4 * EXTENT.width as usize + x) * 4;
					let actual = &pixels[start..start + 3];
					assert!(actual.iter().zip(expected).all(|(&a, b)| a.abs_diff(b) <= 2),
						"x={x} time={time:?} actual={actual:?} expected={expected:?}");
				}
			}
		}
	});
}
