//! Owned local depth layers and shadow draw recording.

use ash::{Device, Instance, vk};

use super::{
	VulkanDepthBufferError, VulkanDevice, local_shadow_geometry::LOCAL_MAP_EDGE, shadow::ShadowMap,
};

pub(crate) struct LocalShadowMap {
	device: Device,
	image: vk::Image,
	memory: vk::DeviceMemory,
	array_view: vk::ImageView,
	layer_views: Vec<vk::ImageView>,
	sampler: vk::Sampler,
	extent: vk::Extent2D,
	/// Zero means a 1×1 descriptor placeholder and no renderable layer.
	active_layers: u32,
	_metrics: Vec<engine_logger::metrics::ResourceGuard>,
}

impl LocalShadowMap {
	pub(crate) fn new(
		instance: &Instance,
		device: &VulkanDevice,
		active_layers: u32,
	) -> Result<Self, VulkanDepthBufferError> {
		assert!(matches!(active_layers, 0 | 1 | 6));
		let layer_count = active_layers.max(1);
		let size = if active_layers == 0 {
			1
		} else {
			LOCAL_MAP_EDGE
		};
		let extent = vk::Extent2D {
			width: size,
			height: size,
		};
		let format = ShadowMap::FORMAT;
		let usage = vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT | vk::ImageUsageFlags::SAMPLED;
		let properties = unsafe {
			instance.get_physical_device_image_format_properties(
				device.physical_device(),
				format,
				vk::ImageType::TYPE_2D,
				vk::ImageTiling::OPTIMAL,
				usage,
				vk::ImageCreateFlags::empty(),
			)?
		};
		if properties.max_array_layers < layer_count
			|| properties.max_extent.width < size
			|| properties.max_extent.height < size
			|| !properties
				.sample_counts
				.contains(vk::SampleCountFlags::TYPE_1)
		{
			return Err(vk::Result::ERROR_FORMAT_NOT_SUPPORTED.into());
		}
		let raw = device.raw();
		let mut map = Self {
			device: raw.clone(),
			image: vk::Image::null(),
			memory: vk::DeviceMemory::null(),
			array_view: vk::ImageView::null(),
			layer_views: Vec::with_capacity(active_layers as usize),
			sampler: vk::Sampler::null(),
			extent,
			active_layers,
			_metrics: Vec::new(),
		};
		let image_info = vk::ImageCreateInfo::default()
			.image_type(vk::ImageType::TYPE_2D)
			.extent(vk::Extent3D {
				width: size,
				height: size,
				depth: 1,
			})
			.mip_levels(1)
			.array_layers(layer_count)
			.format(format)
			.tiling(vk::ImageTiling::OPTIMAL)
			.usage(usage)
			.samples(vk::SampleCountFlags::TYPE_1);
		map.image = unsafe { raw.create_image(&image_info, None)? };
		let memory = device.memory_properties();
		let requirements = unsafe { raw.get_image_memory_requirements(map.image) };
		let memory_type = (0..memory.memory_type_count)
			.find(|&i| {
				requirements.memory_type_bits & (1 << i) != 0
					&& memory.memory_types[i as usize]
						.property_flags
						.contains(vk::MemoryPropertyFlags::DEVICE_LOCAL)
			})
			.ok_or(VulkanDepthBufferError::NoSuitableMemoryType)?;
		let allocation = vk::MemoryAllocateInfo::default()
			.allocation_size(requirements.size)
			.memory_type_index(memory_type);
		map.memory = unsafe { raw.allocate_memory(&allocation, None)? };
		map._metrics.push(crate::metrics::allocation(
			device,
			"local_shadow",
			map.image,
			u64::from(size) * u64::from(size) * u64::from(layer_count) * 2,
			requirements.size,
			memory_type,
			&format!("{size}x{size}, {layer_count} depth layers"),
		));
		unsafe { raw.bind_image_memory(map.image, map.memory, 0)? };
		let array_info = vk::ImageViewCreateInfo::default()
			.image(map.image)
			.format(format)
			.view_type(vk::ImageViewType::TYPE_2D_ARRAY)
			.subresource_range(depth_range(layer_count));
		map.array_view = unsafe { raw.create_image_view(&array_info, None)? };
		for layer in 0..active_layers {
			let view_info = array_info
				.view_type(vk::ImageViewType::TYPE_2D)
				.subresource_range(depth_range(1).base_array_layer(layer));
			map.layer_views
				.push(unsafe { raw.create_image_view(&view_info, None)? });
		}
		let sampler = vk::SamplerCreateInfo::default()
			.mag_filter(vk::Filter::NEAREST)
			.min_filter(vk::Filter::NEAREST)
			.address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
			.address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
			.address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
			.max_lod(0.0);
		map.sampler = unsafe { raw.create_sampler(&sampler, None)? };
		Ok(map)
	}

