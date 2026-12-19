//! Immutable metallic-roughness bindings and their renderer-side validation.

use std::sync::Arc;

use ash::{Device, Instance, vk};

use super::{TextureColorSpace, VulkanBuffer, VulkanDevice, VulkanTexture};

const TEXTURE_COUNT: usize = 5;
const UNIFORM_BINDING: u32 = TEXTURE_COUNT as u32;

#[derive(Clone)]
pub struct PbrMaterialInput {
	pub metallic_factor: f32,
	pub roughness_factor: f32,
	pub occlusion_strength: f32,
	pub emissive_factor: [f32; 3],
	pub metallic_roughness_map: Option<Arc<VulkanTexture>>,
	pub occlusion_map: Option<Arc<VulkanTexture>>,
	pub emissive_map: Option<Arc<VulkanTexture>>,
	pub weathering: Option<PbrWeathering>,
}

impl Default for PbrMaterialInput {
	fn default() -> Self {
		Self {
			metallic_factor: 1.0,
			roughness_factor: 1.0,
			occlusion_strength: 1.0,
			emissive_factor: [0.0; 3],
			metallic_roughness_map: None,
			occlusion_map: None,
			emissive_map: None,
			weathering: None,
		}
	}
}

#[derive(Clone)]
pub struct PbrWeathering {
	pub base_color_linear: [f32; 3],
	pub metallic_factor: f32,
	pub roughness_factor: f32,
	pub strength: f32,
	pub mask: Arc<VulkanTexture>,
}

/// Set 3 for PBR color pipelines. Binding zero corresponds to the existing
/// normal map, and sets for camera, base color, and skinning stay compatible.
pub(crate) struct PbrMaterialLayout {
	device: Device,
	raw: vk::DescriptorSetLayout,
	_metrics: engine_logger::metrics::ResourceGuard,
}

impl PbrMaterialLayout {
	pub(crate) fn new(device: &Device) -> Result<Self, vk::Result> {
		let mut bindings = std::array::from_fn::<_, { TEXTURE_COUNT + 1 }, _>(|binding| {
			vk::DescriptorSetLayoutBinding::default()
				.binding(binding as u32)
				.descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
				.descriptor_count(1)
				.stage_flags(vk::ShaderStageFlags::FRAGMENT)
		});
		bindings[TEXTURE_COUNT] =
			bindings[TEXTURE_COUNT].descriptor_type(vk::DescriptorType::UNIFORM_BUFFER);
		let info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
		let raw = unsafe { device.create_descriptor_set_layout(&info, None)? };
		Ok(Self {
			device: device.clone(),
			raw,
			_metrics: crate::metrics::object(
				device,
				"descriptor_set_layout",
				raw,
				"PBR material descriptor layout",
				"",
			),
		})
	}

	pub(crate) fn raw(&self) -> vk::DescriptorSetLayout {
		self.raw
	}
}

impl Drop for PbrMaterialLayout {
	fn drop(&mut self) {
		unsafe { self.device.destroy_descriptor_set_layout(self.raw, None) };
	}
}

/// Keeps the sampled textures, uniform buffer, and descriptor layout alive
/// for exactly as long as the resolved material that uses the descriptor set.
pub struct VulkanPbrBinding {
	device: Device,
	pool: vk::DescriptorPool,
	set: vk::DescriptorSet,
	_uniform: VulkanBuffer,
	_textures: [Arc<VulkanTexture>; TEXTURE_COUNT],
	_layout: Arc<PbrMaterialLayout>,
	_metrics: [engine_logger::metrics::ResourceGuard; 2],
}

impl VulkanPbrBinding {
	pub const UNIFORM_BYTES: usize = size_of::<PbrUniform>();

