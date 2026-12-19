use std::{
	error::Error,
	fmt::{Display, Formatter},
	mem::size_of,
};

use ash::{Device, Instance, vk};

use super::{
	LightingUniform, VulkanBuffer, VulkanBufferError, VulkanDepthBufferError, VulkanDevice,
	local_shadow_geometry::LocalShadowUniform,
	local_shadow_map::LocalShadowMap,
	probe_grid::ProbeGridSlot,
	reflection::PlanarTarget,
	shadow::{ShadowMap, ShadowUniform},
};

mod projection;

pub use projection::CameraUniform;

pub struct VulkanCamera {
	_metrics: Vec<engine_logger::metrics::ResourceGuard>,
	device: Device,

	uniform_buffer: VulkanBuffer,
	lighting_buffer: VulkanBuffer,
	shadow_buffer: VulkanBuffer,
	shadow: Option<ShadowMap>,
	local_shadow_buffer: Option<VulkanBuffer>,
	local_shadow: Option<LocalShadowMap>,
	probe_grid: Option<ProbeGridSlot>,
	planar: Option<Box<PlanarTarget>>,

	descriptor_set_layout: vk::DescriptorSetLayout,

	descriptor_pool: vk::DescriptorPool,

	descriptor_set: vk::DescriptorSet,
}

#[derive(Debug)]
pub enum VulkanCameraError {
	Vulkan(vk::Result),
	Buffer(VulkanBufferError),
	Shadow(VulkanDepthBufferError),
}

impl Display for VulkanCameraError {
	fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
		match self {
			Self::Vulkan(error) => {
				write!(formatter, "Vulkan camera error: {error:?}",)
			}

			Self::Shadow(error) => write!(formatter, "Vulkan shadow depth error: {error}"),
			Self::Buffer(error) => {
				write!(formatter, "Vulkan camera buffer error: {error}",)
			}
		}
	}
}

impl Error for VulkanCameraError {
	fn source(&self) -> Option<&(dyn Error + 'static)> {
		match self {
			Self::Vulkan(error) => Some(error),
			Self::Buffer(error) => Some(error),
			Self::Shadow(error) => Some(error),
		}
	}
}

impl From<vk::Result> for VulkanCameraError {
	fn from(value: vk::Result) -> Self {
		Self::Vulkan(value)
	}
}

impl From<VulkanBufferError> for VulkanCameraError {
	fn from(value: VulkanBufferError) -> Self {
		Self::Buffer(value)
	}
}

