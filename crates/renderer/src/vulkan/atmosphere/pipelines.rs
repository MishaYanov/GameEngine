use ash::{Device, vk};

use super::{DEPTH_LAYOUT, FogImage, VulkanBuffer, VulkanDepthBuffer};
use crate::vulkan::exposure::{HDR_COLOR, create_shader, finish_pipeline};

pub(super) struct AtmospherePipelines {
	device: Device,
	sampler: vk::Sampler,
	pool: vk::DescriptorPool,
	integrate: AtmospherePass,
	resolve: AtmospherePass,
}

struct AtmospherePass {
	descriptor_layout: vk::DescriptorSetLayout,
	set: vk::DescriptorSet,
	pipeline_layout: vk::PipelineLayout,
	pipeline: vk::Pipeline,
}

impl AtmospherePipelines {
	pub(super) fn new(
		device: &Device,
		uniform: &VulkanBuffer,
		depth: &VulkanDepthBuffer,
		shadow: vk::DescriptorImageInfo,
		scatter: &FogImage,
		distance: &FogImage,
	) -> Result<Self, String> {
		let mut passes = Self {
			device: device.clone(),
			sampler: vk::Sampler::null(),
			pool: vk::DescriptorPool::null(),
			integrate: AtmospherePass::empty(),
			resolve: AtmospherePass::empty(),
		};
		let failure = |error| format!("Prepare volumetric passes: {error:?}");
		let sampler = vk::SamplerCreateInfo::default()
			.mag_filter(vk::Filter::NEAREST)
			.min_filter(vk::Filter::NEAREST);
		passes.sampler = unsafe { device.create_sampler(&sampler, None) }.map_err(failure)?;
		let types = [
			(vk::DescriptorType::UNIFORM_BUFFER, 2),
			(vk::DescriptorType::COMBINED_IMAGE_SAMPLER, 5),
			(vk::DescriptorType::STORAGE_IMAGE, 2),
		];
		let sizes = types.map(|(ty, descriptor_count)| vk::DescriptorPoolSize {
			ty,
			descriptor_count,
		});
		passes.pool = unsafe {
			device.create_descriptor_pool(
				&vk::DescriptorPoolCreateInfo::default()
					.max_sets(2)
					.pool_sizes(&sizes),
				None,
			)
		}
		.map_err(failure)?;
		let sampled = vk::DescriptorType::COMBINED_IMAGE_SAMPLER;
		let storage = vk::DescriptorType::STORAGE_IMAGE;
		let uniform_buffer = [vk::DescriptorBufferInfo::default()
			.buffer(uniform.raw())
			.range(uniform.size())];
		let depth = [vk::DescriptorImageInfo::default()
			.image_view(depth.view())
			.sampler(passes.sampler)
			.image_layout(DEPTH_LAYOUT)];
		let sampled_scatter = [vk::DescriptorImageInfo::default()
			.image_view(scatter.view)
			.sampler(passes.sampler)
			.image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
		let sampled_distance = [sampled_scatter[0].image_view(distance.view)];
		let stored_scatter = [vk::DescriptorImageInfo::default()
			.image_view(scatter.view)
			.image_layout(vk::ImageLayout::GENERAL)];
		let stored_distance = [stored_scatter[0].image_view(distance.view)];
		passes.integrate.allocate(
			device,
			passes.pool,
			vk::ShaderStageFlags::COMPUTE,
			&[(1, sampled), (2, sampled), (3, storage), (4, storage)],
		)?;
		passes.resolve.allocate(
			device,
			passes.pool,
			vk::ShaderStageFlags::FRAGMENT,
			&[(1, sampled), (3, sampled), (4, sampled)],
		)?;
		let shadow = [shadow];
		let writes = [
			passes.integrate.uniform().buffer_info(&uniform_buffer),
			passes.integrate.image(1, sampled).image_info(&depth),
			passes.integrate.image(2, sampled).image_info(&shadow),
			passes
				.integrate
				.image(3, storage)
				.image_info(&stored_scatter),
			passes
				.integrate
				.image(4, storage)
				.image_info(&stored_distance),
			passes.resolve.uniform().buffer_info(&uniform_buffer),
			passes.resolve.image(1, sampled).image_info(&depth),
			passes
				.resolve
				.image(3, sampled)
				.image_info(&sampled_scatter),
			passes
				.resolve
				.image(4, sampled)
				.image_info(&sampled_distance),
		];
		unsafe { device.update_descriptor_sets(&writes, &[]) };
		passes.integrate.pipeline = create_integration(device, passes.integrate.pipeline_layout)?;
		passes.resolve.pipeline = create_resolve(device, passes.resolve.pipeline_layout)?;
		Ok(passes)
	}

	pub(super) fn record_integrate(
		&self,
		command: vk::CommandBuffer,
		groups_x: u32,
		groups_y: u32,
	) {
		unsafe {
			self.integrate
				.bind(&self.device, command, vk::PipelineBindPoint::COMPUTE);
			self.device.cmd_dispatch(command, groups_x, groups_y, 1);
		}
	}

	pub(super) fn record_resolve(&self, command: vk::CommandBuffer) {
		unsafe {
			self.resolve
				.bind(&self.device, command, vk::PipelineBindPoint::GRAPHICS);
			self.device.cmd_draw(command, 3, 1, 0, 0);
		}
	}
}

impl Drop for AtmospherePipelines {
	fn drop(&mut self) {
		unsafe {
			for pass in [&self.integrate, &self.resolve] {
				self.device.destroy_pipeline(pass.pipeline, None);
				self.device
					.destroy_pipeline_layout(pass.pipeline_layout, None);
			}
			self.device.destroy_descriptor_pool(self.pool, None);
			self.device
				.destroy_descriptor_set_layout(self.integrate.descriptor_layout, None);
			self.device
				.destroy_descriptor_set_layout(self.resolve.descriptor_layout, None);
			self.device.destroy_sampler(self.sampler, None);
		}
	}
}

impl AtmospherePass {
	fn empty() -> Self {
		Self {
			descriptor_layout: vk::DescriptorSetLayout::null(),
			set: vk::DescriptorSet::null(),
			pipeline_layout: vk::PipelineLayout::null(),
			pipeline: vk::Pipeline::null(),
		}
	}