	pub(crate) fn new(
		instance: &Instance,
		device: &VulkanDevice,
		layout: Arc<PbrMaterialLayout>,
		base: &Arc<VulkanTexture>,
		normal: Option<&Arc<VulkanTexture>>,
		input: PbrMaterialInput,
	) -> Result<Self, String> {
		let raw = device.raw();
		input.validate()?;
		if !base.belongs_to(raw) {
			return Err("PBR base texture belongs to a different render device".into());
		}
		let map_inputs = [
			normal,
			input.metallic_roughness_map.as_ref(),
			input.occlusion_map.as_ref(),
			input.emissive_map.as_ref(),
			input.weathering.as_ref().map(|layer| &layer.mask),
		];
		let color_spaces = [
			TextureColorSpace::Linear,
			TextureColorSpace::Linear,
			TextureColorSpace::Linear,
			TextureColorSpace::Srgb,
			TextureColorSpace::Linear,
		];
		for (texture, color_space) in map_inputs.into_iter().zip(color_spaces) {
			if texture.is_some_and(|texture| {
				!texture.belongs_to(raw) || texture.color_space() != color_space
			}) {
				return Err(
					"PBR texture belongs to a different device or uses the wrong color space"
						.into(),
				);
			}
		}
		let textures = map_inputs.map(|texture| Arc::clone(texture.unwrap_or(base)));
		let payload = PbrUniform::from_input(&input);
		let uniform = VulkanBuffer::new(
			instance,
			device,
			Self::UNIFORM_BYTES as u64,
			vk::BufferUsageFlags::UNIFORM_BUFFER,
			vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
		)
		.map_err(|error| error.to_string())?;
		uniform
			.write(&[payload])
			.map_err(|error| error.to_string())?;

		let pool_sizes = [
			vk::DescriptorPoolSize {
				ty: vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
				descriptor_count: TEXTURE_COUNT as u32,
			},
			vk::DescriptorPoolSize {
				ty: vk::DescriptorType::UNIFORM_BUFFER,
				descriptor_count: 1,
			},
		];
		let pool_info = vk::DescriptorPoolCreateInfo::default()
			.max_sets(1)
			.pool_sizes(&pool_sizes);
		let pool = unsafe { raw.create_descriptor_pool(&pool_info, None) }
			.map_err(|error| format!("Create PBR descriptor pool: {error:?}"))?;
		let pool = super::rollback::Rollback::new(pool, |pool| unsafe {
			raw.destroy_descriptor_pool(pool, None);
		});
		let layouts = [layout.raw()];
		let mut pool = pool;
		let allocate = vk::DescriptorSetAllocateInfo::default()
			.descriptor_pool(*pool.value_mut())
			.set_layouts(&layouts);
		let set = unsafe { raw.allocate_descriptor_sets(&allocate) }
			.map_err(|error| format!("Allocate PBR descriptor set: {error:?}"))?[0];
		let images = textures
			.each_ref()
			.map(|texture| texture.sampled_image_info());
		let buffer = [vk::DescriptorBufferInfo::default()
			.buffer(uniform.raw())
			.range(Self::UNIFORM_BYTES as u64)];
		let mut writes = std::array::from_fn::<_, { TEXTURE_COUNT + 1 }, _>(|binding| {
			vk::WriteDescriptorSet::default()
				.dst_set(set)
				.dst_binding(binding as u32)
				.descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
		});
		for (binding, image) in images.iter().enumerate() {
			writes[binding] = writes[binding].image_info(std::slice::from_ref(image));
		}
		writes[TEXTURE_COUNT] = writes[TEXTURE_COUNT]
			.dst_binding(UNIFORM_BINDING)
			.descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
			.buffer_info(&buffer);
		unsafe { raw.update_descriptor_sets(&writes, &[]) };
		let pool = pool.into_inner();
		Ok(Self {
			device: raw.clone(),
			pool,
			set,
			_uniform: uniform,
			_textures: textures,
			_layout: layout,
			_metrics: [
				crate::metrics::object(
					raw,
					"descriptor_pool",
					pool,
					"PBR material descriptors",
					"",
				),
				crate::metrics::object(raw, "descriptor_set", set, "PBR material descriptor", ""),
			],
		})
	}

	pub(crate) fn set(&self) -> vk::DescriptorSet {
		self.set
	}
}

impl Drop for VulkanPbrBinding {
	fn drop(&mut self) {
		unsafe { self.device.destroy_descriptor_pool(self.pool, None) };
	}
}

impl PbrMaterialInput {
	fn validate(&self) -> Result<(), String> {
		let unit = |value: f32| (0.0..=1.0).contains(&value);
		if ![
			self.metallic_factor,
			self.roughness_factor,
			self.occlusion_strength,
		]
		.into_iter()
		.chain(self.emissive_factor)
		.all(unit)
		{
			return Err("PBR factors must be finite and between zero and one".into());
		}
		if let Some(layer) = &self.weathering {
			if ![
				layer.metallic_factor,
				layer.roughness_factor,
				layer.strength,
			]
			.into_iter()
			.chain(layer.base_color_linear)
			.all(unit)
			{
				return Err(
					"PBR weathering factors must be finite and between zero and one".into(),
				);
			}
		}
		Ok(())
	}
}

