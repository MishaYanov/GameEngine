//! Shared image, sampler and descriptor allocation for RGBA8 textures.

use std::sync::Arc;

use ash::vk;

use super::{
	Sampling, TextureColorSpace, VulkanDevice, VulkanMaterialLayout, VulkanTexture,
	VulkanTextureError, find_memory_type,
};

/// Metadata already checked against the encoded mip data supplied for upload.
pub(super) struct TextureImageInfo {
	pub(super) width: u32,
	pub(super) height: u32,
	pub(super) level_count: u32,
	pub(super) payload_bytes: vk::DeviceSize,
	pub(super) color_space: TextureColorSpace,
	pub(super) sampling: Sampling,
}

impl VulkanTexture {
	pub(crate) fn sampled_image_info(&self) -> vk::DescriptorImageInfo {
		vk::DescriptorImageInfo::default()
			.sampler(self.sampler)
			.image_view(self.view)
			.image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
	}

	pub(super) fn allocate(
		device: &VulkanDevice,
		material_layout: Arc<VulkanMaterialLayout>,
		info: TextureImageInfo,
	) -> Result<Self, VulkanTextureError> {
		let TextureImageInfo {
			width,
			height,
			level_count,
			payload_bytes,
			color_space,
			sampling,
		} = info;
		let ash_device = device.raw();

		// Each handle belongs to the existing texture Drop implementation as
		// soon as creation succeeds. A failed intermediate stage has no leaks.
		let mut texture = Self {
			_metrics: Vec::new(),
			device: ash_device.clone(),
			image: vk::Image::null(),
			memory: vk::DeviceMemory::null(),
			view: vk::ImageView::null(),
			sampler: vk::Sampler::null(),
			material_layout,
			descriptor_pool: vk::DescriptorPool::null(),
			descriptor_set: vk::DescriptorSet::null(),
			color_space,
			dimensions: [width, height],
			mip_levels: level_count,
			payload_bytes,
			allocation_bytes: 0,
		};

		let image_info = vk::ImageCreateInfo::default()
			.image_type(vk::ImageType::TYPE_2D)
			.extent(vk::Extent3D {
				width,
				height,
				depth: 1,
			})
			.mip_levels(level_count)
			.array_layers(1)
			.format(color_space.format())
			.tiling(vk::ImageTiling::OPTIMAL)
			.initial_layout(vk::ImageLayout::UNDEFINED)
			.usage(vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED)
			.samples(vk::SampleCountFlags::TYPE_1)
			.sharing_mode(vk::SharingMode::EXCLUSIVE);
		texture.image = unsafe { ash_device.create_image(&image_info, None)? };

		let requirements = unsafe { ash_device.get_image_memory_requirements(texture.image) };
		let memory_type_index = find_memory_type(
			requirements.memory_type_bits,
			vk::MemoryPropertyFlags::DEVICE_LOCAL,
			device.memory_properties(),
		)
		.ok_or(VulkanTextureError::NoSuitableMemoryType)?;
		let allocation_info = vk::MemoryAllocateInfo::default()
			.allocation_size(requirements.size)
			.memory_type_index(memory_type_index);
		texture.memory = unsafe { ash_device.allocate_memory(&allocation_info, None)? };
		texture.allocation_bytes = requirements.size;
		texture._metrics.push(crate::metrics::allocation(
			device,
			"texture_image",
			texture.image,
			payload_bytes,
			requirements.size,
			memory_type_index,
			&format!(
				"{width}x{height}, {level_count} mip levels, {:?}",
				color_space.format()
			),
		));
		unsafe { ash_device.bind_image_memory(texture.image, texture.memory, 0)? };

		let range = vk::ImageSubresourceRange::default()
			.aspect_mask(vk::ImageAspectFlags::COLOR)
			.level_count(level_count)
			.layer_count(1);
		let view_info = vk::ImageViewCreateInfo::default()
			.image(texture.image)
			.view_type(vk::ImageViewType::TYPE_2D)
			.format(color_space.format())
			.subresource_range(range);
		texture.view = unsafe { ash_device.create_image_view(&view_info, None)? };
		let sampler_info = sampling.sampler(level_count);
		texture.sampler = unsafe { ash_device.create_sampler(&sampler_info, None)? };

		let pool_sizes = [vk::DescriptorPoolSize {
			ty: vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
			descriptor_count: 1,
		}];
		let pool_info = vk::DescriptorPoolCreateInfo::default()
			.pool_sizes(&pool_sizes)
			.max_sets(1);
		texture.descriptor_pool = unsafe { ash_device.create_descriptor_pool(&pool_info, None)? };
		let layouts = [texture.material_layout.raw()];
		let allocate_info = vk::DescriptorSetAllocateInfo::default()
			.descriptor_pool(texture.descriptor_pool)
			.set_layouts(&layouts);
		texture.descriptor_set = unsafe { ash_device.allocate_descriptor_sets(&allocate_info)? }[0];

		let image_infos = [texture.sampled_image_info()];
		let writes = [vk::WriteDescriptorSet::default()
			.dst_set(texture.descriptor_set)
			.dst_binding(0)
			.descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
			.image_info(&image_infos)];
		unsafe { ash_device.update_descriptor_sets(&writes, &[]) };

		texture._metrics.extend([
			crate::metrics::object(
				ash_device,
				"image_view",
				texture.view,
				"Texture image view",
				"",
			),
			crate::metrics::object(
				ash_device,
				"sampler",
				texture.sampler,
				"Texture sampler",
				"",
			),
			crate::metrics::object(
				ash_device,
				"descriptor_pool",
				texture.descriptor_pool,
				"Texture descriptors",
				"max_sets=1",
			),
			crate::metrics::object(
				ash_device,
				"descriptor_set",
				texture.descriptor_set,
				"Texture descriptor",
				"",
			),
		]);
		Ok(texture)
	}
}
