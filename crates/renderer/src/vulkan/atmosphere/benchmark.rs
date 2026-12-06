use ash::vk;
use glam::{
	Vec3,
	camera::rh::{proj::vulkan::orthographic, view::look_to_mat4},
};

use super::*;
use crate::vulkan::{
	ExposureSettings, VolumetricQuality, VulkanCamera, VulkanInstance,
	atmosphere_reference::AtmosphereSun, exposure::ExposureTarget, upload,
};

const EXTENT: vk::Extent2D = vk::Extent2D {
	width: 1280,
	height: 720,
};
const REGION: vk::Rect2D = vk::Rect2D {
	offset: vk::Offset2D { x: 0, y: 0 },
	extent: EXTENT,
};
const FRAMES: usize = 65;
const WARMUP: usize = 10;

#[test]
#[ignore = "opt-in headless Vulkan pass timing on a 1280×720 synthetic depth scene"]
fn atmosphere_timing_by_quality_at_720p() {
	let instance = VulkanInstance::new().unwrap();
	let raw = instance.raw();
	let device = VulkanDevice::rendering_for_test(raw).unwrap();
	AtmosphereTarget::verify_support(raw, &device, EXTENT).unwrap();
	let depth =
		VulkanDepthBuffer::sampled(raw, &device, EXTENT, VulkanDepthBuffer::FORMAT).unwrap();
	let camera = VulkanCamera::new(raw, &device).unwrap();
	let target = ExposureTarget::new(
		raw,
		&device,
		EXTENT,
		vk::Format::R8G8B8A8_UNORM,
		VulkanDepthBuffer::FORMAT,
		false,
	)
	.unwrap();
	let fog = AtmosphereTarget::new(
		raw,
		&device,
		&depth,
		camera.shadow_map().unwrap().descriptor(),
	)
	.unwrap();
	let mut resources = (target, camera, fog, depth);
	let mut print = Vec::new();
	let properties = unsafe { raw.get_physical_device_properties(device.physical_device()) };
	let gpu_name = unsafe { std::ffi::CStr::from_ptr(properties.device_name.as_ptr()) };
	let profile = VolumetricFog {
		tint_linear: [0.6, 0.73, 0.81],
		density: 0.3,
		height_falloff: 0.5,
		base_height: 2.0,
		start_distance: 0.1,
		end_distance: 15.0,
		scattering_intensity: 0.9,
		phase_anisotropy: 0.45,
		quality: VolumetricQuality::Low,
	};
	// Use two receiver distances and an initialized, sampled directional map.
	let camera_matrix = orthographic(-8.0, 8.0, -4.5, 4.5, 0.1, 40.0);
	let rotation = look_to_mat4(
		Vec3::new(0.0, 4.0, 4.0),
		Vec3::new(0.0, -1.0, -1.0).normalize(),
		Vec3::Y,
	);
	let shadow_matrix = orthographic(-12.0, 12.0, -12.0, 12.0, -10.0, 24.0) * rotation;
	let sun = AtmosphereSun {
		radiance: [2.0; 3],
		direction: [0.0, -1.0, -1.0],
		shadow_projection: Some(shadow_matrix),
	};
	for quality in [VolumetricQuality::Low, VolumetricQuality::High] {
		let uniform = AtmosphereUniform::new(
			VolumetricFog { quality, ..profile },
			camera_matrix,
			[0, 0, EXTENT.width as i32, EXTENT.height as i32],
			[0.2; 3],
			Some(sun),
		)
		.unwrap();
		resources.2.update_uniform(&uniform).unwrap();
		let mut integration = Vec::new();
		let mut resolve = Vec::new();
		for frame in 0..FRAMES {
			resources = upload::submit(
				&device,
				resources,
				|(target, camera, fog, depth), device, command| {
					if frame == 0 {
						camera.shadow_map().unwrap().record_for_stages(
							command,
							COMPUTE,
							Some(|| {}),
						);
					}
					target.prepare_attachment(command);
					prepare_depth_and_hdr(device, command, target, depth);
					fog.record_integrate(command, depth, EXTENT);
					let color = vk::RenderingAttachmentInfo::default()
						.image_view(target.view())
						.image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
						.store_op(vk::AttachmentStoreOp::STORE);
					fog.record_resolve(command, color, REGION);
					fog.resume_depth(command, depth.image());
					// Preserve the same final HDR transition as the normal exposure path.
					let (meter, _) = target
						.inputs(
							ExposureSettings::Manual {
								compensation_ev: 0.0,
							},
							REGION,
							0.0,
							false,
						)
						.unwrap();
					target.prepare_sample(command, meter);
				},
			)
			.unwrap();
			resources.2.mark_submitted();
			resources.2.collect_timing().unwrap();
			if frame >= WARMUP {
				integration.push(
					resources
						.2
						.integration_ms()
						.expect("GPU supports pass timestamps"),
				);
				resolve.push(
					resources
						.2
						.resolve_ms()
						.expect("GPU supports pass timestamps"),
				);
			}
		}
		integration.sort_by(f64::total_cmp);
		resolve.sort_by(f64::total_cmp);
		let p95 = (integration.len() * 95).div_ceil(100) - 1;
		print.push((
			quality,
			integration[p95],
			resolve[p95],
			resources.2.allocation_bytes(),
		));
	}
	for (quality, integrate, resolve, allocated) in print {
		println!(
			"{gpu_name:?} {quality:?} 1280x720, fog 640x360, {allocated} intermediate bytes, {FRAMES} frames/{WARMUP} warm, integrate p95 {integrate:.4} ms, resolve p95 {resolve:.4} ms"
		);
	}
}

