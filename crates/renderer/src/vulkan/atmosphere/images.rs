use ash::{Device, vk};

use super::VulkanDevice;

pub(in crate::vulkan) struct SampledImage {
	device: Device,
	image: vk::Image,
	memory: vk::DeviceMemory,
	pub(in crate::vulkan) view: vk::ImageView,
	pub(in crate::vulkan) allocation_bytes: vk::DeviceSize,
	_metrics: Option<engine_logger::metrics::ResourceGuard>,
}

impl SampledImage {
	pub(super) fn new(
		device: &VulkanDevice,
		extent: vk::Extent2D,
		format: vk::Format,
		bytes_per_texel: u64,
		name: &str,
		budget: u64,
	) -> Result<Self, String> {
		Self::allocate(device, extent, format, bytes_per_texel, name, budget, vk::ImageUsageFlags::STORAGE)
	}

	pub(in crate::vulkan) fn allocate(
		device: &VulkanDevice,
		extent: vk::Extent2D,
		format: vk::Format,
		bytes_per_texel: u64,
		name: &str,
		budget: u64,
		usage: vk::ImageUsageFlags,
	) -> Result<Self, String> {
		let raw = device.raw();
		let failure = |error| format!("Prepare {name}: {error:?}");
		let create = vk::ImageCreateInfo::default()
			.image_type(vk::ImageType::TYPE_2D)
			.format(format)
			.extent(vk::Extent3D {
				width: extent.width,
				height: extent.height,
				depth: 1,
			})
			.mip_levels(1)
			.array_layers(1)
			.samples(vk::SampleCountFlags::TYPE_1)
			.usage(usage | vk::ImageUsageFlags::SAMPLED);
		let image = unsafe { raw.create_image(&create, None) }.map_err(failure)?;
		let mut owner = Self {
			device: raw.clone(),
			image,
			memory: vk::DeviceMemory::null(),
			view: vk::ImageView::null(),
			allocation_bytes: 0,
			_metrics: None,
		};
		let requirements = unsafe { raw.get_image_memory_requirements(image) };
		if requirements.size > budget {
			return Err(format!(
				"{name} exceeds the remaining render target budget"
			));
		}
		let memory = device.memory_properties();
		let index = (0..memory.memory_type_count)
			.find(|&index| {
				requirements.memory_type_bits & (1 << index) != 0
					&& memory.memory_types[index as usize]
						.property_flags
						.contains(vk::MemoryPropertyFlags::DEVICE_LOCAL)
			})
			.ok_or_else(|| format!("{name} needs device-local memory"))?;
		let allocate = vk::MemoryAllocateInfo::default()
			.memory_type_index(index)
			.allocation_size(requirements.size);
		owner.memory = unsafe { raw.allocate_memory(&allocate, None) }.map_err(failure)?;
		unsafe { raw.bind_image_memory(image, owner.memory, 0) }.map_err(failure)?;
		let view = vk::ImageViewCreateInfo::default()
			.image(image)
			.format(format)
			.view_type(vk::ImageViewType::TYPE_2D)
			.subresource_range(color_range());
		owner.view = unsafe { raw.create_image_view(&view, None) }.map_err(failure)?;
		owner.allocation_bytes = requirements.size;
		owner._metrics = Some(crate::metrics::allocation(
			device,
			if usage == vk::ImageUsageFlags::STORAGE { "atmosphere_image" } else { "reflection_image" },
			image,
			u64::from(extent.width) * u64::from(extent.height) * bytes_per_texel,
			requirements.size,
			index,
			name,
		));
		Ok(owner)
	}

	pub(super) fn discard_for_write(&self) -> vk::ImageMemoryBarrier<'static> {
		self.barrier()
			.old_layout(vk::ImageLayout::UNDEFINED)
			.new_layout(vk::ImageLayout::GENERAL)
			.dst_access_mask(vk::AccessFlags::SHADER_WRITE)
	}

	pub(super) fn sample_after_write(&self) -> vk::ImageMemoryBarrier<'static> {
		self.barrier()
			.old_layout(vk::ImageLayout::GENERAL)
			.new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
			.src_access_mask(vk::AccessFlags::SHADER_WRITE)
			.dst_access_mask(vk::AccessFlags::SHADER_READ)
	}

	pub(in crate::vulkan) fn barrier(&self) -> vk::ImageMemoryBarrier<'static> {
		vk::ImageMemoryBarrier::default()
			.image(self.image)
			.subresource_range(color_range())
			.src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
			.dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
	}
}

impl Drop for SampledImage {
	fn drop(&mut self) {
		unsafe {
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
