//! Linear world target, adaptive meter, and display-space composite.

use std::io::Cursor;

use ash::{Device, Instance, util::read_spv, vk};

use super::{
	VulkanBuffer, VulkanDevice,
	exposure_reference::{ExposureSettings, MeterPush, PresentPush},
};

#[cfg(test)]
pub(super) mod tests;

pub(crate) const HDR_COLOR: vk::Format = vk::Format::R16G16B16A16_SFLOAT;

/// Borrowed passes for one submitted frame. Only the renderer owns allocation.
pub(crate) struct ExposureFrame<'a> {
	pub(crate) target: &'a ExposureTarget,
	pub(crate) world_pipelines: &'a super::VulkanMaterialPipelines,
	pub(crate) meter: Option<MeterPush>,
	pub(crate) present: PresentPush,
}

pub(crate) struct ExposureTarget {
	device: Device,
	image: vk::Image,
	memory: vk::DeviceMemory,
	view: vk::ImageView,
	sampler: vk::Sampler,
	descriptor_layout: vk::DescriptorSetLayout,
	descriptor_pool: vk::DescriptorPool,
	descriptor: vk::DescriptorSet,
	state: Option<VulkanBuffer>,
	present_layout: vk::PipelineLayout,
	meter_layout: vk::PipelineLayout,
	present: vk::Pipeline,
	meter: vk::Pipeline,
	extent: vk::Extent2D,
	display_format: vk::Format,
	depth_format: vk::Format,
	encode_srgb: bool,
	_metrics: Vec<engine_logger::metrics::ResourceGuard>,
}

