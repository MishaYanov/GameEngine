//! Extent-bound, optional half-resolution atmosphere resources and passes.

use std::cell::RefCell;

use ash::{Device, Instance, vk};

use super::{
	VulkanBuffer, VulkanBufferError, VulkanDepthBuffer, VulkanDevice,
	atmosphere_reference::{AtmosphereUniform, VolumetricFog},
	frame::timing::GpuTimer,
};

#[cfg(test)]
mod benchmark;
mod images;
mod pipelines;

pub(super) use images::SampledImage;
use images::SampledImage as FogImage;
use pipelines::AtmospherePipelines;

const DEPTH_LAYOUT: vk::ImageLayout = vk::ImageLayout::DEPTH_STENCIL_READ_ONLY_OPTIMAL;
const DEPTH_ATTACHMENT: vk::ImageLayout = vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL;
const DEPTH_TESTS: vk::PipelineStageFlags = vk::PipelineStageFlags::from_raw(
	vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS.as_raw()
		| vk::PipelineStageFlags::LATE_FRAGMENT_TESTS.as_raw(),
);
const DEPTH_WRITE: vk::AccessFlags = vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE;
const FRAGMENT: vk::PipelineStageFlags = vk::PipelineStageFlags::FRAGMENT_SHADER;
const COMPUTE: vk::PipelineStageFlags = vk::PipelineStageFlags::COMPUTE_SHADER;
const SCATTER_FORMAT: vk::Format = vk::Format::R16G16B16A16_SFLOAT;
const DISTANCE_FORMAT: vk::Format = vk::Format::R32_SFLOAT;
const ATMOSPHERE_MEMORY_LIMIT: vk::DeviceSize = 256 * 1024 * 1024;

pub(crate) struct AtmosphereFrame<'a> {
	pub(crate) target: &'a AtmosphereTarget,
	pub(crate) profile: VolumetricFog,
}

pub(crate) struct AtmosphereTarget {
	passes: AtmospherePipelines,
	device: Device,
	uniform: VulkanBuffer,
	scatter: FogImage,
	distance: FogImage,
	integration_timer: Option<RefCell<GpuTimer>>,
	resolve_timer: Option<RefCell<GpuTimer>>,
}

impl AtmosphereTarget {
	pub(crate) fn verify_support(
		instance: &Instance,
		device: &VulkanDevice,
		extent: vk::Extent2D,
	) -> Result<(), String> {
		let physical = device.physical_device();
		let queues = unsafe { instance.get_physical_device_queue_family_properties(physical) };
		if !queues[device.queue_families().graphics as usize]
			.queue_flags
			.contains(vk::QueueFlags::COMPUTE)
		{
			return Err("Volumetric fog needs compute support on the graphics queue".into());
		}
		let support = |format, features, usage, dimensions: vk::Extent2D| {
			let features_supported =
				unsafe { instance.get_physical_device_format_properties(physical, format) }
					.optimal_tiling_features
					.contains(features);
			features_supported
				&& unsafe {
					instance.get_physical_device_image_format_properties(
						physical,
						format,
						vk::ImageType::TYPE_2D,
						vk::ImageTiling::OPTIMAL,
						usage,
						vk::ImageCreateFlags::empty(),
					)
				}
				.is_ok_and(|properties| {
					dimensions.width <= properties.max_extent.width
						&& dimensions.height <= properties.max_extent.height
				})
		};
		if !support(
			VulkanDepthBuffer::FORMAT,
			vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT
				| vk::FormatFeatureFlags::SAMPLED_IMAGE,
			vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT | vk::ImageUsageFlags::SAMPLED,
			extent,
		) {
			return Err("Volumetric fog needs a sampleable D32 scene depth attachment".into());
		}
		let required =
			vk::FormatFeatureFlags::STORAGE_IMAGE | vk::FormatFeatureFlags::SAMPLED_IMAGE;
		let usage = vk::ImageUsageFlags::STORAGE | vk::ImageUsageFlags::SAMPLED;
		let half = half_extent(extent);
		if !support(SCATTER_FORMAT, required, usage, half)
			|| !support(DISTANCE_FORMAT, required, usage, half)
		{
			return Err("Volumetric fog needs sampleable RGBA16F and R32F storage images".into());
		}
		Ok(())
	}

