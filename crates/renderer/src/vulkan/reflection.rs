//! Optional single-bounce world reflection. The main and mirrored views share
//! scene storage, shadow images and pipelines, but use distinct descriptor sets.

use ash::{Device, Instance, vk};
use glam::{Mat4, Vec3};

use super::{
	CameraUniform, LightingUniform, VulkanBuffer, VulkanBufferError, VulkanCamera,
	VulkanDepthBuffer, VulkanDevice, atmosphere::SampledImage, exposure::HDR_COLOR,
};

/// A box-projected environment capture centered in world space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReflectionProbe {
	pub center: [f32; 3],
	pub half_extents: [f32; 3],
	pub intensity: f32,
}

impl ReflectionProbe {
	pub(crate) fn validate(self) -> Result<(), String> {
		if !(0.0..=1.0).contains(&self.intensity) {
			return Err("Reflection probe intensity must be between 0 and 1".into());
		}
		for (center, half) in self.center.into_iter().zip(self.half_extents) {
			let low = center - half;
			let high = center + half;
			if !(low.is_finite() && high.is_finite() && low < center && center < high) {
				return Err("Reflection probe requires finite bounds and positive half extents".into());
			}
		}
		Ok(())
	}
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct ReflectionUniform {
	pub(super) sky: [f32; 4],
	pub(super) probe_center: [f32; 4],
	pub(super) probe_extents: [f32; 4],
	pub(super) plane: [f32; 4],
	pub(super) viewport: [f32; 4],
}

const IMAGE_BUDGET: u64 = 16 * 1024 * 1024;

pub(crate) fn planar_extent(view: vk::Extent2D) -> vk::Extent2D {
	let half = |n: u32| n.div_ceil(2).clamp(1, 1024);
	vk::Extent2D { width: half(view.width), height: half(view.height) }
}

fn mirror(camera: &CameraUniform, height: f32) -> CameraUniform {
	let mut transform = Mat4::from_scale(Vec3::new(1.0, -1.0, 1.0));
	transform.w_axis.y = 2.0 * height;
	CameraUniform::from_view_projection(Mat4::from_cols_array(&camera.view_projection) * transform)
}

pub(crate) struct PlanarTarget {
	device: Device,
	extent: vk::Extent2D,
	format: vk::Format,
	color: SampledImage,
	depth: VulkanDepthBuffer,
	view: VulkanBuffer,
	lighting: VulkanBuffer,
	sampler: vk::Sampler,
	pool: vk::DescriptorPool,
	descriptor: vk::DescriptorSet,
	_metrics: Vec<engine_logger::metrics::ResourceGuard>,
}

impl PlanarTarget {
	pub(crate) fn new(
		instance: &Instance,
		device: &VulkanDevice,
		layout: vk::DescriptorSetLayout,
		extent: vk::Extent2D,
		format: vk::Format,
	) -> Result<Box<Self>, String> {
		let raw = device.raw();
		let props = unsafe { instance.get_physical_device_format_properties(device.physical_device(), format) };
		let required = vk::FormatFeatureFlags::COLOR_ATTACHMENT | vk::FormatFeatureFlags::SAMPLED_IMAGE;
		if !props.optimal_tiling_features.contains(required) {
			return Err("Planar reflections require a sampleable world color format".into());
		}
		let depth = VulkanDepthBuffer::new(instance, device, extent).map_err(|e| e.to_string())?;
		let color = SampledImage::allocate(
			device, extent, format, if format == HDR_COLOR { 8 } else { 4 },
			"Planar reflection color", IMAGE_BUDGET.saturating_sub(depth.allocation_bytes()),
			vk::ImageUsageFlags::COLOR_ATTACHMENT,
		)?;
		let uniform = |size| VulkanBuffer::new(
			instance, device, size, vk::BufferUsageFlags::UNIFORM_BUFFER,
			vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
		).map_err(|e| e.to_string());
		let mut target = Box::new(Self {
			device: raw.clone(), extent, format, color, depth,
			view: uniform(size_of::<CameraUniform>() as u64)?,
			lighting: uniform(size_of::<LightingUniform>() as u64)?,
			sampler: vk::Sampler::null(),
			pool: vk::DescriptorPool::null(),
			descriptor: vk::DescriptorSet::null(),
			_metrics: Vec::new(),
		});
		let fail = |error| format!("Prepare planar reflection: {error:?}");
		let filter = if props.optimal_tiling_features.contains(vk::FormatFeatureFlags::SAMPLED_IMAGE_FILTER_LINEAR) {
			vk::Filter::LINEAR
		} else {
			vk::Filter::NEAREST
		};
		let sampler = vk::SamplerCreateInfo::default()
			.mag_filter(filter)
			.min_filter(filter)
			.address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
			.address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE);
		target.sampler = unsafe { raw.create_sampler(&sampler, None) }.map_err(fail)?;
		let sizes = VulkanCamera::pool_sizes();
		let pool = vk::DescriptorPoolCreateInfo::default().max_sets(1).pool_sizes(&sizes);
		target.pool = unsafe { raw.create_descriptor_pool(&pool, None) }.map_err(fail)?;
		let layouts = [layout];
		let allocate = vk::DescriptorSetAllocateInfo::default()
			.descriptor_pool(target.pool).set_layouts(&layouts);
		target.descriptor = unsafe { raw.allocate_descriptor_sets(&allocate) }.map_err(fail)?[0];
		target._metrics = vec![
			crate::metrics::object(raw, "sampler", target.sampler, "Planar reflection", ""),
			crate::metrics::object(raw, "descriptor_pool", target.pool, "Mirrored view", "max_sets=1"),
			crate::metrics::object(raw, "descriptor_set", target.descriptor, "Mirrored view", ""),
		];
		Ok(target)
	}

