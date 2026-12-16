use super::ModelPushConstants;
use std::mem::{offset_of, size_of};

#[test]
fn instance_vertex_stream_layout_matches_shader_matrix_tint_and_surface_locations() {
	use crate::vulkan::instancing::InstanceData;
	let binding = InstanceData::binding_description();
	assert_eq!(size_of::<InstanceData>(), 124);
	assert_eq!(binding.binding, 1);
	assert_eq!(binding.stride, 124);
	assert_eq!(binding.input_rate, ash::vk::VertexInputRate::INSTANCE);
	let attributes = InstanceData::attribute_descriptions();
	for (index, attribute) in attributes.iter().enumerate() {
		assert_eq!(attribute.location, 3 + index as u32);
		assert_eq!(attribute.binding, 1);
		assert_eq!(attribute.offset, index as u32 * 16);
		assert_eq!(attribute.format, ash::vk::Format::R32G32B32A32_SFLOAT);
	}
	let surface = InstanceData::surface_attribute();
	assert_eq!(surface.location, 10);
	assert_eq!(surface.binding, 1);
	assert_eq!(surface.offset, 80);
	assert_eq!(surface.format, ash::vk::Format::R32G32B32A32_SFLOAT);
	let shading = InstanceData::shading_attribute();
	assert_eq!(shading.location, 11);
	assert_eq!(shading.binding, 1);
	assert_eq!(shading.offset, 96);
	assert_eq!(shading.format, ash::vk::Format::R32G32B32A32_SFLOAT);
	let reflection = InstanceData::reflection_attribute();
	assert_eq!(reflection.location, 12);
	assert_eq!(reflection.binding, 1);
	assert_eq!(reflection.offset, 112);
	assert_eq!(reflection.format, ash::vk::Format::R32G32_SFLOAT);
	let effect = InstanceData::effect_attribute();
	assert_eq!(effect.location, 13);
	assert_eq!(effect.binding, 1);
	assert_eq!(effect.offset, 120);
	assert_eq!(effect.format, ash::vk::Format::R32_UINT);
}

#[test]
fn push_constant_layout_matches_shader_block() {
	// GLSL std430: mat4, vec4 color, uvec4 flags, vec4 emissive.
	assert_eq!(offset_of!(ModelPushConstants, model), 0);
	assert_eq!(offset_of!(ModelPushConstants, base_color_factor), 64);
	assert_eq!(offset_of!(ModelPushConstants, flags), 80);
	assert_eq!(size_of::<ModelPushConstants>(), 112);
	assert_eq!(ModelPushConstants::SIZE, 112);
	assert_eq!(offset_of!(ModelPushConstants, emissive_factor), 96);
	let defaults = ModelPushConstants::identity();
	assert_eq!(defaults.flags, [0; 4]);
	assert_eq!(defaults.as_bytes().len(), 112);
}

#[test]
fn normal_vertex_attribute_matches_the_gpu_buffer_layout() {
	use crate::vulkan::Vertex;
	use ash::vk;
	let vertex = Vertex::new([1.0, 2.0, 3.0], [0.2, 0.3]).with_normal([0.0, 1.0, 0.0]);
	assert_eq!(vertex.position, [1.0, 2.0, 3.0]);
	assert_eq!(vertex.uv, [0.2, 0.3]);
	assert_eq!(vertex.normal, [0.0, 1.0, 0.0]);
	assert_eq!(vertex.tangent, [0.0; 4]);
	assert_eq!(vertex.normal_uv, [0.0; 2]);
	let mapped = vertex.with_normal_map([1.0, 0.0, 0.0, -1.0], [0.3, 0.75]);
	assert_eq!(mapped.tangent, [1.0, 0.0, 0.0, -1.0]);
	assert_eq!(mapped.normal_uv, [0.3, 0.75]);
	assert_eq!(Vertex::binding_description().stride, 56);
	let attributes = Vertex::attribute_descriptions();
	for (location, offset, format) in [
		(0, 0, vk::Format::R32G32B32_SFLOAT),
		(1, 12, vk::Format::R32G32_SFLOAT),
		(2, 20, vk::Format::R32G32B32_SFLOAT),
		(8, 32, vk::Format::R32G32B32A32_SFLOAT),
		(9, 48, vk::Format::R32G32_SFLOAT),
	] {
		let attribute = attributes.iter().find(|a| a.location == location).unwrap();
		assert_eq!(attribute.offset, offset);
		assert_eq!(attribute.format, format);
		assert_eq!(attribute.binding, 0);
	}
}
