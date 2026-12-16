use std::{
	ffi::CStr,
	sync::atomic::{AtomicUsize, Ordering},
};

use super::*;
mod atmosphere;
mod post_process;
use crate::vulkan::{AdaptiveExposure, VulkanInstance, upload};

pub(in crate::vulkan) const DISPLAY: vk::Format = vk::Format::R8G8B8A8_UNORM;
pub(in crate::vulkan) const EXTENT: vk::Extent2D = vk::Extent2D {
	width: 12,
	height: 8,
};
const SURFACE: vk::Rect2D = vk::Rect2D {
	offset: vk::Offset2D { x: 0, y: 0 },
	extent: EXTENT,
};
pub(in crate::vulkan) const CONTENT: vk::Rect2D = vk::Rect2D {
	offset: vk::Offset2D { x: 3, y: 1 },
	extent: vk::Extent2D {
		width: 7,
		height: 6,
	},
};
const OVERLAY: vk::Rect2D = vk::Rect2D {
	offset: CONTENT.offset,
	extent: vk::Extent2D {
		width: 1,
		height: 1,
	},
};
const BYTE_COUNT: usize = EXTENT.width as usize * EXTENT.height as usize * 4;

pub(in crate::vulkan) struct Readback {
	device: Device,
	image: vk::Image,
	image_memory: vk::DeviceMemory,
	view: vk::ImageView,
	buffer: vk::Buffer,
	buffer_memory: vk::DeviceMemory,
}

impl Readback {
	pub(in crate::vulkan) fn new(device: &VulkanDevice) -> Self {
		let raw = device.raw();
		let image = unsafe {
			raw.create_image(
				&vk::ImageCreateInfo::default()
					.image_type(vk::ImageType::TYPE_2D)
					.format(DISPLAY)
					.extent(vk::Extent3D {
						width: EXTENT.width,
						height: EXTENT.height,
						depth: 1,
					})
					.mip_levels(1)
					.array_layers(1)
					.samples(vk::SampleCountFlags::TYPE_1)
					.usage(
						vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC,
					),
				None,
			)
		}
		.unwrap();
		let buffer = unsafe {
			raw.create_buffer(
				&vk::BufferCreateInfo::default()
					.size(BYTE_COUNT as u64)
					.usage(vk::BufferUsageFlags::TRANSFER_DST),
				None,
			)
		}
		.unwrap();
		let allocation = |requirements: vk::MemoryRequirements, flags| {
			let properties = device.memory_properties();
			let index = (0..properties.memory_type_count)
				.find(|&index| {
					requirements.memory_type_bits & (1 << index) != 0
						&& properties.memory_types[index as usize]
							.property_flags
							.contains(flags)
				})
				.unwrap();
			unsafe {
				raw.allocate_memory(
					&vk::MemoryAllocateInfo::default()
						.allocation_size(requirements.size)
						.memory_type_index(index),
					None,
				)
			}
			.unwrap()
		};
		let image_memory = allocation(
			unsafe { raw.get_image_memory_requirements(image) },
			vk::MemoryPropertyFlags::DEVICE_LOCAL,
		);
		let buffer_memory = allocation(
			unsafe { raw.get_buffer_memory_requirements(buffer) },
			vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
		);
		unsafe { raw.bind_image_memory(image, image_memory, 0) }.unwrap();
		unsafe { raw.bind_buffer_memory(buffer, buffer_memory, 0) }.unwrap();
		let view = unsafe {
			raw.create_image_view(
				&vk::ImageViewCreateInfo::default()
					.image(image)
					.view_type(vk::ImageViewType::TYPE_2D)
					.format(DISPLAY)
					.subresource_range(color_range()),
				None,
			)
		}
		.unwrap();
		Self {
			device: raw.clone(),
			image,
			image_memory,
			view,
			buffer,
			buffer_memory,
		}
	}