	fn allocate(
		&mut self,
		device: &Device,
		pool: vk::DescriptorPool,
		stage: vk::ShaderStageFlags,
		images: &[(u32, vk::DescriptorType)],
	) -> Result<(), String> {
		let bindings = [(0, vk::DescriptorType::UNIFORM_BUFFER)]
			.into_iter()
			.chain(images.iter().copied())
			.map(|(binding, ty)| {
				vk::DescriptorSetLayoutBinding::default()
					.binding(binding)
					.descriptor_type(ty)
					.descriptor_count(1)
					.stage_flags(stage)
			})
			.collect::<Vec<_>>();
		let failure = |error| format!("Prepare volumetric descriptor layout: {error:?}");
		self.descriptor_layout = unsafe {
			device.create_descriptor_set_layout(
				&vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
				None,
			)
		}
		.map_err(failure)?;
		let layouts = [self.descriptor_layout];
		self.set = unsafe {
			device.allocate_descriptor_sets(
				&vk::DescriptorSetAllocateInfo::default()
					.descriptor_pool(pool)
					.set_layouts(&layouts),
			)
		}
		.map_err(failure)?[0];
		self.pipeline_layout = unsafe {
			device.create_pipeline_layout(
				&vk::PipelineLayoutCreateInfo::default().set_layouts(&layouts),
				None,
			)
		}
		.map_err(failure)?;
		Ok(())
	}

	fn uniform(&self) -> vk::WriteDescriptorSet<'static> {
		self.image(0, vk::DescriptorType::UNIFORM_BUFFER)
	}

	fn image(&self, binding: u32, ty: vk::DescriptorType) -> vk::WriteDescriptorSet<'static> {
		vk::WriteDescriptorSet::default()
			.dst_set(self.set)
			.dst_binding(binding)
			.descriptor_type(ty)
	}

	unsafe fn bind(&self, device: &Device, command: vk::CommandBuffer, at: vk::PipelineBindPoint) {
		unsafe {
			device.cmd_bind_pipeline(command, at, self.pipeline);
			device.cmd_bind_descriptor_sets(command, at, self.pipeline_layout, 0, &[self.set], &[]);
		}
	}
}

fn create_integration(device: &Device, layout: vk::PipelineLayout) -> Result<vk::Pipeline, String> {
	let mut shader = create_shader(
		device,
		include_bytes!(concat!(env!("OUT_DIR"), "/atmosphere-integrate.comp.spv")),
	)?;
	let stage = vk::PipelineShaderStageCreateInfo::default()
		.stage(vk::ShaderStageFlags::COMPUTE)
		.module(*shader.value_mut())
		.name(c"main");
	let info = vk::ComputePipelineCreateInfo::default()
		.stage(stage)
		.layout(layout);
	finish_pipeline(device, unsafe {
		device.create_compute_pipelines(vk::PipelineCache::null(), &[info], None)
	})
}

fn create_resolve(device: &Device, layout: vk::PipelineLayout) -> Result<vk::Pipeline, String> {
	let mut vertex = create_shader(
		device,
		include_bytes!(concat!(env!("OUT_DIR"), "/exposure-present.vert.spv")),
	)?;
	let mut fragment = create_shader(
		device,
		include_bytes!(concat!(env!("OUT_DIR"), "/atmosphere-resolve.frag.spv")),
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
	let vertices = vk::PipelineVertexInputStateCreateInfo::default();
	let assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
		.topology(vk::PrimitiveTopology::TRIANGLE_LIST);
	let viewport = vk::PipelineViewportStateCreateInfo::default()
		.viewport_count(1)
		.scissor_count(1);
	let raster = vk::PipelineRasterizationStateCreateInfo::default().line_width(1.0);
	let sampling = vk::PipelineMultisampleStateCreateInfo::default()
		.rasterization_samples(vk::SampleCountFlags::TYPE_1);
	let attachment = [vk::PipelineColorBlendAttachmentState::default()
		.blend_enable(true)
		.src_color_blend_factor(vk::BlendFactor::ONE)
		.dst_color_blend_factor(vk::BlendFactor::SRC_ALPHA)
		.color_blend_op(vk::BlendOp::ADD)
		.color_write_mask(
			vk::ColorComponentFlags::R | vk::ColorComponentFlags::G | vk::ColorComponentFlags::B,
		)];
	let blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&attachment);
	let states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
	let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&states);
	let formats = [HDR_COLOR];
	let mut rendering =
		vk::PipelineRenderingCreateInfo::default().color_attachment_formats(&formats);
	let info = vk::GraphicsPipelineCreateInfo::default()
		.push_next(&mut rendering)
		.stages(&stages)
		.vertex_input_state(&vertices)
		.input_assembly_state(&assembly)
		.viewport_state(&viewport)
		.rasterization_state(&raster)
		.multisample_state(&sampling)
		.color_blend_state(&blend)
		.dynamic_state(&dynamic)
		.layout(layout);
	finish_pipeline(device, unsafe {
		device.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None)
	})
}
