use super::*;

#[test]
#[ignore = "requires a Vulkan 1.3 GPU and validation-layer SDK"]
fn volumetric_compute_and_depth_aware_resolve_change_real_hdr_pixels() {
	use crate::vulkan::{
		VolumetricFog, VolumetricQuality, VulkanCamera, VulkanDepthBuffer,
		atmosphere::AtmosphereTarget,
		atmosphere_reference::{AtmosphereSun, AtmosphereUniform},
	};
	use glam::Mat4;

	let low_wall = vk::Rect2D {
		offset: CONTENT.offset,
		extent: vk::Extent2D {
			width: 3,
			height: CONTENT.extent.height,
		},
	};
	let color = [0.02, 0.02, 0.02, 1.0];
	let depth_layout = vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL;
	with_validation(|instance, device| {
		assert!(
			AtmosphereTarget::verify_support(
				instance,
				device,
				vk::Extent2D {
					width: u32::MAX,
					height: 1
				}
			)
			.is_err()
		);
		AtmosphereTarget::verify_support(instance, device, EXTENT).unwrap();
		let depth = VulkanDepthBuffer::sampled(instance, device, EXTENT, VulkanDepthBuffer::FORMAT)
			.unwrap();
		let camera = VulkanCamera::new(instance, device).unwrap();
		let fog = AtmosphereTarget::new(
			instance,
			device,
			&depth,
			camera.shadow_map().unwrap().descriptor(),
		)
		.unwrap();
		let target = ExposureTarget::new(
			instance,
			device,
			EXTENT,
			DISPLAY,
			vk::Format::UNDEFINED,
			false,
		)
		.unwrap();
		let mut resources = (target, Readback::new(device), camera, fog, depth);
		let region = [
			CONTENT.offset.x,
			CONTENT.offset.y,
			CONTENT.extent.width as i32,
			CONTENT.extent.height as i32,
		];
		let mut low_lit = None;
		for (quality, density, blocker) in [
			(VolumetricQuality::Low, 0.8, false),
			(VolumetricQuality::High, 0.8, false),
			(VolumetricQuality::High, 0.8, true),
			(VolumetricQuality::High, 0.0, false),
		] {
			let profile = VolumetricFog {
				tint_linear: [1.0, 0.5, 0.2],
				density,
				height_falloff: 0.0,
				base_height: 0.0,
				start_distance: 0.1,
				end_distance: 0.9,
				scattering_intensity: 0.9,
				phase_anisotropy: 0.0,
				quality,
			};
			let sun = AtmosphereSun {
				radiance: [2.0; 3],
				direction: [0.0, 0.0, -1.0],
				shadow_projection: blocker.then_some(Mat4::IDENTITY),
			};
			let uniform =
				AtmosphereUniform::new(profile, Mat4::IDENTITY, region, [0.2; 3], Some(sun))
					.unwrap();
			resources.3.collect_timing().unwrap();
			resources.3.update_uniform(&uniform).unwrap();
			resources = upload::submit(
				device,
				resources,
				|(target, output, camera, fog, depth), raw, command| {
					let shadow = camera.shadow_map().unwrap();
					shadow.record_for_stages(
						command,
						vk::PipelineStageFlags::COMPUTE_SHADER,
						Some(|| {
							let rect = vk::Rect2D {
								extent: shadow.extent(),
								..Default::default()
							};
							unsafe {
								raw.cmd_clear_attachments(
									command,
									&[depth_clear(0.0)],
									&[vk::ClearRect::default().rect(rect).layer_count(1)],
								);
							}
						}),
					);
					let depth_write = vk::ImageMemoryBarrier::default()
						.image(depth.image())
						.new_layout(depth_layout)
						.src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
						.dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
						.dst_access_mask(vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE)
						.subresource_range(
							vk::ImageSubresourceRange::default()
								.aspect_mask(vk::ImageAspectFlags::DEPTH)
								.level_count(1)
								.layer_count(1),
						);
					let color_attachment = vk::RenderingAttachmentInfo::default()
						.image_view(target.view())
						.image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
						.load_op(vk::AttachmentLoadOp::CLEAR)
						.store_op(vk::AttachmentStoreOp::STORE)
						.clear_value(clear_value(color));
					let colors = [color_attachment];
					let depth_attachment = vk::RenderingAttachmentInfo::default()
						.image_view(depth.view())
						.image_layout(depth_layout)
						.load_op(vk::AttachmentLoadOp::CLEAR)
						.store_op(vk::AttachmentStoreOp::STORE)
						.clear_value(depth_clear(1.0).clear_value);
					target.prepare_attachment(command);
					unsafe {
						raw.cmd_pipeline_barrier(
							command,
							vk::PipelineStageFlags::TOP_OF_PIPE,
							vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
								| vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
							vk::DependencyFlags::empty(),
							&[],
							&[],
							&[depth_write],
						);
						raw.cmd_begin_rendering(
							command,
							&vk::RenderingInfo::default()
								.render_area(SURFACE)
								.layer_count(1)
								.color_attachments(&colors)
								.depth_attachment(&depth_attachment),
						);
						raw.cmd_clear_attachments(
							command,
							&[depth_clear(0.25)],
							&[vk::ClearRect::default().rect(low_wall).layer_count(1)],
						);
						raw.cmd_end_rendering(command);
						raw.cmd_set_scissor(command, 0, &[CONTENT]);
						raw.cmd_set_viewport(
							command,
							0,
							&[vk::Viewport {
								x: CONTENT.offset.x as f32,
								y: CONTENT.offset.y as f32,
								width: CONTENT.extent.width as f32,
								height: CONTENT.extent.height as f32,
								max_depth: 1.0,
								..Default::default()
							}],
						);
					}
					fog.record_integrate(command, depth, CONTENT.extent);
					fog.record_resolve(command, color_attachment, CONTENT);
					fog.resume_depth(command, depth.image());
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
					output.record(command, target, present);
				},
			)
			.unwrap();
			resources.3.mark_submitted();
			let pixels = resources.1.pixels();
			let fetch = |x: usize, y: usize| pixels[(y * EXTENT.width as usize + x) * 4];
			let lit = fetch(8, 4);
			let nearby = fetch(5, 4);
			if density == 0.0 {
				assert_eq!(
					nearby, lit,
					"A zero-density volume leaves the opaque radiance identical"
				);
			} else if blocker {
				assert!(
					lit + 7 < low_lit.unwrap(),
					"Shadow visibility changes in-scattered radiance"
				);
			} else {
				assert!(
					nearby + 15 < lit,
					"The fog is capped by opaque depth at a wall edge: {nearby} / {lit}"
				);
				assert!(
					nearby.abs_diff(fetch(4, 4)) <= 2,
					"The resolve does not bleed far fog over a thin depth edge"
				);
				assert_eq!(
					lit,
					*low_lit.get_or_insert(lit),
					"Both quality levels solve constant source and density"
				);
			}
			assert_eq!(fetch(0, 0), 0, "The viewport bars are untouched");
			assert_eq!(
				fetch(CONTENT.offset.x as usize, CONTENT.offset.y as usize),
				64,
				"HUD is composited after exposure"
			);
		}
		resources.3.collect_timing().unwrap();
		assert!(resources.3.allocation_bytes() > 0);
		if device.timestamp_properties().is_some() {
			assert!(resources.3.integration_ms().is_some_and(|ms| ms >= 0.0));
			assert!(resources.3.resolve_ms().is_some_and(|ms| ms >= 0.0));
		}
	});
}

fn depth_clear(depth: f32) -> vk::ClearAttachment {
	vk::ClearAttachment::default()
		.aspect_mask(vk::ImageAspectFlags::DEPTH)
		.clear_value(vk::ClearValue {
			depth_stencil: vk::ClearDepthStencilValue { depth, stencil: 0 },
		})
}