	pub(in crate::vulkan) fn record(
		&self,
		command: vk::CommandBuffer,
		target: &ExposureTarget,
		present: PresentPush,
	) {
		let barrier = vk::ImageMemoryBarrier::default()
			.image(self.image)
			.subresource_range(color_range())
			.src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
			.dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED);
		let prepare = barrier
			.old_layout(vk::ImageLayout::UNDEFINED)
			.new_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
			.dst_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE);
		let copy = barrier
			.old_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
			.new_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
			.src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
			.dst_access_mask(vk::AccessFlags::TRANSFER_READ);
		unsafe {
			self.device.cmd_pipeline_barrier(
				command,
				vk::PipelineStageFlags::TOP_OF_PIPE,
				vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
				vk::DependencyFlags::empty(),
				&[],
				&[],
				&[prepare],
			);
			begin_color(&self.device, command, self.view, [0.0, 0.0, 0.0, 1.0]);
			self.device.cmd_set_scissor(command, 0, &[CONTENT]);
			self.device.cmd_set_viewport(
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
			target.record_present(command, present);
			clear_rect(&self.device, command, OVERLAY, [0.25, 0.5, 0.75, 1.0]);
			self.device.cmd_end_rendering(command);
			self.device.cmd_pipeline_barrier(
				command,
				vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
				vk::PipelineStageFlags::TRANSFER,
				vk::DependencyFlags::empty(),
				&[],
				&[],
				&[copy],
			);
			self.device.cmd_copy_image_to_buffer(
				command,
				self.image,
				vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
				self.buffer,
				&[vk::BufferImageCopy::default()
					.image_subresource(
						vk::ImageSubresourceLayers::default()
							.aspect_mask(vk::ImageAspectFlags::COLOR)
							.layer_count(1),
					)
					.image_extent(vk::Extent3D {
						width: EXTENT.width,
						height: EXTENT.height,
						depth: 1,
					})],
			);
		}
	}

	pub(in crate::vulkan) fn pixels(&self) -> [u8; BYTE_COUNT] {
		unsafe {
			let ptr = self
				.device
				.map_memory(
					self.buffer_memory,
					0,
					BYTE_COUNT as u64,
					vk::MemoryMapFlags::empty(),
				)
				.unwrap();
			let pixels = ptr.cast::<[u8; BYTE_COUNT]>().read();
			self.device.unmap_memory(self.buffer_memory);
			pixels
		}
	}
}

impl Drop for Readback {
	fn drop(&mut self) {
		unsafe {
			self.device.destroy_buffer(self.buffer, None);
			self.device.free_memory(self.buffer_memory, None);
			self.device.destroy_image_view(self.view, None);
			self.device.destroy_image(self.image, None);
			self.device.free_memory(self.image_memory, None);
		}
	}
}

fn clear_value(float32: [f32; 4]) -> vk::ClearValue {
	vk::ClearValue {
		color: vk::ClearColorValue { float32 },
	}
}

pub(in crate::vulkan) fn begin_color(
	device: &Device,
	command: vk::CommandBuffer,
	view: vk::ImageView,
	color: [f32; 4],
) {
	let attachments = [vk::RenderingAttachmentInfo::default()
		.image_view(view)
		.image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
		.load_op(vk::AttachmentLoadOp::CLEAR)
		.store_op(vk::AttachmentStoreOp::STORE)
		.clear_value(clear_value(color))];
	unsafe {
		device.cmd_begin_rendering(
			command,
			&vk::RenderingInfo::default()
				.render_area(SURFACE)
				.layer_count(1)
				.color_attachments(&attachments),
		)
	};
}

fn clear_rect(device: &Device, command: vk::CommandBuffer, rect: vk::Rect2D, color: [f32; 4]) {
	let attachment = vk::ClearAttachment::default()
		.aspect_mask(vk::ImageAspectFlags::COLOR)
		.clear_value(clear_value(color));
	unsafe {
		device.cmd_clear_attachments(
			command,
			&[attachment],
			&[vk::ClearRect::default().rect(rect).layer_count(1)],
		)
	};
}

pub(in crate::vulkan) fn with_validation(test: impl FnOnce(&Instance, &VulkanDevice)) {
	unsafe extern "system" fn report(
		_: vk::DebugUtilsMessageSeverityFlagsEXT,
		_: vk::DebugUtilsMessageTypeFlagsEXT,
		data: *const vk::DebugUtilsMessengerCallbackDataEXT<'_>,
		user: *mut std::ffi::c_void,
	) -> vk::Bool32 {
		if let Some(data) = unsafe { data.as_ref() } {
			eprintln!("{:?}", unsafe { CStr::from_ptr(data.p_message) });
			if let Some(errors) = unsafe { user.cast::<AtomicUsize>().as_ref() } {
				errors.fetch_add(1, Ordering::Relaxed);
			}
		}
		vk::FALSE
	}
	let instance = VulkanInstance::new().unwrap();
	let raw_instance = instance.raw();
	let debug = ash::ext::debug_utils::Instance::new(instance.entry(), raw_instance);
	let mut errors = AtomicUsize::new(0);
	let messenger = unsafe {
		debug.create_debug_utils_messenger(
			&vk::DebugUtilsMessengerCreateInfoEXT::default()
				.message_severity(vk::DebugUtilsMessageSeverityFlagsEXT::ERROR)
				.user_data((&mut errors as *mut AtomicUsize).cast())
				.message_type(vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION)
				.pfn_user_callback(Some(report)),
			None,
		)
	}
	.unwrap();
	let messenger = crate::vulkan::rollback::Rollback::new(messenger, |messenger| unsafe {
		debug.destroy_debug_utils_messenger(messenger, None);
	});
	{
		let device = VulkanDevice::rendering_for_test(raw_instance).unwrap();
		test(raw_instance, &device);
	}
	drop(messenger);
	assert_eq!(errors.load(Ordering::Relaxed), 0);
}