	pub(crate) fn active_layers(&self) -> u32 {
		self.active_layers
	}

	pub(super) fn descriptor(&self) -> vk::DescriptorImageInfo {
		vk::DescriptorImageInfo::default()
			.image_view(self.array_view)
			.sampler(self.sampler)
			.image_layout(vk::ImageLayout::DEPTH_STENCIL_READ_ONLY_OPTIMAL)
	}

	pub(super) fn record(&self, command: vk::CommandBuffer, mut draw: Option<impl FnMut(u32)>) {
		let barrier = vk::ImageMemoryBarrier::default()
			.src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
			.dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
			.image(self.image)
			.subresource_range(depth_range(self.active_layers.max(1)));
		let read = vk::ImageLayout::DEPTH_STENCIL_READ_ONLY_OPTIMAL;
		let fragment = vk::PipelineStageFlags::FRAGMENT_SHADER;
		let start = vk::PipelineStageFlags::TOP_OF_PIPE;
		let Some(draw) = draw.as_mut().filter(|_| self.active_layers != 0) else {
			// Vulkan still needs a readable image for the statically used sampler.
			self.transition(
				command,
				start,
				fragment,
				barrier
					.old_layout(vk::ImageLayout::UNDEFINED)
					.new_layout(read)
					.dst_access_mask(vk::AccessFlags::SHADER_READ),
			);
			return;
		};
		let tests = vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
			| vk::PipelineStageFlags::LATE_FRAGMENT_TESTS;
		let attachment = vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL;
		let write = vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE;
		self.transition(
			command,
			start,
			tests,
			barrier
				.old_layout(vk::ImageLayout::UNDEFINED)
				.new_layout(attachment)
				.dst_access_mask(write),
		);
		for (layer, &view) in self.layer_views.iter().enumerate() {
			self.record_layer(command, view, || draw(layer as u32));
		}
		self.transition(
			command,
			tests,
			fragment,
			barrier
				.old_layout(attachment)
				.new_layout(read)
				.src_access_mask(write)
				.dst_access_mask(vk::AccessFlags::SHADER_READ),
		);
	}

	fn record_layer(&self, command: vk::CommandBuffer, view: vk::ImageView, draw: impl FnOnce()) {
		let area = vk::Rect2D {
			offset: vk::Offset2D::default(),
			extent: self.extent,
		};
		let viewport = vk::Viewport {
			width: self.extent.width as f32,
			height: self.extent.height as f32,
			max_depth: 1.0,
			..Default::default()
		};
		let depth = vk::RenderingAttachmentInfo::default()
			.image_view(view)
			.image_layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL)
			.load_op(vk::AttachmentLoadOp::CLEAR)
			.store_op(vk::AttachmentStoreOp::STORE)
			.clear_value(vk::ClearValue {
				depth_stencil: vk::ClearDepthStencilValue {
					depth: 1.0,
					stencil: 0,
				},
			});
		let render = vk::RenderingInfo::default()
			.render_area(area)
			.depth_attachment(&depth)
			.layer_count(1);
		// SAFETY: Each layer view refers to one initialized attachment in its
		// own rendering scope, with cleared depth and no overlapping pass.
		unsafe {
			self.device.cmd_begin_rendering(command, &render);
			self.device.cmd_set_viewport(command, 0, &[viewport]);
			self.device.cmd_set_scissor(command, 0, &[area]);
		}
		draw();
		unsafe { self.device.cmd_end_rendering(command) };
	}

	fn transition(
		&self,
		command: vk::CommandBuffer,
		src: vk::PipelineStageFlags,
		dst: vk::PipelineStageFlags,
		barrier: vk::ImageMemoryBarrier,
	) {
		// SAFETY: The image belongs to this graphics device and the frame owner
		// has waited for prior users before recording outside rendering scopes.
		unsafe {
			self.device.cmd_pipeline_barrier(
				command,
				src,
				dst,
				vk::DependencyFlags::empty(),
				&[],
				&[],
				&[barrier],
			);
		}
	}
}

impl Drop for LocalShadowMap {
	fn drop(&mut self) {
		unsafe {
			self.device.destroy_sampler(self.sampler, None);
			for view in self.layer_views.drain(..) {
				self.device.destroy_image_view(view, None);
			}
			self.device.destroy_image_view(self.array_view, None);
			self.device.destroy_image(self.image, None);
			self.device.free_memory(self.memory, None);
		}
	}
}

fn depth_range(layers: u32) -> vk::ImageSubresourceRange {
	vk::ImageSubresourceRange::default()
		.aspect_mask(vk::ImageAspectFlags::DEPTH)
		.level_count(1)
		.layer_count(layers)
}