	pub(crate) fn new(
		instance: &Instance,
		device: &VulkanDevice,
		scene_depth: &VulkanDepthBuffer,
		shadow: vk::DescriptorImageInfo,
	) -> Result<Self, String> {
		let extent = scene_depth.extent();
		let half = half_extent(extent);
		let size = |extent: vk::Extent2D, texel| {
			u64::from(extent.width)
				.saturating_mul(u64::from(extent.height))
				.saturating_mul(texel)
		};
		let depth_bytes = scene_depth.allocation_bytes();
		let image_bytes = size(half, 12);
		if depth_bytes.saturating_add(image_bytes) > ATMOSPHERE_MEMORY_LIMIT {
			return Err(
				"Volumetric fog exceeds its 256 MiB depth and intermediate image budget".into(),
			);
		}
		let uniform = VulkanBuffer::new(
			instance,
			device,
			size_of::<AtmosphereUniform>() as u64,
			vk::BufferUsageFlags::UNIFORM_BUFFER,
			vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
		)
		.map_err(|error| format!("Prepare volumetric fog uniform: {error}"))?;
		uniform.set_debug_label("Volumetric fog uniform");
		let scatter = FogImage::new(
			device,
			half,
			SCATTER_FORMAT,
			8,
			"Atmosphere scattering and opacity",
			ATMOSPHERE_MEMORY_LIMIT - depth_bytes,
		)?;
		let distance = FogImage::new(
			device,
			half,
			DISTANCE_FORMAT,
			4,
			"Atmosphere endpoint distance",
			ATMOSPHERE_MEMORY_LIMIT - depth_bytes - scatter.allocation_bytes,
		)?;
		let passes = AtmospherePipelines::new(
			device.raw(),
			&uniform,
			scene_depth,
			shadow,
			&scatter,
			&distance,
		)?;
		let timer = || GpuTimer::new(device).ok().flatten().map(RefCell::new);
		Ok(Self {
			passes,
			device: device.raw().clone(),
			uniform,
			scatter,
			distance,
			integration_timer: timer(),
			resolve_timer: timer(),
		})
	}

	pub(crate) fn update_uniform(
		&self,
		uniform: &AtmosphereUniform,
	) -> Result<(), VulkanBufferError> {
		self.uniform.write(std::slice::from_ref(uniform))
	}

	pub(crate) fn collect_timing(&self) -> Result<(), vk::Result> {
		for timer in [&self.integration_timer, &self.resolve_timer]
			.into_iter()
			.flatten()
		{
			timer.borrow_mut().collect()?;
		}
		Ok(())
	}

	pub(crate) fn mark_submitted(&self) {
		for timer in [&self.integration_timer, &self.resolve_timer]
			.into_iter()
			.flatten()
		{
			timer.borrow_mut().mark_submitted();
		}
	}

	pub(crate) fn integration_ms(&self) -> Option<f64> {
		self.integration_timer.as_ref()?.borrow().last_ms()
	}

	pub(crate) fn resolve_ms(&self) -> Option<f64> {
		self.resolve_timer.as_ref()?.borrow().last_ms()
	}

	pub(crate) fn allocation_bytes(&self) -> u64 {
		self.scatter.allocation_bytes + self.distance.allocation_bytes
	}