fn prepare_depth_and_hdr(
	device: &Device,
	command: vk::CommandBuffer,
	target: &ExposureTarget,
	depth: &VulkanDepthBuffer,
) {
	let to_attachment = depth_barrier(depth.image())
		.new_layout(DEPTH_ATTACHMENT)
		.dst_access_mask(DEPTH_WRITE);
	let colors = [vk::RenderingAttachmentInfo::default()
		.image_view(target.view())
		.image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
		.load_op(vk::AttachmentLoadOp::CLEAR)
		.store_op(vk::AttachmentStoreOp::STORE)
		.clear_value(vk::ClearValue {
			color: vk::ClearColorValue {
				float32: [0.25, 0.3, 0.32, 1.0],
			},
		})];
	let clear_depth = |depth| vk::ClearValue {
		depth_stencil: vk::ClearDepthStencilValue { depth, stencil: 0 },
	};
	let attachment = vk::RenderingAttachmentInfo::default()
		.image_view(depth.view())
		.image_layout(DEPTH_ATTACHMENT)
		.load_op(vk::AttachmentLoadOp::CLEAR)
		.store_op(vk::AttachmentStoreOp::STORE)
		.clear_value(clear_depth(1.0));
	let half_rect = vk::Rect2D {
		extent: vk::Extent2D {
			width: EXTENT.width / 2,
			height: EXTENT.height,
		},
		..REGION
	};
	let clear = [vk::ClearAttachment::default()
		.aspect_mask(vk::ImageAspectFlags::DEPTH)
		.clear_value(clear_depth(0.16))];
	let rectangles = [vk::ClearRect::default().rect(half_rect).layer_count(1)];
	let viewport = vk::Viewport {
		width: EXTENT.width as f32,
		height: EXTENT.height as f32,
		max_depth: 1.0,
		..Default::default()
	};
	unsafe {
		device.cmd_pipeline_barrier(
			command,
			vk::PipelineStageFlags::TOP_OF_PIPE,
			DEPTH_TESTS,
			vk::DependencyFlags::empty(),
			&[],
			&[],
			&[to_attachment],
		);
		device.cmd_begin_rendering(
			command,
			&vk::RenderingInfo::default()
				.render_area(REGION)
				.layer_count(1)
				.color_attachments(&colors)
				.depth_attachment(&attachment),
		);
		device.cmd_clear_attachments(command, &clear, &rectangles);
		device.cmd_end_rendering(command);
		device.cmd_set_scissor(command, 0, &[REGION]);
		device.cmd_set_viewport(command, 0, &[viewport]);
	}
}