impl ExposureTarget {
	pub(crate) fn new(
		instance: &Instance,
		device: &VulkanDevice,
		extent: vk::Extent2D,
		display_format: vk::Format,
		depth_format: vk::Format,
		adaptive: bool,
	) -> Result<Self, String> {
		let encode_srgb = match display_format {
			vk::Format::R8G8B8A8_SRGB
			| vk::Format::B8G8R8A8_SRGB
			| vk::Format::A8B8G8R8_SRGB_PACK32 => false,
			vk::Format::R8G8B8A8_UNORM
			| vk::Format::B8G8R8A8_UNORM
			| vk::Format::A8B8G8R8_UNORM_PACK32 => true,
			_ => {
				return Err(
					"HDR exposure is unavailable for this display attachment format".into(),
				);
			}
		};
		let physical = device.physical_device();
		let format = unsafe { instance.get_physical_device_format_properties(physical, HDR_COLOR) };
		let required = vk::FormatFeatureFlags::COLOR_ATTACHMENT
			| vk::FormatFeatureFlags::COLOR_ATTACHMENT_BLEND
			| vk::FormatFeatureFlags::SAMPLED_IMAGE;
		if !format.optimal_tiling_features.contains(required) {
			return Err(
				"HDR exposure requires a sampleable and blendable RGBA16F attachment".into(),
			);
		}
		let physical_queues =
			unsafe { instance.get_physical_device_queue_family_properties(physical) };
		if adaptive
			&& !physical_queues[device.queue_families().graphics as usize]
				.queue_flags
				.contains(vk::QueueFlags::COMPUTE)
		{
			return Err("Adaptive exposure needs compute support on the graphics queue".into());
		}
		let size = u64::from(extent.width)
			.saturating_mul(u64::from(extent.height))
			.saturating_mul(8);
		if size > 256 * 1024 * 1024 {
			return Err("HDR exposure exceeds the 256 MiB render target budget".into());
		}
		let raw = device.raw();
		let fail = |error: vk::Result| format!("Prepare HDR exposure: {error:?}");
		let mut target = Self {
			device: raw.clone(),
			image: vk::Image::null(),
			memory: vk::DeviceMemory::null(),
			view: vk::ImageView::null(),
			sampler: vk::Sampler::null(),
			descriptor_layout: vk::DescriptorSetLayout::null(),
			descriptor_pool: vk::DescriptorPool::null(),
			descriptor: vk::DescriptorSet::null(),
			state: None,
			present_layout: vk::PipelineLayout::null(),
			meter_layout: vk::PipelineLayout::null(),
			present: vk::Pipeline::null(),
			meter: vk::Pipeline::null(),
			extent,
			display_format,
			depth_format,
			encode_srgb,
			_metrics: Vec::new(),
		};
		let create = vk::ImageCreateInfo::default()
			.image_type(vk::ImageType::TYPE_2D)
			.format(HDR_COLOR)
			.extent(vk::Extent3D {
				width: extent.width,
				height: extent.height,
				depth: 1,
			})
			.mip_levels(1)
			.array_layers(1)
			.tiling(vk::ImageTiling::OPTIMAL)
			.usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::SAMPLED)
			.samples(vk::SampleCountFlags::TYPE_1);
		target.image = unsafe { raw.create_image(&create, None) }.map_err(fail)?;
		let requirements = unsafe { raw.get_image_memory_requirements(target.image) };
		let memory_types = device.memory_properties();
		let memory_index = (0..memory_types.memory_type_count)
			.find(|&index| {
				requirements.memory_type_bits & (1 << index) != 0
					&& memory_types.memory_types[index as usize]
						.property_flags
						.contains(vk::MemoryPropertyFlags::DEVICE_LOCAL)
			})
			.ok_or("No device memory type for the HDR scene attachment")?;
		if requirements.size > 256 * 1024 * 1024 {
			return Err(
				"HDR attachment allocation exceeds the 256 MiB render target budget".into(),
			);
		}
		let allocation = vk::MemoryAllocateInfo::default()
			.allocation_size(requirements.size)
			.memory_type_index(memory_index);
		target.memory = unsafe { raw.allocate_memory(&allocation, None) }.map_err(fail)?;
		target._metrics.push(crate::metrics::allocation(
			device,
			"hdr_scene",
			target.image,
			size,
			requirements.size,
			memory_index,
			"RGBA16F scene color",
		));
		unsafe { raw.bind_image_memory(target.image, target.memory, 0) }.map_err(fail)?;
		let view = vk::ImageViewCreateInfo::default()
			.image(target.image)
			.view_type(vk::ImageViewType::TYPE_2D)
			.format(HDR_COLOR)
			.subresource_range(color_range());
		target.view = unsafe { raw.create_image_view(&view, None) }.map_err(fail)?;
		let sampler = vk::SamplerCreateInfo::default()
			.mag_filter(vk::Filter::NEAREST)
			.min_filter(vk::Filter::NEAREST)
			.address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
			.address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE);
		target.sampler = unsafe { raw.create_sampler(&sampler, None) }.map_err(fail)?;
		let state = VulkanBuffer::new(
			instance,
			device,
			4,
			vk::BufferUsageFlags::STORAGE_BUFFER,
			vk::MemoryPropertyFlags::DEVICE_LOCAL,
		)
		.map_err(|error| error.to_string())?;
		let stages = vk::ShaderStageFlags::FRAGMENT
			| if adaptive {
				vk::ShaderStageFlags::COMPUTE
			} else {
				vk::ShaderStageFlags::empty()
			};
		let types = [
			vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
			vk::DescriptorType::STORAGE_BUFFER,
		];
		let bindings = std::array::from_fn::<_, 2, _>(|i| {
			vk::DescriptorSetLayoutBinding::default()
				.binding(i as u32)
				.descriptor_count(1)
				.descriptor_type(types[i])
				.stage_flags(stages)
		});
		target.descriptor_layout = unsafe {
			raw.create_descriptor_set_layout(
				&vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
				None,
			)
		}
		.map_err(fail)?;
		let sizes = types.map(|ty| vk::DescriptorPoolSize {
			ty,
			descriptor_count: 1,
		});
		target.descriptor_pool = unsafe {
			raw.create_descriptor_pool(
				&vk::DescriptorPoolCreateInfo::default()
					.max_sets(1)
					.pool_sizes(&sizes),
				None,
			)
		}
		.map_err(fail)?;
		let descriptors = [target.descriptor_layout];
		target.descriptor = unsafe {
			raw.allocate_descriptor_sets(
				&vk::DescriptorSetAllocateInfo::default()
					.set_layouts(&descriptors)
					.descriptor_pool(target.descriptor_pool),
			)
		}
		.map_err(fail)?[0];
		let image = [vk::DescriptorImageInfo::default()
			.sampler(target.sampler)
			.image_view(target.view)
			.image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
		let buffer = [vk::DescriptorBufferInfo::default()
			.buffer(state.raw())
			.range(4)];
		let writes = [
			vk::WriteDescriptorSet::default()
				.dst_set(target.descriptor)
				.dst_binding(0)
				.descriptor_type(types[0])
				.image_info(&image),
			vk::WriteDescriptorSet::default()
				.dst_set(target.descriptor)
				.dst_binding(1)
				.descriptor_type(types[1])
				.buffer_info(&buffer),
		];
		unsafe { raw.update_descriptor_sets(&writes, &[]) };
		target.state = Some(state);
		let layout = |size, stage| {
			let push = [vk::PushConstantRange::default()
				.size(size)
				.stage_flags(stage)];
			unsafe {
				raw.create_pipeline_layout(
					&vk::PipelineLayoutCreateInfo::default()
						.set_layouts(&descriptors)
						.push_constant_ranges(&push),
					None,
				)
			}
			.map_err(fail)
		};
		target.present_layout = layout(PresentPush::BYTE_LEN, vk::ShaderStageFlags::FRAGMENT)?;
		target.present = target.create_present(display_format, depth_format)?;
		if adaptive {
			target.meter_layout = layout(MeterPush::BYTE_LEN, vk::ShaderStageFlags::COMPUTE)?;
			target.meter = target.create_meter()?;
		}
		Ok(target)
	}

	pub(crate) fn accepts(
		&self,
		extent: vk::Extent2D,
		color: vk::Format,
		depth: vk::Format,
		adaptive: bool,
	) -> bool {
		self.extent == extent
			&& self.display_format == color
			&& self.depth_format == depth
			&& (!adaptive || self.meter != vk::Pipeline::null())
	}

	pub(crate) fn view(&self) -> vk::ImageView {
		self.view
	}

	pub(crate) fn inputs(
		&self,
		settings: ExposureSettings,
		region: vk::Rect2D,
		seconds: f32,
		reset: bool,
	) -> Result<(Option<MeterPush>, PresentPush), &'static str> {
		let surface = [self.extent.width, self.extent.height];
		let content_rect = [
			region.offset.x as u32,
			region.offset.y as u32,
			region.extent.width,
			region.extent.height,
		];
		let meter = if let ExposureSettings::Adaptive(settings) = settings {
			Some(MeterPush::new(
				settings,
				surface,
				content_rect,
				seconds,
				reset,
			)?)
		} else {
			None
		};
		Ok((
			meter,
			PresentPush::new(settings, self.encode_srgb, surface, content_rect)?
				.ok_or("The HDR path requires an exposure mode")?,
		))
	}

	pub(crate) fn prepare_attachment(&self, command: vk::CommandBuffer) {
		let barrier = self
			.image_barrier()
			.old_layout(vk::ImageLayout::UNDEFINED)
			.new_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
			.dst_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE);
		unsafe {
			self.device.cmd_pipeline_barrier(
				command,
				vk::PipelineStageFlags::TOP_OF_PIPE,
				vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
				vk::DependencyFlags::empty(),
				&[],
				&[],
				&[barrier],
			)
		};
	}

	pub(crate) fn prepare_sample(&self, command: vk::CommandBuffer, meter: Option<MeterPush>) {
		let fragment = vk::PipelineStageFlags::FRAGMENT_SHADER;
		let compute = vk::PipelineStageFlags::COMPUTE_SHADER;
		let shader = if meter.is_some() {
			fragment | compute
		} else {
			fragment
		};
		let barrier = self
			.image_barrier()
			.old_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
			.new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
			.src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
			.dst_access_mask(vk::AccessFlags::SHADER_READ);
		unsafe {
			self.device.cmd_pipeline_barrier(
				command,
				vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
				shader,
				vk::DependencyFlags::empty(),
				&[],
				&[],
				&[barrier],
			)
		};
		if let Some(meter) = meter {
			let previous = vk::MemoryBarrier::default()
				.src_access_mask(vk::AccessFlags::SHADER_READ | vk::AccessFlags::SHADER_WRITE)
				.dst_access_mask(vk::AccessFlags::SHADER_READ | vk::AccessFlags::SHADER_WRITE);
			let update = vk::MemoryBarrier::default()
				.src_access_mask(vk::AccessFlags::SHADER_WRITE)
				.dst_access_mask(vk::AccessFlags::SHADER_READ);
			unsafe {
				self.device.cmd_pipeline_barrier(
					command,
					compute | fragment,
					compute,
					vk::DependencyFlags::empty(),
					&[previous],
					&[],
					&[],
				);
				self.device
					.cmd_bind_pipeline(command, vk::PipelineBindPoint::COMPUTE, self.meter);
				self.device.cmd_bind_descriptor_sets(
					command,
					vk::PipelineBindPoint::COMPUTE,
					self.meter_layout,
					0,
					&[self.descriptor],
					&[],
				);
				self.device.cmd_push_constants(
					command,
					self.meter_layout,
					vk::ShaderStageFlags::COMPUTE,
					0,
					&meter.to_bytes(),
				);
				self.device.cmd_dispatch(command, 1, 1, 1);
				self.device.cmd_pipeline_barrier(
					command,
					compute,
					fragment,
					vk::DependencyFlags::empty(),
					&[update],
					&[],
					&[],
				);
			}
		}
	}

	pub(crate) fn record_present(&self, command: vk::CommandBuffer, push: PresentPush) {
		unsafe {
			self.device
				.cmd_bind_pipeline(command, vk::PipelineBindPoint::GRAPHICS, self.present);
			self.device.cmd_bind_descriptor_sets(
				command,
				vk::PipelineBindPoint::GRAPHICS,
				self.present_layout,
				0,
				&[self.descriptor],
				&[],
			);
			self.device.cmd_push_constants(
				command,
				self.present_layout,
				vk::ShaderStageFlags::FRAGMENT,
				0,
				&push.to_bytes(),
			);
			self.device.cmd_draw(command, 3, 1, 0, 0);
		}
	}

	fn image_barrier(&self) -> vk::ImageMemoryBarrier<'static> {
		vk::ImageMemoryBarrier::default()
			.image(self.image)
			.subresource_range(color_range())
			.src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
			.dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
	}

	fn create_meter(&self) -> Result<vk::Pipeline, String> {
		let mut shader = create_shader(
			&self.device,
			include_bytes!(concat!(env!("OUT_DIR"), "/exposure-meter.comp.spv")),
		)?;
		let stage = vk::PipelineShaderStageCreateInfo::default()
			.stage(vk::ShaderStageFlags::COMPUTE)
			.module(*shader.value_mut())
			.name(c"main");
		let info = vk::ComputePipelineCreateInfo::default()
			.stage(stage)
			.layout(self.meter_layout);
		let result = unsafe {
			self.device
				.create_compute_pipelines(vk::PipelineCache::null(), &[info], None)
		};
		finish_pipeline(&self.device, result)
	}

	fn create_present(&self, color: vk::Format, depth: vk::Format) -> Result<vk::Pipeline, String> {
		let mut vertex = create_shader(
			&self.device,
			include_bytes!(concat!(env!("OUT_DIR"), "/exposure-present.vert.spv")),
		)?;
		let mut fragment = create_shader(
			&self.device,
			include_bytes!(concat!(env!("OUT_DIR"), "/exposure-present.frag.spv")),
		)?;
		let stages = [
			(vk::ShaderStageFlags::VERTEX, *vertex.value_mut()),
			(vk::ShaderStageFlags::FRAGMENT, *fragment.value_mut()),
		]
		.map(|(stage, module)| {
			vk::PipelineShaderStageCreateInfo::default()
				.stage(stage)
				.module(module)
				.name(c"main")
		});
		let vertex = vk::PipelineVertexInputStateCreateInfo::default();
		let assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
			.topology(vk::PrimitiveTopology::TRIANGLE_LIST);
		let viewport = vk::PipelineViewportStateCreateInfo::default()
			.viewport_count(1)
			.scissor_count(1);
		let raster = vk::PipelineRasterizationStateCreateInfo::default().line_width(1.0);
		let sampling = vk::PipelineMultisampleStateCreateInfo::default()
			.rasterization_samples(vk::SampleCountFlags::TYPE_1);
		let depth_stencil = vk::PipelineDepthStencilStateCreateInfo::default();
		let attachment = [vk::PipelineColorBlendAttachmentState::default()
			.color_write_mask(vk::ColorComponentFlags::RGBA)];
		let blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&attachment);
		let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
		let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);
		let formats = [color];
		let mut rendering = vk::PipelineRenderingCreateInfo::default()
			.color_attachment_formats(&formats)
			.depth_attachment_format(depth);
		let info = vk::GraphicsPipelineCreateInfo::default()
			.push_next(&mut rendering)
			.stages(&stages)
			.vertex_input_state(&vertex)
			.input_assembly_state(&assembly)
			.viewport_state(&viewport)
			.rasterization_state(&raster)
			.multisample_state(&sampling)
			.depth_stencil_state(&depth_stencil)
			.color_blend_state(&blend)
			.dynamic_state(&dynamic)
			.layout(self.present_layout);
		let result = unsafe {
			self.device
				.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None)
		};
		finish_pipeline(&self.device, result)
	}
}

