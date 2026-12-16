//! Exercise the ordinary draw plan, shader inputs, and HDR composite without a window.

use std::sync::Arc;

use super::*;
use crate::vulkan::{
	CameraUniform, ExposureSettings, LightingUniform, PbrMaterialInput, Vertex, VulkanMaterial,
	VulkanMaterialLayout, VulkanMesh, VulkanPbrBinding, VulkanTexture,
	exposure::{
		ExposureTarget, HDR_COLOR,
		tests::{CONTENT, DISPLAY, EXTENT, Readback, begin_color, with_validation},
	},
	exposure_reference::tone_map,
	pbr_material::PbrMaterialLayout,
	upload,
};

#[test]
#[ignore = "requires a Vulkan 1.3 GPU and validation-layer SDK"]
fn saturation_is_per_instance_before_lighting_and_reuses_the_warm_buffer() {
	with_validation(|instance, device| {
		let camera = VulkanCamera::new(instance, device).unwrap();
		let uniform = CameraUniform::from_view_projection(glam::Mat4::IDENTITY);
		camera.update(&uniform).unwrap();
		let mut lighting = LightingUniform::from_lights(&[]).unwrap();
		let layout = Arc::new(VulkanMaterialLayout::new(device.raw()).unwrap());
		let pbr_layout = Arc::new(PbrMaterialLayout::new(device.raw()).unwrap());
		let mut pipelines = VulkanMaterialPipelines::new_hdr_world(
			device.raw(),
			HDR_COLOR,
			vk::Format::UNDEFINED,
			camera.descriptor_set_layout(),
			layout.raw(),
		)
		.unwrap();
		pipelines
			.prepare_pbr(
				device.raw(),
				camera.descriptor_set_layout(),
				layout.raw(),
				pbr_layout.raw(),
			)
			.unwrap();
		let base = Arc::new(
			VulkanTexture::from_rgba8(instance, device, layout, 1, 1, &[255, 128, 0, 255]).unwrap(),
		);
		let binding = VulkanPbrBinding::new(
			instance,
			device,
			pbr_layout,
			&base,
			None,
			PbrMaterialInput {
				metallic_factor: 0.0,
				..Default::default()
			},
		)
		.unwrap();
		let material = VulkanMaterial::new(base, true, [0.5, 1.0, 1.0, 1.0]);
		let pbr = material.clone().with_pbr_binding(binding);
		let vertices = [
			Vertex::new([-1.0, -1.0, 0.5], [0.0, 0.0]),
			Vertex::new([1.0, -1.0, 0.5], [1.0, 0.0]),
			Vertex::new([-1.0, 1.0, 0.5], [0.0, 1.0]),
			Vertex::new([1.0, 1.0, 0.5], [1.0, 1.0]),
		];
		let mesh = VulkanMesh::new(instance, device, &vertices, &[0, 1, 2, 2, 1, 3]).unwrap();
		let target = ExposureTarget::new(
			instance,
			device,
			EXTENT,
			DISPLAY,
			vk::Format::UNDEFINED,
			false,
		)
		.unwrap();
		let output = Readback::new(device);
		let view = FrameView {
			uniform: &uniform,
			region: CONTENT,
			editor: None,
			sky: None,
			shading: None,
			vertex_markers: false,
			normal_maps: true,
			local_shadow: None,
			exposure: None,
			atmosphere: None,
			atmosphere_transparent: false,
		};
		let mut frame = VulkanFrame::with_image_count(device, 1).unwrap();
		let buffer = frame.instances.as_ref().unwrap().buffer.raw();
		let created = || crate::metrics::snapshot(device.raw()).map(|m| m.totals.created_resources);
		for material in [&material, &pbr] {
			let object = |x| {
				RenderObject::new(
					&mesh,
					material,
					ModelPushConstants::from_3d([x, 0.0, 0.0], [0.0; 3], [1.0 / 3.0, 1.0, 1.0]),
				)
			};
			assert_eq!(object(0.0).saturation(), 1.0);
			for invalid in [f32::NAN, f32::INFINITY, -0.1, 1.1] {
				assert_eq!(object(0.0).with_saturation(invalid).saturation(), 1.0);
			}
			// Colored ambient catches desaturation applied after lighting.
			for (saturation, ambient) in [
				(0.0, [1.0; 3]),
				(0.5, [1.0; 3]),
				(1.0, [1.0; 3]),
				(0.0, [1.0; 3]),
				(0.0, [0.8, 0.4, 0.2]),
			] {
				lighting.set_ambient(ambient).unwrap();
				camera.update_lighting(&lighting).unwrap();
				let objects = [
					object(-2.0 / 3.0).with_saturation(saturation),
					object(0.0).with_saturation(0.0),
					// A range forces a singleton with nonzero firstInstance.
					object(2.0 / 3.0)
						.with_index_range(0..mesh.index_count())
						.unwrap()
						.with_saturation(0.5),
				];
				let before = created();
				frame.prepare_instances(device, &objects, &uniform).unwrap();
				assert_eq!(frame.instances.as_ref().unwrap().buffer.raw(), buffer);
				assert_eq!(created(), before);
				upload::submit(device, (), |_, raw, command| {
					camera.shadow_map().unwrap().record(command, None::<fn()>);
					camera
						.local_shadow_map()
						.unwrap()
						.record(command, None::<fn(u32)>);
					target.prepare_attachment(command);
					begin_color(raw, command, target.view(), [0.0, 0.0, 0.0, 1.0]);
					unsafe {
						raw.cmd_set_scissor(command, 0, &[CONTENT]);
						raw.cmd_set_viewport(
							command,
							0,
							&[vk::Viewport {
								x: CONTENT.offset.x as f32,
								y: CONTENT.offset.y as f32,
								width: CONTENT.extent.width as f32,
								height: CONTENT.extent.height as f32,
								min_depth: 0.0,
								max_depth: 1.0,
							}],
						);
					}
					let previous = std::mem::replace(&mut frame.command_buffer, command);
					let before = created();
					let metrics = frame.record_mesh_draws(
						&pipelines,
						camera.descriptor_set(),
						&objects,
						&view,
						DrawTarget::HdrWorld,
					);
					frame.command_buffer = previous;
					assert_eq!(created(), before);
					assert_eq!((metrics.draw_calls, metrics.instanced_draw_calls), (2, 1));
					assert_eq!(
						metrics.pbr_draw_calls,
						if material.pbr_binding().is_some() {
							2
						} else {
							0
						}
					);
					unsafe { raw.cmd_end_rendering(command) };
					let (meter, present) = target
						.inputs(
							ExposureSettings::Manual {
								compensation_ev: 0.0,
							},
							CONTENT,
							0.0,
							false,
						)
						.unwrap();
					target.prepare_sample(command, meter);
					output.record(command, &target, present);
				})
				.unwrap();
				let pixels = output.pixels();
				let overlay = (EXTENT.width as usize + 3) * 4;
				for (value, expected) in
					pixels[overlay..overlay + 4].iter().zip([64, 128, 191, 255])
				{
					assert!(value.abs_diff(expected) <= 1);
				}
				for (x, amount) in [(4, saturation), (6, 0.0), (8, 0.5)] {
					let offset = (4 * EXTENT.width as usize + x) * 4;
					let actual = &pixels[offset..offset + 4];
					let expected = expected_pixel(amount, ambient);
					assert!(
						actual
							.iter()
							.zip(expected)
							.all(|(&a, b)| a.abs_diff(b) <= 2),
						"x={x} saturation={amount} actual={actual:?} expected={expected:?}"
					);
				}
			}
		}

		// Warm once at 1,000 instances, then vary every value across the shared draw.
		let mut wave = Vec::with_capacity(1_000);
		let mut warm = None;
		for step in 0..8 {
			wave.clear();
			wave.extend((0..1_000).map(|i| {
				RenderObject::new(&mesh, &pbr, ModelPushConstants::identity())
					.with_saturation(((step + i) % 1_000) as f32 / 999.0)
			}));
			frame.prepare_instances(device, &wave, &uniform).unwrap();
			let storage = frame.instances.as_ref().unwrap();
			assert_eq!(storage.batches.len(), 1);
			assert_eq!(storage.batches[0].count, 1_000);
			let allocation = (storage.buffer.raw(), storage.data.as_ptr(), created());
			assert_eq!(allocation, *warm.get_or_insert(allocation));
		}
	});
}

fn expected_pixel(saturation: f32, ambient: [f32; 3]) -> [u8; 4] {
	// Red is scaled by the material. The green texel decodes from sRGB 128.
	let albedo = [0.5, 0.2158605, 0.0];
	let y = albedo[0] * 0.2126 + albedo[1] * 0.7152;
	let rgb = std::array::from_fn(|i| (y + saturation * (albedo[i] - y)) * ambient[i]);
	let [r, g, b] = tone_map(rgb, 0.0).map(|c| {
		let display = if c <= 0.0031308 {
			c * 12.92
		} else {
			1.055 * c.powf(1.0 / 2.4) - 0.055
		};
		(display * 255.0).round() as u8
	});
	[r, g, b, 255]
}