#[test]
#[ignore = "requires a Vulkan 1.3 GPU and validation-layer SDK"]
fn hdr_manual_and_adaptive_composite_matches_display_pixels() {
	with_validation(|raw_instance, device| {
		assert!(
			ExposureTarget::new(
				raw_instance,
				&device,
				EXTENT,
				HDR_COLOR,
				vk::Format::UNDEFINED,
				false
			)
			.is_err()
		);
		let target = ExposureTarget::new(
			raw_instance,
			&device,
			EXTENT,
			DISPLAY,
			vk::Format::UNDEFINED,
			true,
		)
		.unwrap();
		let mut resources = (target, Readback::new(&device));
		let adaptive = ExposureSettings::Adaptive(AdaptiveExposure {
			compensation_ev: 0.0,
			minimum_ev: -5.0,
			maximum_ev: 5.0,
			brighten_seconds: 1.0,
			darken_seconds: 0.5,
		});
		let mut overlay_color = None;
		for (mode, reset, value, ev) in [
			(
				ExposureSettings::Manual {
					compensation_ev: -2.0,
				},
				false,
				4.0,
				-2.0,
			),
			(
				ExposureSettings::Manual {
					compensation_ev: 0.0,
				},
				false,
				4.0,
				0.0,
			),
			(adaptive, true, 4.0, 0.0),
			(
				adaptive,
				false,
				0.03125,
				(0.18_f32 / 0.03125).log2() * (1.0 - (-0.25_f32).exp()),
			),
			(adaptive, true, 4.0, 0.0),
			(
				adaptive,
				false,
				4.0,
				(0.18_f32 / 4.0).log2() * (1.0 - (-0.5_f32).exp()),
			),
		] {
			resources = upload::submit(&device, resources, |(target, output), raw, command| {
				target.prepare_attachment(command);
				begin_color(raw, command, target.view(), [64.0, 64.0, 64.0, 1.0]);
				clear_rect(raw, command, CONTENT, [value, value, value, 1.0]);
				unsafe { raw.cmd_end_rendering(command) };
				let (meter, present) = target.inputs(mode, CONTENT, 0.25, reset).unwrap();
				target.prepare_sample(command, meter);
				output.record(command, target, present);
			})
			.unwrap();
			let pixels = resources.1.pixels();
			let pixel = |x, y| {
				&pixels
					[(y * EXTENT.width as usize + x) * 4..(y * EXTENT.width as usize + x) * 4 + 4]
			};
			let radiance = value * ev.exp2();
			let tone = radiance / (1.0 + radiance);
			let expected = if tone <= 0.0031308 {
				tone * 12.92
			} else {
				1.055 * tone.powf(1.0 / 2.4) - 0.055
			};
			let expected = (255.0 * expected).round() as u8;
			let actual = pixel(8, 4);
			for channel in &actual[..3] {
				assert!(
					channel.abs_diff(expected) <= 1,
					"{mode:?}, EV={ev} actual={actual:?} expected={expected}"
				);
			}
			assert_eq!(pixel(0, 0), &[0, 0, 0, 255]);
			let overlay = <[u8; 4]>::try_from(pixel(3, 1)).unwrap();
			for (actual, expected) in overlay.into_iter().zip([64, 128, 191, 255]) {
				assert!(actual.abs_diff(expected) <= 1);
			}
			assert_eq!(overlay, *overlay_color.get_or_insert(overlay));
		}
	});
}

