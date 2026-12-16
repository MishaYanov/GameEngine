use std::sync::Arc;
use std::{
	error::Error,
	fmt::{Display, Formatter},
};

use super::{VulkanMaterialLayout, upload_batch::Rgba8UploadWithColorSpace};

use ash::{Device, Instance, vk};

use super::{VulkanBuffer, VulkanBufferError, VulkanDevice};

mod allocation;
mod mip_gpu;
mod mip_upload;
mod upload;

use allocation::TextureImageInfo;
pub use mip_upload::{MAX_MIP_UPLOAD_BYTES, MipUploadError, Rgba8MipUpload};

/// How sampled RGBA8 channels represent their stored values.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum TextureColorSpace {
	/// Gamma-encoded RGB for color. Alpha remains linear.
	#[default]
	Srgb,
	/// Linear values for texture data such as tangent-space normals.
	Linear,
}

impl TextureColorSpace {
	pub(crate) fn format(self) -> vk::Format {
		match self {
			Self::Srgb => vk::Format::R8G8B8A8_SRGB,
			Self::Linear => vk::Format::R8G8B8A8_UNORM,
		}
	}
}

#[derive(Clone, Copy)]
pub(super) enum Sampling {
	Material,
	Pixel,
	Trilinear,
}

impl Sampling {
	fn sampler(self, level_count: u32) -> vk::SamplerCreateInfo<'static> {
		let filter = match self {
			Self::Material | Self::Trilinear => vk::Filter::LINEAR,
			Self::Pixel => vk::Filter::NEAREST,
		};
		let mipmapped = matches!(self, Self::Trilinear);
		vk::SamplerCreateInfo::default()
			.mag_filter(filter)
			.min_filter(filter)
			.mipmap_mode(if mipmapped {
				vk::SamplerMipmapMode::LINEAR
			} else {
				vk::SamplerMipmapMode::NEAREST
			})
			.address_mode_u(vk::SamplerAddressMode::REPEAT)
			.address_mode_v(vk::SamplerAddressMode::REPEAT)
			.address_mode_w(vk::SamplerAddressMode::REPEAT)
			.min_lod(0.0)
			.max_lod(if mipmapped {
				level_count.saturating_sub(1) as f32
			} else {
				0.0
			})
	}
}

#[derive(Debug)]
pub enum VulkanTextureError {
	Vulkan(vk::Result),

	Buffer(VulkanBufferError),
	MipUpload(MipUploadError),

	NoSuitableMemoryType,

	InvalidPixelData { expected: usize, actual: usize },
	InvalidDimensions,
}

impl Display for VulkanTextureError {
	fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
		match self {
			Self::Vulkan(error) => {
				write!(formatter, "Vulkan texture error: {error:?}",)
			}

			Self::Buffer(error) => {
				write!(formatter, "Vulkan texture buffer error: {error}",)
			}

			Self::MipUpload(error) => Display::fmt(error, formatter),
			Self::NoSuitableMemoryType => {
				write!(
					formatter,
					"no suitable Vulkan memory type found for texture",
				)
			}

			Self::InvalidPixelData { expected, actual } => {
				write!(
					formatter,
					"invalid RGBA texture data: expected {expected} bytes, got {actual}",
				)
			}
			Self::InvalidDimensions => write!(
				formatter,
				"RGBA texture dimensions must be nonzero and fit in host memory"
			),
		}
	}
}

impl Error for VulkanTextureError {
	fn source(&self) -> Option<&(dyn Error + 'static)> {
		match self {
			Self::Vulkan(error) => Some(error),
			Self::Buffer(error) => Some(error),
			Self::MipUpload(error) => Some(error),
			_ => None,
		}
	}
}

impl From<vk::Result> for VulkanTextureError {
	fn from(value: vk::Result) -> Self {
		Self::Vulkan(value)
	}
}

impl From<VulkanBufferError> for VulkanTextureError {
	fn from(value: VulkanBufferError) -> Self {
		Self::Buffer(value)
	}
}

impl From<MipUploadError> for VulkanTextureError {
	fn from(error: MipUploadError) -> Self {
		Self::MipUpload(error)
	}
}

pub struct VulkanTexture {
	_metrics: Vec<engine_logger::metrics::ResourceGuard>,
	device: Device,
	image: vk::Image,
	memory: vk::DeviceMemory,
	view: vk::ImageView,
	sampler: vk::Sampler,
	material_layout: Arc<VulkanMaterialLayout>,
	descriptor_pool: vk::DescriptorPool,
	descriptor_set: vk::DescriptorSet,
	color_space: TextureColorSpace,
	dimensions: [u32; 2],
	mip_levels: u32,
	payload_bytes: u64,
	allocation_bytes: u64,
}

impl VulkanTexture {
	pub(super) fn sampler_descriptor(&self) -> vk::DescriptorImageInfo {
		vk::DescriptorImageInfo::default()
			.sampler(self.sampler)
			.image_view(self.view)
			.image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
	}

	pub(crate) fn belongs_to(&self, device: &Device) -> bool {
		self.device.handle() == device.handle()
	}

	pub(super) fn shares_device(&self, other: &Self) -> bool {
		other.belongs_to(&self.device)
	}

	pub fn set_debug_label(&self, label: &str) {
		for guard in &self._metrics {
			guard.set_label(label);
		}
	}
	pub fn checkerboard(
		instance: &Instance,
		device: &VulkanDevice,
		material_layout: Arc<VulkanMaterialLayout>,
	) -> Result<Self, VulkanTextureError> {
		Self::checkerboard_with_colors(
			instance,
			device,
			material_layout,
			[235, 235, 235, 255],
			[35, 35, 35, 255],
		)
	}

