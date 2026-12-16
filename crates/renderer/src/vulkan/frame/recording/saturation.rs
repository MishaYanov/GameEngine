//! Exercise the ordinary draw plan, shader inputs, and HDR composite without a window.

use std::sync::Arc;

use super::*;
use crate::vulkan::{
	CameraUniform, ExposureSettings, LightingUniform, MaterialSurface, PbrMaterialInput,
	PostProcessSettings, RestorationSphere, SurfaceControls, Vertex, VulkanMaterial, VulkanMaterialLayout,
	VulkanMesh, VulkanPbrBinding, VulkanTexture,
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
		let cutout = pbr.clone().with_surface(MaterialSurface {
			alpha_cutoff: Some(0.5),
			..Default::default()
		});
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
		// Under the identity camera, pixel (6, 4) is at (0, 1/6, 0.5), halfway
		// through the feather. Pixel (5, 4) on the same surface is outside.
		let soft = RestorationSphere {
			center: [0.0, 1.0 / 6.0, 0.625],
			radius: 0.25,
			feather: 0.25,
			weight: 1.0,
		};
		let hard = RestorationSphere {
			feather: 0.0,
			weight: 0.375,
			..soft
		};
		let empty: &[RestorationSphere] = &[];
		let forward = [soft, hard];
		let reverse = [hard, soft];
		for material in [&material, &pbr, &cutout] {
			let object = |x| {
				RenderObject::new(
					&mesh,
					material,
					ModelPushConstants::from_3d([x, 0.0, 0.0], [0.0; 3], [1.0 / 3.0, 1.0, 1.0]),
				)
			};
			assert_eq!(object(0.0).saturation(), 1.0);
			assert_eq!(object(0.0).restoration_weight(), 0.0);
			for invalid in [f32::NAN, f32::INFINITY, -0.1, 1.1] {
				assert_eq!(object(0.0).with_saturation(invalid).saturation(), 1.0);
				let invalid_weight = object(0.0).with_restoration_weight(invalid);
				assert_eq!(invalid_weight.restoration_weight(), 0.0);
			}
			// Colored ambient catches desaturation applied after lighting.
			for (saturation, ambient, global, spheres) in [
				(0.0, [1.0; 3], 1.0, empty),
				(0.5, [1.0; 3], 1.0, empty),
				(1.0, [1.0; 3], 1.0, empty),
				(0.0, [1.0; 3], 1.0, empty),
				(0.0, [0.8, 0.4, 0.2], 1.0, empty),
				(1.0, [1.0; 3], 0.0, forward.as_slice()),
				(1.0, [1.0; 3], 0.0, reverse.as_slice()),
				(0.5, [0.8, 0.4, 0.2], 0.25, forward.as_slice()),
				(1.0, [1.0; 3], 0.0, empty),
			] {
				let active = global != 1.0;
				let middle = if active { 1.0 } else { 0.0 };
				let middle_weight = if spheres.is_empty() { 0.0 } else { 0.125 };
				lighting.set_ambient(ambient).unwrap();
				lighting.set_restoration_spheres(spheres).unwrap();
				lighting.set_restoration_active(active);
				camera.update_lighting(&lighting).unwrap();
				let objects = [
					object(-2.0 / 3.0)
						.with_saturation(saturation)
						.with_restoration_weight(1.0),
					object(0.0)
						.with_saturation(middle)
						.with_restoration_weight(middle_weight),
					// A range forces a singleton with nonzero firstInstance.
					object(2.0 / 3.0)
						.with_index_range(0..mesh.index_count())
						.unwrap()
						.with_saturation(0.5)
						.with_restoration_weight(0.75)
						.with_tint([1.0, 1.0, 1.0, 0.25]),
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
					let profile = PostProcessSettings {
						saturation: global,
						..Default::default()
					};
					output.record(command, &target, present.with_post_process(profile));
				})
				.unwrap();
				let pixels = output.pixels();
				let overlay = (EXTENT.width as usize + 3) * 4;
				for (value, expected) in
					pixels[overlay..overlay + 4].iter().zip([64, 128, 191, 255])
				{
					assert!(value.abs_diff(expected) <= 1);
				}
				let center_weight = if spheres.is_empty() { 0.0 } else { 0.5 };
				for (x, amount, restore) in [
					(4, saturation, 1.0),
					(5, middle, middle_weight),
					(6, middle, center_weight),
					(8, 0.5, 0.75),
				] {
					let offset = (4 * EXTENT.width as usize + x) * 4;
					let actual = &pixels[offset..offset + 4];
					let expected = if x == 8 && material.surface().alpha_cutoff.is_some() {
						[0, 0, 0, 255]
					} else {
						expected_pixel(amount, ambient, global + (1.0 - global) * restore)
					};
					assert!(
						actual
							.iter()
							.zip(expected)
							.all(|(&a, b)| a.abs_diff(b) <= 2),
						"x={x} saturation={amount} global={global} restore={restore} actual={actual:?} expected={expected:?}"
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
				let amount = ((step + i) % 1_000) as f32 / 999.0;
				RenderObject::new(&mesh, &pbr, ModelPushConstants::identity())
					.with_saturation(amount)
					.with_material_effect(((step + i) % 9) as u32)
					.with_restoration_weight(((step + i * 3) % 1_000) as f32 / 999.0)
					.with_surface_controls(SurfaceControls {
						texture_contribution: amount,
						normal_strength: 2.0 * amount,
						emission_intensity: 16.0 * amount,
						dissolve: 1.0 - amount,
						transparency: 0.0,
						displacement: 2.0 * amount,
						reflection: amount,
						planar_reflection: 1.0 - amount,
					})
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

fn expected_pixel(saturation: f32, ambient: [f32; 3], grade: f32) -> [u8; 4] {
	// Red is scaled by the material. The green texel decodes from sRGB 128.
	let albedo = [0.5, 0.2158605, 0.0];
	let y = albedo[0] * 0.2126 + albedo[1] * 0.7152;
	let rgb = std::array::from_fn(|i| (y + saturation * (albedo[i] - y)) * ambient[i]);
	let mapped = tone_map(rgb, 0.0);
	let luma = mapped[0] * 0.2126 + mapped[1] * 0.7152 + mapped[2] * 0.0722;
	let [r, g, b] = mapped.map(|component| {
		let c = luma + grade * (component - luma);
		let display = if c <= 0.0031308 {
			c * 12.92
		} else {
			1.055 * c.powf(1.0 / 2.4) - 0.055
		};
		(display * 255.0).round() as u8
	});
	[r, g, b, 255]
}