#[test]
#[ignore = "requires a Vulkan 1.3 GPU and validation-layer SDK"]
fn uploaded_probe_grid_changes_mesh_indirect_lighting_in_the_hdr_pass() {
	use crate::vulkan::{
		CameraUniform, LightingUniform, ModelPushConstants, ProbeGridInput, RenderObject, Vertex,
		VulkanCamera, VulkanGraphicsPipeline, VulkanMaterial, VulkanMaterialLayout, VulkanMesh,
		VulkanTexture, instancing::InstanceData,
	};
	use std::sync::Arc;
	with_validation(|instance, device| {
		let camera = VulkanCamera::new(instance, device).unwrap();
		camera
			.update(&CameraUniform::from_view_projection(glam::Mat4::IDENTITY))
			.unwrap();
		let layout = Arc::new(VulkanMaterialLayout::new(device.raw()).unwrap());
		let pipeline = VulkanGraphicsPipeline::new(
			device.raw(),
			HDR_COLOR,
			vk::Format::UNDEFINED,
			camera.descriptor_set_layout(),
			layout.raw(),
			true,
			true,
		)
		.unwrap();
		let white = VulkanTexture::from_rgba8(instance, device, layout, 1, 1, &[255; 4]).unwrap();
		let white = VulkanMaterial::new(Arc::new(white), true, [1.0; 4]);
		let vertices = [
			Vertex::new([-1.0, -1.0, 0.5], [0.0, 0.0]),
			Vertex::new([1.0, -1.0, 0.5], [1.0, 0.0]),
			Vertex::new([-1.0, 1.0, 0.5], [0.0, 1.0]),
			Vertex::new([1.0, 1.0, 0.5], [1.0, 1.0]),
		];
		let mesh = VulkanMesh::new(instance, device, &vertices, &[0, 1, 2, 2, 1, 3]).unwrap();
		let instance_buffer =
			VulkanBuffer::host_vertex(device, size_of::<InstanceData>() as u64).unwrap();
		let object = RenderObject::new(&mesh, &white, ModelPushConstants::identity());
		instance_buffer
			.write(&[InstanceData::from_object(&object)])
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
		let mut resources = (
			target,
			Readback::new(device),
			pipeline,
			camera,
			white,
			mesh,
			instance_buffer,
		);
		let samples = std::array::from_fn::<_, 8, _>(|i| {
			[
				if i & 1 != 0 { 0.8 } else { 0.4 },
				if i & 2 != 0 { 0.5 } else { 0.25 },
				if i & 4 != 0 { 0.3 } else { 0.1 },
			]
		});
		let grid = ProbeGridInput {
			origin: [-0.75, -1.0, 0.0],
			spacing: [1.5, 2.0, 1.0],
			dimensions: [2; 3],
			irradiance: &samples,
		};
		let mut baseline: Option<[u8; 4]> = None;
		for enabled in [false, true, false] {
			let camera = &mut resources.3;
			camera.replace_probe_grid(enabled.then(|| grid.upload(instance, device).unwrap()));
			let mut lighting = LightingUniform::from_lights(&[]).unwrap();
			lighting.set_probe_grid_active(camera.has_probe_grid());
			camera.update_lighting(&lighting).unwrap();
			resources = upload::submit(
				device,
				resources,
				|(target, output, pipeline, camera, white, mesh, instances), raw, command| {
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
						raw.cmd_set_front_face(command, vk::FrontFace::CLOCKWISE);
						raw.cmd_bind_pipeline(
							command,
							vk::PipelineBindPoint::GRAPHICS,
							pipeline.raw(),
						);
						raw.cmd_bind_descriptor_sets(
							command,
							vk::PipelineBindPoint::GRAPHICS,
							pipeline.layout(),
							0,
							&[camera.descriptor_set(), white.descriptor_set()],
							&[],
						);
						raw.cmd_bind_descriptor_sets(
							command,
							vk::PipelineBindPoint::GRAPHICS,
							pipeline.layout(),
							3,
							&[white.descriptor_set()],
							&[],
						);
						raw.cmd_bind_vertex_buffers(
							command,
							0,
							&[mesh.vertex_buffer().raw(), instances.raw()],
							&[0, 0],
						);
						raw.cmd_bind_index_buffer(
							command,
							mesh.index_buffer().raw(),
							0,
							vk::IndexType::UINT32,
						);
						raw.cmd_push_constants(
							command,
							pipeline.layout(),
							vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
							0,
							ModelPushConstants::identity().as_bytes(),
						);
						raw.cmd_draw_indexed(command, mesh.index_count(), 1, 0, 0, 0);
						raw.cmd_end_rendering(command);
					}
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
			let pixels = resources.1.pixels();
			let get = |x, y| {
				let i = (y * EXTENT.width as usize + x) * 4;
				<[u8; 4]>::try_from(&pixels[i..i + 4]).unwrap()
			};
			let outside = get(3, 4);
			let center = get(6, 4);
			if enabled {
				let baseline = baseline.unwrap();
				assert_eq!(outside, baseline);
				assert!(center[0] >= baseline[0] + 10, "{center:?}");
				assert!(center[2] <= baseline[2], "{center:?}");
				assert_ne!(
					get(5, 4),
					get(7, 4),
					"interior samples differ with position"
				);
			} else {
				assert_eq!(center, outside);
				assert_eq!(center, *baseline.get_or_insert(center));
			}
		}
	});
}