	pub fn checkerboard_with_colors(
		instance: &Instance,
		device: &VulkanDevice,
		material_layout: Arc<VulkanMaterialLayout>,

		color_a: [u8; 4],
		color_b: [u8; 4],
	) -> Result<Self, VulkanTextureError> {
		const WIDTH: u32 = 4;
		const HEIGHT: u32 = 4;

		let mut pixels = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);

		for y in 0..HEIGHT {
			for x in 0..WIDTH {
				let color = if (x + y) % 2 == 0 { color_a } else { color_b };

				pixels.extend_from_slice(&color);
			}
		}

		Self::upload_rgba8(
			instance,
			device,
			material_layout,
			Rgba8UploadWithColorSpace {
				width: WIDTH,
				height: HEIGHT,
				pixels: &pixels,
				color_space: TextureColorSpace::Srgb,
			},
			Sampling::Pixel,
		)
	}

	pub fn from_rgba8(
		instance: &Instance,
		device: &VulkanDevice,
		material_layout: Arc<VulkanMaterialLayout>,

		width: u32,
		height: u32,

		pixels: &[u8],
	) -> Result<Self, VulkanTextureError> {
		Self::from_rgba8_with_color_space(
			instance,
			device,
			material_layout,
			width,
			height,
			pixels,
			TextureColorSpace::Srgb,
		)
	}

	pub fn from_rgba8_with_color_space(
		instance: &Instance,
		device: &VulkanDevice,
		material_layout: Arc<VulkanMaterialLayout>,
		width: u32,
		height: u32,
		pixels: &[u8],
		color_space: TextureColorSpace,
	) -> Result<Self, VulkanTextureError> {
		Self::upload_rgba8(
			instance,
			device,
			material_layout,
			Rgba8UploadWithColorSpace {
				width,
				height,
				pixels,
				color_space,
			},
			Sampling::Material,
		)
	}

	fn upload_rgba8(
		instance: &Instance,
		device: &VulkanDevice,
		material_layout: Arc<VulkanMaterialLayout>,
		upload: Rgba8UploadWithColorSpace<'_>,
		sampling: Sampling,
	) -> Result<Self, VulkanTextureError> {
		let resources = Self::prepare_upload(instance, device, material_layout, upload, sampling)?;
		let (texture, _) =
			super::upload::submit(device, resources, |(texture, staging), raw, command| {
				texture.record_upload(raw, command, staging, upload.width, upload.height);
			})?;
		Ok(texture)
	}

	pub(super) fn validate_upload(
		width: u32,
		height: u32,
		pixels: &[u8],
	) -> Result<usize, VulkanTextureError> {
		let expected_size = (width as usize)
			.checked_mul(height as usize)
			.and_then(|size| size.checked_mul(4))
			.filter(|_| width != 0 && height != 0)
			.ok_or(VulkanTextureError::InvalidDimensions)?;

		if pixels.len() != expected_size {
			return Err(VulkanTextureError::InvalidPixelData {
				expected: expected_size,

				actual: pixels.len(),
			});
		}
		Ok(expected_size)
	}

	pub(super) fn prepare_upload(
		instance: &Instance,
		device: &VulkanDevice,
		material_layout: Arc<VulkanMaterialLayout>,
		upload: Rgba8UploadWithColorSpace<'_>,
		sampling: Sampling,
	) -> Result<(Self, VulkanBuffer), VulkanTextureError> {
		let Rgba8UploadWithColorSpace {
			width,
			height,
			pixels,
			color_space,
		} = upload;
		Self::validate_upload(width, height, pixels)?;

		let image_size = pixels.len() as vk::DeviceSize;

		/*
		 * CPU-visible staging buffer.
		 */
		let staging = VulkanBuffer::new(
			instance,
			device,
			image_size,
			vk::BufferUsageFlags::TRANSFER_SRC,
			vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
		)?;

		staging.write(pixels)?;

		let texture = Self::allocate(
			device,
			material_layout,
			TextureImageInfo {
				width,
				height,
				level_count: 1,
				payload_bytes: image_size,
				color_space,
				sampling,
			},
		)?;
		Ok((texture, staging))
	}

	pub(super) fn record_upload(
		&self,
		raw: &Device,
		command: vk::CommandBuffer,
		staging: &VulkanBuffer,
		width: u32,
		height: u32,
	) {
		upload::record_upload(raw, command, staging.raw(), self.image, width, height);
	}

	pub fn color_space(&self) -> TextureColorSpace {
		self.color_space
	}

	/// The extent of the base level in texels.
	pub fn dimensions(&self) -> [u32; 2] {
		self.dimensions
	}

	pub fn descriptor_set_layout(&self) -> vk::DescriptorSetLayout {
		self.material_layout.raw()
	}

	pub fn descriptor_set(&self) -> vk::DescriptorSet {
		self.descriptor_set
	}
}

impl Drop for VulkanTexture {
	fn drop(&mut self) {
		unsafe {
			self.device
				.destroy_descriptor_pool(self.descriptor_pool, None);

			self.device.destroy_sampler(self.sampler, None);

			self.device.destroy_image_view(self.view, None);

			self.device.destroy_image(self.image, None);

			self.device.free_memory(self.memory, None);
		}
	}
}

fn find_memory_type(
	type_filter: u32,
	required_properties: vk::MemoryPropertyFlags,
	memory_properties: &vk::PhysicalDeviceMemoryProperties,
) -> Option<u32> {
	for index in 0..memory_properties.memory_type_count {
		let supported = type_filter & (1_u32 << index) != 0;

		if !supported {
			continue;
		}

		let memory_type = memory_properties.memory_types[index as usize];

		if memory_type.property_flags.contains(required_properties) {
			return Some(index);
		}
	}

	None
}

#[cfg(test)]
#[path = "../../tests/unit/vulkan/texture.rs"]
mod tests;
