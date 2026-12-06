//! Stage and submit a validated mip chain without generating pixels on the GPU.

use std::sync::Arc;

use ash::{Instance, vk};

use super::{
	Rgba8MipUpload, Sampling, VulkanBuffer, VulkanDevice, VulkanMaterialLayout, VulkanTexture,
	VulkanTextureError, allocation::TextureImageInfo, upload,
};

impl VulkanTexture {
	/// Upload all levels of an encoded RGBA8 texture with trilinear sampling.
	pub fn from_rgba8_mips(
		instance: &Instance,
		device: &VulkanDevice,
		material_layout: Arc<VulkanMaterialLayout>,
		mip_upload: Rgba8MipUpload<'_>,
	) -> Result<Self, VulkanTextureError> {
		let properties =
			unsafe { instance.get_physical_device_properties(device.physical_device()) };
		let plan = mip_upload.plan(properties.limits.max_image_dimension2_d)?;
		let level_count = plan.regions.len() as u32;
		let payload_bytes = plan.payload_bytes as vk::DeviceSize;
		let staging = VulkanBuffer::new(
			instance,
			device,
			payload_bytes,
			vk::BufferUsageFlags::TRANSFER_SRC,
			vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
		)?;
		for (pixels, region) in mip_upload.levels.iter().zip(&plan.regions) {
			staging.write_bytes_at(region.buffer_offset, pixels)?;
		}
		let texture = Self::allocate(
			device,
			material_layout,
			TextureImageInfo {
				width: mip_upload.width,
				height: mip_upload.height,
				level_count,
				payload_bytes,
				color_space: mip_upload.color_space,
				sampling: Sampling::Trilinear,
			},
		)?;

		// Uncertain completion retains the staging buffer and all levels of the
		// same image until the device observes completion through upload::submit.
		let (texture, _) = super::super::upload::submit(
			device,
			(texture, staging),
			|(texture, staging), raw, command| {
				upload::record_regions(
					raw,
					command,
					staging.raw(),
					texture.image,
					level_count,
					&plan.regions,
				);
			},
		)?;
		Ok(texture)
	}

	/// Levels initialized and exposed through the sampled image view.
	pub fn mip_levels(&self) -> u32 {
		self.mip_levels
	}

	/// Logical byte count of the encoded RGBA8 data in all sampled levels.
	pub fn payload_bytes(&self) -> u64 {
		self.payload_bytes
	}

	/// Device memory reserved for this image, including Vulkan alignment.
	pub fn allocation_bytes(&self) -> u64 {
		self.allocation_bytes
	}
}
