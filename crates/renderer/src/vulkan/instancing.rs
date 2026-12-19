use std::mem::{offset_of, size_of};

use ash::vk;

use super::RenderObject;

/// Per-instance vertex input. Static meshes use locations 3–7 and 10–13.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct InstanceData {
	model: [f32; 16],
	tint: [f32; 4],
	// Keep both shadow controls in location 10. Shadows never fetch location 11.
	surface: [f32; 4],
	shading: [f32; 4],
	reflection: [f32; 2],
	material_effect: u32,
}

impl InstanceData {
	pub fn from_object(object: &RenderObject<'_>) -> Self {
		let mut tint = object.transform().base_color_factor;
		for (component, material) in tint.iter_mut().zip(object.material().base_color_factor()) {
			*component *= material;
		}
		let controls = object.surface_controls();
		Self {
			model: object.transform().model,
			tint,
			surface: [
				object.saturation(),
				object.restoration_weight(),
				controls.dissolve,
				controls.displacement,
			],
			shading: [
				controls.texture_contribution,
				controls.normal_strength,
				controls.emission_intensity,
				controls.transparency,
			],
			reflection: [controls.reflection, controls.planar_reflection],
			material_effect: object.material_effect(),
		}
	}

	pub fn binding_description() -> vk::VertexInputBindingDescription {
		vk::VertexInputBindingDescription {
			binding: 1,
			stride: size_of::<Self>() as u32,
			input_rate: vk::VertexInputRate::INSTANCE,
		}
	}

	pub fn attribute_descriptions() -> [vk::VertexInputAttributeDescription; 5] {
		std::array::from_fn(|i| vk::VertexInputAttributeDescription {
			location: 3 + i as u32,
			binding: 1,
			format: vk::Format::R32G32B32A32_SFLOAT,
			offset: if i < 4 {
				(i * 16) as u32
			} else {
				offset_of!(Self, tint) as u32
			},
		})
	}

	pub fn surface_attribute() -> vk::VertexInputAttributeDescription {
		vk::VertexInputAttributeDescription {
			location: 10,
			binding: 1,
			format: vk::Format::R32G32B32A32_SFLOAT,
			offset: offset_of!(Self, surface) as u32,
		}
	}

	pub fn shading_attribute() -> vk::VertexInputAttributeDescription {
		vk::VertexInputAttributeDescription {
			location: 11,
			binding: 1,
			format: vk::Format::R32G32B32A32_SFLOAT,
			offset: offset_of!(Self, shading) as u32,
		}
	}

	pub fn reflection_attribute() -> vk::VertexInputAttributeDescription {
		vk::VertexInputAttributeDescription {
			location: 12,
			binding: 1,
			format: vk::Format::R32G32_SFLOAT,
			offset: offset_of!(Self, reflection) as u32,
		}
	}

	pub fn effect_attribute() -> vk::VertexInputAttributeDescription {
		vk::VertexInputAttributeDescription {
			location: 13,
			binding: 1,
			format: vk::Format::R32_UINT,
			offset: offset_of!(Self, material_effect) as u32,
		}
	}
}

/// Actual submitted work; GPU time belongs to a previously completed frame.
/// It excludes CPU work, image acquisition, presentation and display pacing.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DrawMetrics {
	pub draw_calls: u64,
	pub instances: u64,
	pub triangles: u64,
	pub instanced_draw_calls: u64,
	pub skinned_draw_calls: u64,
	pub water_draw_calls: u64,
	pub pbr_draw_calls: u64,
	pub directional_shadow_draw_calls: u64,
	pub directional_shadow_triangles: u64,
	pub near_directional_shadow_draw_calls: u64,
	pub near_directional_shadow_allocation_bytes: u64,
	pub local_shadow_draw_calls: u64,
	pub planar_reflection_draw_calls: u64,
	pub planar_reflection_allocation_bytes: u64,
	pub exposure_draw_calls: u64,
	pub exposure_meter_dispatches: u64,
	pub atmosphere_integration_dispatches: u64,
	pub atmosphere_ray_steps: u32,
	pub atmosphere_resolve_draw_calls: u64,
	pub atmosphere_resolution: [u32; 2],
	pub atmosphere_allocation_bytes: u64,
	pub atmosphere_integration_gpu_ms: Option<f64>,
	pub atmosphere_resolve_gpu_ms: Option<f64>,
	pub skin_palette_matrices: u64,
	pub gpu_time_ms: Option<f64>,
	pub gpu_timestamps_supported: bool,
}

impl DrawMetrics {
	pub(super) fn add_color_work(&mut self, pass: Self) {
		self.draw_calls += pass.draw_calls;
		self.triangles += pass.triangles;
		self.instanced_draw_calls += pass.instanced_draw_calls;
		self.skinned_draw_calls += pass.skinned_draw_calls;
		self.water_draw_calls += pass.water_draw_calls;
		self.pbr_draw_calls += pass.pbr_draw_calls;
	}
}