	pub(crate) fn accepts(&self, extent: vk::Extent2D, format: vk::Format) -> bool {
		self.extent == extent && self.format == format
	}

	pub(super) fn allocation_bytes(&self) -> u64 {
		self.color.allocation_bytes + self.depth.allocation_bytes()
	}

	pub(super) fn descriptor(&self) -> vk::DescriptorImageInfo {
		vk::DescriptorImageInfo::default()
			.image_view(self.color.view)
			.sampler(self.sampler)
			.image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
	}

	/// Called after waiting on the frame fence. Copy current local shadows and
	/// probes, but never copy the target's own sampler into the capture pass.
	pub(super) fn prepare(
		&self,
		camera: &VulkanCamera,
		main: &CameraUniform,
		mut lights: LightingUniform,
	) -> Result<(), VulkanBufferError> {
		let view = mirror(main, lights.reflections.plane[0]);
		lights.set_fog_camera(&view);
		lights.set_restoration_active(false);
		lights.reflections.plane[3] = 1.0;
		self.view.write(&[view])?;
		self.lighting.write(&[lights])?;
		let buffers = [&self.view, &self.lighting].map(|buffer| {
			vk::DescriptorBufferInfo::default().buffer(buffer.raw()).range(buffer.size())
		});
		let writes = [0, 1].map(|binding| vk::WriteDescriptorSet::default()
			.dst_set(self.descriptor)
			.dst_binding(binding)
			.descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
			.buffer_info(std::slice::from_ref(&buffers[binding as usize])));
		let copies = [2, 3, 4, 5, 6, 7, 8, 9, 10].map(|binding| vk::CopyDescriptorSet::default()
			.src_set(camera.descriptor_set())
			.src_binding(if binding == 9 { 3 } else { binding })
			.dst_set(self.descriptor)
			.dst_binding(binding)
			.descriptor_count(1));
		unsafe { self.device.update_descriptor_sets(&writes, &copies) };
		Ok(())
	}