	pub(crate) fn record_integrate(
		&self,
		command: vk::CommandBuffer,
		depth: &VulkanDepthBuffer,
		extent: vk::Extent2D,
	) {
		let depth_read = depth_barrier(depth.image())
			.old_layout(DEPTH_ATTACHMENT)
			.new_layout(DEPTH_LAYOUT)
			.src_access_mask(DEPTH_WRITE)
			.dst_access_mask(vk::AccessFlags::SHADER_READ);
		let to_write = [&self.scatter, &self.distance].map(FogImage::discard_for_write);
		let to_sample = [&self.scatter, &self.distance].map(FogImage::sample_after_write);
		let half = half_extent(extent);
		unsafe {
			if let Some(timer) = &self.integration_timer {
				timer.borrow().record_begin(command);
			}
			self.device.cmd_pipeline_barrier(
				command,
				DEPTH_TESTS,
				COMPUTE | FRAGMENT,
				vk::DependencyFlags::empty(),
				&[],
				&[],
				&[depth_read],
			);
			self.device.cmd_pipeline_barrier(
				command,
				vk::PipelineStageFlags::TOP_OF_PIPE,
				COMPUTE,
				vk::DependencyFlags::empty(),
				&[],
				&[],
				&to_write,
			);
			self.passes
				.record_integrate(command, half.width.div_ceil(8), half.height.div_ceil(8));
			self.device.cmd_pipeline_barrier(
				command,
				COMPUTE,
				FRAGMENT,
				vk::DependencyFlags::empty(),
				&[],
				&[],
				&to_sample,
			);
			if let Some(timer) = &self.integration_timer {
				timer.borrow().record_end(command);
			}
		}
	}

	pub(crate) fn record_resolve(
		&self,
		command: vk::CommandBuffer,
		color: vk::RenderingAttachmentInfo<'_>,
		region: vk::Rect2D,
	) {
		let dependency = vk::MemoryBarrier::default()
			.src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
			.dst_access_mask(
				vk::AccessFlags::COLOR_ATTACHMENT_READ | vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
			);
		let colors = [color.load_op(vk::AttachmentLoadOp::LOAD)];
		let rendering = vk::RenderingInfo::default()
			.render_area(region)
			.layer_count(1)
			.color_attachments(&colors);
		let color_output = vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT;
		unsafe {
			if let Some(timer) = &self.resolve_timer {
				timer.borrow().record_begin(command);
			}
			self.device.cmd_pipeline_barrier(
				command,
				color_output,
				color_output,
				vk::DependencyFlags::BY_REGION,
				&[dependency],
				&[],
				&[],
			);
			self.device.cmd_begin_rendering(command, &rendering);
			self.passes.record_resolve(command);
			self.device.cmd_end_rendering(command);
			if let Some(timer) = &self.resolve_timer {
				timer.borrow().record_end(command);
			}
		}
	}

	pub(crate) fn resume_depth(&self, command: vk::CommandBuffer, image: vk::Image) {
		let barrier = depth_barrier(image)
			.old_layout(DEPTH_LAYOUT)
			.new_layout(DEPTH_ATTACHMENT)
			.src_access_mask(vk::AccessFlags::SHADER_READ)
			.dst_access_mask(vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_READ | DEPTH_WRITE);
		unsafe {
			self.device.cmd_pipeline_barrier(
				command,
				FRAGMENT | COMPUTE,
				DEPTH_TESTS,
				vk::DependencyFlags::empty(),
				&[],
				&[],
				&[barrier],
			);
		}
	}
}

pub(crate) fn half_extent(extent: vk::Extent2D) -> vk::Extent2D {
	vk::Extent2D {
		width: extent.width.div_ceil(2),
		height: extent.height.div_ceil(2),
	}
}

fn depth_barrier(image: vk::Image) -> vk::ImageMemoryBarrier<'static> {
	vk::ImageMemoryBarrier::default()
		.image(image)
		.src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
		.dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
		.subresource_range(
			vk::ImageSubresourceRange::default()
				.aspect_mask(vk::ImageAspectFlags::DEPTH)
				.level_count(1)
				.layer_count(1),
		)
}