impl VulkanCamera {
	#[cfg(test)]
	pub(super) fn for_test(device: &VulkanDevice) -> Self {
		Self {
			_metrics: Vec::new(),
			device: device.raw().clone(),
			uniform_buffer: VulkanBuffer::host_vertex(device, size_of::<CameraUniform>() as u64)
				.unwrap(),
			lighting_buffer: VulkanBuffer::host_vertex(device, size_of::<LightingUniform>() as u64)
				.unwrap(),
			shadow_buffer: VulkanBuffer::host_vertex(device, size_of::<ShadowUniform>() as u64)
				.unwrap(),
			shadow: None,
			local_shadow_buffer: None,
			local_shadow: None,
			probe_grid: None,
			planar: None,
			descriptor_set_layout: vk::DescriptorSetLayout::null(),
			descriptor_pool: vk::DescriptorPool::null(),
			descriptor_set: vk::DescriptorSet::null(),
		}
	}
	pub fn new(instance: &Instance, device: &VulkanDevice) -> Result<Self, VulkanCameraError> {
		let ash_device = device.raw().clone();

		let uniform_size = size_of::<CameraUniform>() as vk::DeviceSize;

		let uniform_buffer = VulkanBuffer::new(
			instance,
			device,
			uniform_size,
			vk::BufferUsageFlags::UNIFORM_BUFFER,
			vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
		)?;

		let lighting_buffer = VulkanBuffer::new(
			instance,
			device,
			size_of::<LightingUniform>() as u64,
			vk::BufferUsageFlags::UNIFORM_BUFFER,
			vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
		)?;
		lighting_buffer.write(&[LightingUniform::default()])?;

		let shadow = ShadowMap::new(instance, device).map_err(VulkanCameraError::Shadow)?;
		let shadow_buffer = VulkanBuffer::new(
			instance,
			device,
			size_of::<ShadowUniform>() as u64,
			vk::BufferUsageFlags::UNIFORM_BUFFER,
			vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
		)?;
		shadow_buffer.write(&[ShadowUniform::default()])?;
		let local_shadow =
			LocalShadowMap::new(instance, device, 0).map_err(VulkanCameraError::Shadow)?;
		let local_shadow_buffer = VulkanBuffer::new(
			instance,
			device,
			size_of::<LocalShadowUniform>() as u64,
			vk::BufferUsageFlags::UNIFORM_BUFFER,
			vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
		)?;
		local_shadow_buffer.write(&[LocalShadowUniform::default()])?;
		let probe_grid = ProbeGridSlot::new(device)?;

		let sampler_binding = |binding| vk::DescriptorSetLayoutBinding::default()
			.binding(binding)
			.descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
			.descriptor_count(1)
			.stage_flags(vk::ShaderStageFlags::FRAGMENT);
		let bindings = [
			vk::DescriptorSetLayoutBinding::default()
				.binding(0)
				.descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
				.descriptor_count(1)
				.stage_flags(vk::ShaderStageFlags::VERTEX),
			vk::DescriptorSetLayoutBinding::default()
				.binding(1)
				.descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
				.descriptor_count(1)
				.stage_flags(vk::ShaderStageFlags::FRAGMENT),
			vk::DescriptorSetLayoutBinding::default()
				.binding(2)
				.descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
				.descriptor_count(1)
				.stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT),
			vk::DescriptorSetLayoutBinding::default()
				.binding(3)
				.descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
				.descriptor_count(1)
				.stage_flags(vk::ShaderStageFlags::FRAGMENT),
			vk::DescriptorSetLayoutBinding::default()
				.binding(4)
				.descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
				.descriptor_count(1)
				.stage_flags(vk::ShaderStageFlags::FRAGMENT),
			vk::DescriptorSetLayoutBinding::default()
				.binding(5)
				.descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
				.descriptor_count(1)
				.stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT),
			vk::DescriptorSetLayoutBinding::default()
				.binding(6)
				.descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
				.descriptor_count(1)
				.stage_flags(vk::ShaderStageFlags::FRAGMENT),
			sampler_binding(7),
			sampler_binding(8),
			sampler_binding(9),
			sampler_binding(10),
		];

		let layout_info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);

		let descriptor_set_layout =
			unsafe { ash_device.create_descriptor_set_layout(&layout_info, None)? };

		let pool_sizes = Self::pool_sizes();

		let pool_info = vk::DescriptorPoolCreateInfo::default()
			.pool_sizes(&pool_sizes)
			.max_sets(1);

		let descriptor_pool = match unsafe { ash_device.create_descriptor_pool(&pool_info, None) } {
			Ok(pool) => pool,

			Err(error) => {
				unsafe {
					ash_device.destroy_descriptor_set_layout(descriptor_set_layout, None);
				}

				return Err(error.into());
			}
		};

		let layouts = [descriptor_set_layout];

		let allocate_info = vk::DescriptorSetAllocateInfo::default()
			.descriptor_pool(descriptor_pool)
			.set_layouts(&layouts);

		let descriptor_sets = match unsafe { ash_device.allocate_descriptor_sets(&allocate_info) } {
			Ok(sets) => sets,

			Err(error) => {
				unsafe {
					ash_device.destroy_descriptor_pool(descriptor_pool, None);

					ash_device.destroy_descriptor_set_layout(descriptor_set_layout, None);
				}

				return Err(error.into());
			}
		};

		let descriptor_set = descriptor_sets[0];

		let buffer_info = [vk::DescriptorBufferInfo::default()
			.buffer(uniform_buffer.raw())
			.offset(0)
			.range(uniform_size)];

		let lighting_info = [vk::DescriptorBufferInfo::default()
			.buffer(lighting_buffer.raw())
			.offset(0)
			.range(size_of::<LightingUniform>() as u64)];
		let shadow_info = [vk::DescriptorBufferInfo::default()
			.buffer(shadow_buffer.raw())
			.range(size_of::<ShadowUniform>() as u64)];
		let shadow_texture = [shadow.descriptor()];
		let near_shadow_texture = [shadow.near_descriptor()];
		let local_depth = [local_shadow.descriptor()];
		let local_uniform = [vk::DescriptorBufferInfo::default()
			.buffer(local_shadow_buffer.raw())
			.range(size_of::<LocalShadowUniform>() as u64)];
		let probe_info = [probe_grid.descriptor(None)];
		// The existing 2D depth sampler stays valid even without a scene sky or
		// mirror. Uniform flags prevent sampling these fallback descriptors.
		let fallback = |binding| vk::WriteDescriptorSet::default()
			.dst_set(descriptor_set)
			.dst_binding(binding)
			.descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
			.image_info(&shadow_texture);
		let writes = [
			vk::WriteDescriptorSet::default()
				.dst_set(descriptor_set)
				.dst_binding(0)
				.descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
				.buffer_info(&buffer_info),
			vk::WriteDescriptorSet::default()
				.dst_set(descriptor_set)
				.dst_binding(1)
				.descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
				.buffer_info(&lighting_info),
			vk::WriteDescriptorSet::default()
				.dst_set(descriptor_set)
				.dst_binding(2)
				.descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
				.buffer_info(&shadow_info),
			vk::WriteDescriptorSet::default()
				.dst_set(descriptor_set)
				.dst_binding(3)
				.descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
				.image_info(&shadow_texture),
			vk::WriteDescriptorSet::default()
				.dst_set(descriptor_set)
				.dst_binding(4)
				.descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
				.image_info(&local_depth),
			vk::WriteDescriptorSet::default()
				.dst_set(descriptor_set)
				.dst_binding(5)
				.descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
				.buffer_info(&local_uniform),
			vk::WriteDescriptorSet::default()
				.dst_set(descriptor_set)
				.dst_binding(6)
				.descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
				.buffer_info(&probe_info),
			fallback(7),
			fallback(8),
			fallback(9),
			vk::WriteDescriptorSet::default()
				.dst_set(descriptor_set)
				.dst_binding(10)
				.descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
				.image_info(&near_shadow_texture),
		];

		unsafe {
			ash_device.update_descriptor_sets(&writes, &[]);
		}

		Ok(Self {
			_metrics: vec![
				crate::metrics::object(
					&ash_device,
					"descriptor_set_layout",
					descriptor_set_layout,
					"Camera/lighting layout",
					"",
				),
				crate::metrics::object(
					&ash_device,
					"descriptor_pool",
					descriptor_pool,
					"Camera/lighting descriptors",
					"max_sets=1",
				),
				crate::metrics::object(
					&ash_device,
					"descriptor_set",
					descriptor_set,
					"Camera/lighting descriptor",
					"",
				),
			],
			device: ash_device,

			uniform_buffer,
			lighting_buffer,
			shadow_buffer,
			shadow: Some(shadow),
			local_shadow_buffer: Some(local_shadow_buffer),
			local_shadow: Some(local_shadow),
			probe_grid: Some(probe_grid),
			planar: None,

			descriptor_set_layout,
			descriptor_pool,
			descriptor_set,
		})
	}

	pub fn update(&self, camera: &CameraUniform) -> Result<(), VulkanCameraError> {
		self.uniform_buffer.write(std::slice::from_ref(camera))?;

		Ok(())
	}

	pub(super) fn pool_sizes() -> [vk::DescriptorPoolSize; 3] {
		[
			vk::DescriptorPoolSize { ty: vk::DescriptorType::UNIFORM_BUFFER, descriptor_count: 4 },
			vk::DescriptorPoolSize { ty: vk::DescriptorType::COMBINED_IMAGE_SAMPLER, descriptor_count: 6 },
			vk::DescriptorPoolSize { ty: vk::DescriptorType::STORAGE_BUFFER, descriptor_count: 1 },
		]
	}

	/// Descriptor replacement and resource retirement require a completed scene draw.
	fn replace_sampler(&self, binding: u32, descriptor: Option<vk::DescriptorImageInfo>) {
		let image = [descriptor.unwrap_or_else(|| self.shadow_map().expect("camera shadow map").descriptor())];
		let write = [vk::WriteDescriptorSet::default()
			.dst_set(self.descriptor_set)
			.dst_binding(binding)
			.descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
			.image_info(&image)];
		unsafe { self.device.update_descriptor_sets(&write, &[]) };
	}

	pub(crate) fn replace_environment(&mut self, image: Option<&super::VulkanTexture>) {
		self.replace_sampler(7, image.map(super::VulkanTexture::sampler_descriptor));
	}

	pub(crate) fn replace_probe_panorama(&mut self, image: Option<&super::VulkanTexture>) {
		self.replace_sampler(8, image.map(super::VulkanTexture::sampler_descriptor));
	}

	pub(crate) fn replace_planar(&mut self, target: Option<Box<PlanarTarget>>) {
		self.replace_sampler(9, target.as_deref().map(PlanarTarget::descriptor));
		self.planar = target;
	}

	pub(crate) fn set_planar_sampling(&mut self, active: bool) {
		self.replace_sampler(9, self.planar().filter(|_| active).map(PlanarTarget::descriptor));
	}

	pub(crate) fn planar(&self) -> Option<&PlanarTarget> {
		self.planar.as_deref()
	}

	/// The caller must finish the previous frame before updating uniforms.
	pub(crate) fn update_lighting(
		&self,
		lighting: &LightingUniform,
	) -> Result<(), VulkanCameraError> {
		self.lighting_buffer.write(std::slice::from_ref(lighting))?;
		Ok(())
	}

	pub(crate) fn shadow_map(&self) -> Option<&ShadowMap> {
		self.shadow.as_ref()
	}

	pub(crate) fn local_shadow_map(&self) -> Option<&LocalShadowMap> {
		self.local_shadow.as_ref()
	}

	/// Swap one validated candidate after the preceding frame has completed.
	pub(crate) fn replace_local_shadow(&mut self, candidate: LocalShadowMap) {
		let image = [candidate.descriptor()];
		let write = [vk::WriteDescriptorSet::default()
			.dst_set(self.descriptor_set)
			.dst_binding(4)
			.descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
			.image_info(&image)];
		unsafe { self.device.update_descriptor_sets(&write, &[]) };
		self.local_shadow = Some(candidate);
	}

	pub(crate) fn update_local_shadow(
		&self,
		uniform: &LocalShadowUniform,
	) -> Result<(), VulkanCameraError> {
		if let Some(buffer) = &self.local_shadow_buffer {
			buffer.write(std::slice::from_ref(uniform))?;
		}
		Ok(())
	}

	pub(crate) fn has_probe_grid(&self) -> bool {
		self.probe_grid
			.as_ref()
			.is_some_and(|grid| grid.active.is_some())
	}

	/// Update only after previous draws using this camera descriptor complete.
	pub(crate) fn replace_probe_grid(&mut self, candidate: Option<VulkanBuffer>) {
		let grid = self
			.probe_grid
			.as_mut()
			.expect("camera probe descriptor exists");
		let descriptors = [grid.descriptor(candidate.as_ref())];
		let writes = [vk::WriteDescriptorSet::default()
			.dst_set(self.descriptor_set)
			.dst_binding(6)
			.descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
			.buffer_info(&descriptors)];
		unsafe { self.device.update_descriptor_sets(&writes, &[]) };
		grid.active = candidate;
	}

	/// The caller must finish the previous frame before updating uniforms.
	pub(crate) fn update_shadow(&self, uniform: &ShadowUniform) -> Result<(), VulkanCameraError> {
		self.shadow_buffer.write(std::slice::from_ref(uniform))?;
		Ok(())
	}

	pub fn descriptor_set_layout(&self) -> vk::DescriptorSetLayout {
		self.descriptor_set_layout
	}

	pub fn descriptor_set(&self) -> vk::DescriptorSet {
		self.descriptor_set
	}
}

impl Drop for VulkanCamera {
	fn drop(&mut self) {
		unsafe {
			self.device
				.destroy_descriptor_pool(self.descriptor_pool, None);

			self.device
				.destroy_descriptor_set_layout(self.descriptor_set_layout, None);
		}
	}
}

#[cfg(test)]
#[path = "../../tests/unit/vulkan/camera.rs"]
mod projection_tests;