/// Mirrors PbrMaterialUniform at set 3, binding 5 in the color fragment shader.
#[repr(C, align(16))]
struct PbrUniform {
	material: [f32; 4],
	emissive: [f32; 4],
	weathering_color: [f32; 4],
	weathering_factors: [f32; 4],
	map_flags: [u32; 4],
}

impl PbrUniform {
	fn from_input(input: &PbrMaterialInput) -> Self {
		let weathering = input.weathering.as_ref();
		let [red, green, blue] = input.emissive_factor;
		let [r, g, b] = weathering.map_or([0.0; 3], |weathering| weathering.base_color_linear);
		Self {
			material: [
				input.metallic_factor,
				input.roughness_factor,
				input.occlusion_strength,
				0.0,
			],
			emissive: [red, green, blue, 0.0],
			weathering_color: [r, g, b, 0.0],
			weathering_factors: weathering.map_or([0.0; 4], |layer| {
				[
					layer.metallic_factor,
					layer.roughness_factor,
					layer.strength,
					0.0,
				]
			}),
			map_flags: [
				u32::from(input.metallic_roughness_map.is_some()),
				u32::from(input.occlusion_map.is_some()),
				u32::from(input.emissive_map.is_some()),
				u32::from(weathering.is_some()),
			],
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn pbr_uniform_has_gl_tf_defaults_and_std140_offsets() {
		let input = PbrMaterialInput::default();
		assert!(input.validate().is_ok());
		let uniform = PbrUniform::from_input(&input);
		assert_eq!(uniform.material, [1.0, 1.0, 1.0, 0.0]);
		assert_eq!(uniform.emissive, [0.0; 4]);
		assert_eq!(uniform.map_flags, [0; 4]);
		assert_eq!(VulkanPbrBinding::UNIFORM_BYTES, 80);
		assert_eq!(std::mem::offset_of!(PbrUniform, map_flags), 64);
		assert_eq!(std::mem::align_of::<PbrUniform>(), 16);
	}

	#[test]
	fn nonfinite_materials_fail_before_descriptor_allocation() {
		for invalid in [f32::NAN, f32::INFINITY, -0.5, 1.5] {
			let input = PbrMaterialInput {
				roughness_factor: invalid,
				..Default::default()
			};
			assert!(input.validate().is_err());
		}
	}

	#[test]
	#[ignore = "requires a Vulkan 1.3 GPU and validation-layer SDK"]
	fn mip_upload_and_pbr_pipelines_run_on_the_device_without_a_surface() {
		use crate::{
			Rgba8MipUpload,
			vulkan::{VulkanInstance, VulkanMaterialLayout, VulkanMaterialPipelines},
		};
		use ash::ext::debug_utils;
		use std::{
			ffi::CStr,
			sync::atomic::{AtomicUsize, Ordering},
		};

		static ERRORS: AtomicUsize = AtomicUsize::new(0);
		unsafe extern "system" fn report(
			_: vk::DebugUtilsMessageSeverityFlagsEXT,
			_: vk::DebugUtilsMessageTypeFlagsEXT,
			data: *const vk::DebugUtilsMessengerCallbackDataEXT<'_>,
			_: *mut std::ffi::c_void,
		) -> vk::Bool32 {
			if let Some(data) = unsafe { data.as_ref() } {
				eprintln!("{:?}", unsafe { CStr::from_ptr(data.p_message) });
				ERRORS.fetch_add(1, Ordering::Relaxed);
			}
			vk::FALSE
		}
		let instance = VulkanInstance::new().unwrap();
		let raw = instance.raw();
		let debug = debug_utils::Instance::new(instance.entry(), raw);
		let error_report = unsafe {
			debug
				.create_debug_utils_messenger(
					&vk::DebugUtilsMessengerCreateInfoEXT::default()
						.message_severity(vk::DebugUtilsMessageSeverityFlagsEXT::ERROR)
						.message_type(vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION)
						.pfn_user_callback(Some(report)),
					None,
				)
				.unwrap()
		};
		let device = VulkanDevice::new(raw).unwrap();
		let format = Arc::new(VulkanMaterialLayout::new(device.raw()).unwrap());
		let layout = Arc::new(PbrMaterialLayout::new(device.raw()).unwrap());
		let mip_upload = Rgba8MipUpload {
			width: 9,
			height: 5,
			levels: &[&[90; 180], &[134; 32], &[157; 8], &[106; 4]],
			color_space: TextureColorSpace::Srgb,
		};
		let texture = Arc::new(
			VulkanTexture::from_rgba8_mips(raw, &device, Arc::clone(&format), mip_upload).unwrap(),
		);
		assert_eq!(texture.mip_levels(), 4);
		assert_eq!(texture.payload_bytes(), 224);
		assert!(texture.allocation_bytes() >= texture.payload_bytes());
		let mask_upload = Rgba8MipUpload {
			width: 1,
			height: 1,
			levels: &[&[128, 128, 128, 255]],
			color_space: TextureColorSpace::Linear,
		};
		let mask = Arc::new(
			VulkanTexture::from_rgba8_mips(raw, &device, Arc::clone(&format), mask_upload).unwrap(),
		);
		let weak_mask = Arc::downgrade(&mask);
		let input = PbrMaterialInput {
			weathering: Some(PbrWeathering {
				mask,
				base_color_linear: [0.2, 0.3, 0.4],
				metallic_factor: 0.0,
				roughness_factor: 0.7,
				strength: 0.6,
			}),
			..PbrMaterialInput::default()
		};
		let binding =
			VulkanPbrBinding::new(raw, &device, Arc::clone(&layout), &texture, None, input)
				.unwrap();
		assert!(weak_mask.upgrade().is_some());
		drop(binding);
		assert!(weak_mask.upgrade().is_none());
		let properties = unsafe { raw.get_physical_device_properties(device.physical_device()) };
		let name = unsafe { CStr::from_ptr(properties.device_name.as_ptr()) };
		println!(
			"{name:?}: {} logical and {} allocated mip bytes",
			texture.payload_bytes(),
			texture.allocation_bytes()
		);

		let graphics = device.queue_families().graphics;
		let queues = [vk::DeviceQueueCreateInfo::default()
			.queue_family_index(graphics)
			.queue_priorities(&[1.0])];
		let mut dynamic_rendering =
			vk::PhysicalDeviceDynamicRenderingFeatures::default().dynamic_rendering(true);
		let info = vk::DeviceCreateInfo::default()
			.queue_create_infos(&queues)
			.push_next(&mut dynamic_rendering);
		let graphics_device =
			unsafe { raw.create_device(device.physical_device(), &info, None) }.unwrap();
		let stage_flags = [
			vk::ShaderStageFlags::VERTEX,
			vk::ShaderStageFlags::FRAGMENT,
			vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
			vk::ShaderStageFlags::FRAGMENT,
			vk::ShaderStageFlags::FRAGMENT,
			vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
		];
		let components = std::array::from_fn::<_, 11, _>(|binding| {
			vk::DescriptorSetLayoutBinding::default()
				.binding(binding as u32)
				.descriptor_count(1)
				.stage_flags(
					stage_flags
						.get(binding)
						.copied()
						.unwrap_or(vk::ShaderStageFlags::FRAGMENT),
				)
				.descriptor_type(match binding {
					3 | 4 | 7..=10 => vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
					6 => vk::DescriptorType::STORAGE_BUFFER,
					_ => vk::DescriptorType::UNIFORM_BUFFER,
				})
		});
		let camera_info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&components);
		let camera_layout =
			unsafe { graphics_device.create_descriptor_set_layout(&camera_info, None) }.unwrap();
		let base_layout = VulkanMaterialLayout::new(&graphics_device).unwrap();
		let pbr_layout = PbrMaterialLayout::new(&graphics_device).unwrap();
		let mut pipelines = VulkanMaterialPipelines::new(
			&graphics_device,
			vk::Format::B8G8R8A8_SRGB,
			vk::Format::D32_SFLOAT,
			camera_layout,
			base_layout.raw(),
		)
		.unwrap();
		pipelines
			.prepare_pbr(
				&graphics_device,
				camera_layout,
				base_layout.raw(),
				pbr_layout.raw(),
			)
			.unwrap();
		pipelines
			.prepare_pbr(
				&graphics_device,
				camera_layout,
				base_layout.raw(),
				pbr_layout.raw(),
			)
			.unwrap();
		drop(pipelines);
		drop(pbr_layout);
		drop(base_layout);
		unsafe {
			graphics_device.destroy_descriptor_set_layout(camera_layout, None);
			graphics_device.destroy_device(None);
		}
		drop(texture);
		drop(layout);
		drop(format);
		drop(device);
		unsafe { debug.destroy_debug_utils_messenger(error_report, None) };
		assert_eq!(ERRORS.load(Ordering::Relaxed), 0);
	}
}