	pub(super) fn record<T>(&self, command: vk::CommandBuffer, draw: impl FnOnce(vk::DescriptorSet) -> T) -> T {
		let color = vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL;
		let depth = vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL;
		let color_write = vk::AccessFlags::COLOR_ATTACHMENT_WRITE;
		let color_output = vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT;
		let barriers = [
			self.color.barrier().old_layout(vk::ImageLayout::UNDEFINED)
				.new_layout(color).dst_access_mask(color_write),
			vk::ImageMemoryBarrier::default().image(self.depth.image())
				.src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
				.dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
				.subresource_range(vk::ImageSubresourceRange::default()
					.aspect_mask(vk::ImageAspectFlags::DEPTH).level_count(1).layer_count(1))
				.old_layout(vk::ImageLayout::UNDEFINED)
				.new_layout(depth)
				.dst_access_mask(vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE),
		];
		let colors = [vk::RenderingAttachmentInfo::default()
			.image_view(self.color.view).image_layout(color)
			.load_op(vk::AttachmentLoadOp::CLEAR).store_op(vk::AttachmentStoreOp::STORE)
			.clear_value(vk::ClearValue { color: vk::ClearColorValue { float32: [0.0; 4] } })];
		let depth_attachment = vk::RenderingAttachmentInfo::default()
			.image_view(self.depth.view()).image_layout(depth)
			.load_op(vk::AttachmentLoadOp::CLEAR).store_op(vk::AttachmentStoreOp::DONT_CARE)
			.clear_value(vk::ClearValue {
				depth_stencil: vk::ClearDepthStencilValue { depth: 1.0, stencil: 0 },
			});
		let region = vk::Rect2D { offset: vk::Offset2D::default(), extent: self.extent };
		let rendering = vk::RenderingInfo::default().render_area(region).layer_count(1)
			.color_attachments(&colors).depth_attachment(&depth_attachment);
		let viewport = vk::Viewport {
			width: self.extent.width as f32, height: self.extent.height as f32,
			max_depth: 1.0, ..Default::default()
		};
		unsafe {
			self.device.cmd_pipeline_barrier(
				command, vk::PipelineStageFlags::TOP_OF_PIPE,
				color_output | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
				vk::DependencyFlags::empty(), &[], &[], &barriers,
			);
			self.device.cmd_begin_rendering(command, &rendering);
			self.device.cmd_set_scissor(command, 0, &[region]);
			self.device.cmd_set_viewport(command, 0, &[viewport]);
		}
		let result = draw(self.descriptor);
		let ready = self.color.barrier().old_layout(color)
			.new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
			.src_access_mask(color_write).dst_access_mask(vk::AccessFlags::SHADER_READ);
		unsafe {
			self.device.cmd_end_rendering(command);
			self.device.cmd_pipeline_barrier(
				command, color_output, vk::PipelineStageFlags::FRAGMENT_SHADER,
				vk::DependencyFlags::empty(), &[], &[], &[ready],
			);
		}
		result
	}
}

impl Drop for PlanarTarget {
	fn drop(&mut self) {
		unsafe {
			self.device.destroy_descriptor_pool(self.pool, None);
			self.device.destroy_sampler(self.sampler, None);
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn probe_requires_finite_noncollapsed_bounds_and_unit_weight() {
		let probe = ReflectionProbe { center: [2.0; 3], half_extents: [1.0; 3], intensity: 1.0 };
		assert!(probe.validate().is_ok());
		for invalid in [
			ReflectionProbe { center: [f32::NAN; 3], ..probe },
			ReflectionProbe { half_extents: [0.0; 3], ..probe },
			ReflectionProbe { half_extents: [f32::INFINITY; 3], ..probe },
			ReflectionProbe { center: [f32::MAX; 3], ..probe },
			ReflectionProbe { intensity: 1.1, ..probe },
			ReflectionProbe { intensity: -0.1, ..probe },
		] {
			assert!(invalid.validate().is_err());
		}
	}

	#[test]
	fn planar_target_is_bounded_and_mirrored_projection_fixes_the_plane() {
		let extent = |width, height| vk::Extent2D { width, height };
		assert_eq!(planar_extent(extent(1921, 1080)), extent(961, 540));
		assert_eq!(planar_extent(extent(7680, 4320)), extent(1024, 1024));
		assert!(1024 * 1024 * 12 < IMAGE_BUDGET);
		let eye = [1., 3., 5.];
		let focus = [0., 1., 0.];
		let up = [0., 1., 0.];
		for camera in [
			CameraUniform::orthographic(eye, focus, up, 3., 1.5, 0.1, 100.),
			CameraUniform::perspective(eye, focus, up, 1., 1.5, 0.1, 100.),
		] {
			let reflected = Mat4::from_cols_array(&mirror(&camera, 1.0).view_projection);
			let direct = Mat4::from_cols_array(&camera.view_projection);
			assert!(reflected.determinant() * direct.determinant() < 0.0);
			for y in [1.0, 2.5, -1.0] {
				let a = reflected.project_point3(Vec3::new(0.5, y, 0.0));
				let b = direct.project_point3(Vec3::new(0.5, 2.0 - y, 0.0));
				assert!((a - b).length() < 1e-5);
			}
		}
	}
}