impl Drop for ExposureTarget {
	fn drop(&mut self) {
		unsafe {
			self.device.destroy_pipeline(self.present, None);
			self.device.destroy_pipeline(self.meter, None);
			self.device
				.destroy_pipeline_layout(self.present_layout, None);
			self.device.destroy_pipeline_layout(self.meter_layout, None);
			self.device
				.destroy_descriptor_pool(self.descriptor_pool, None);
			self.device
				.destroy_descriptor_set_layout(self.descriptor_layout, None);
			self.device.destroy_sampler(self.sampler, None);
			self.device.destroy_image_view(self.view, None);
			self.device.destroy_image(self.image, None);
			self.device.free_memory(self.memory, None);
		}
	}
}

fn color_range() -> vk::ImageSubresourceRange {
	vk::ImageSubresourceRange::default()
		.aspect_mask(vk::ImageAspectFlags::COLOR)
		.level_count(1)
		.layer_count(1)
}

pub(super) fn create_shader<'a>(
	device: &'a Device,
	bytes: &[u8],
) -> Result<super::rollback::Rollback<vk::ShaderModule, impl FnOnce(vk::ShaderModule) + 'a>, String>
{
	let code = read_spv(&mut Cursor::new(bytes)).map_err(|error| error.to_string())?;
	let module = unsafe {
		device.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)
	}
	.map_err(|error| format!("Create HDR shader: {error:?}"))?;
	Ok(super::rollback::Rollback::new(module, |module| unsafe {
		device.destroy_shader_module(module, None)
	}))
}

pub(super) fn finish_pipeline(
	device: &Device,
	result: Result<Vec<vk::Pipeline>, (Vec<vk::Pipeline>, vk::Result)>,
) -> Result<vk::Pipeline, String> {
	match result {
		Ok(pipelines) => Ok(pipelines[0]),
		Err((pipelines, error)) => {
			for pipeline in pipelines {
				unsafe { device.destroy_pipeline(pipeline, None) }
			}
			Err(format!("Create HDR pipeline: {error:?}"))
		}
	}
}
