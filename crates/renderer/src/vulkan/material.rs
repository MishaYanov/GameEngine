use std::sync::Arc;

use ash::vk;

use super::{ModelPushConstants, TextureColorSpace, VulkanPbrBinding, VulkanTexture};

/// Surface properties read by both the color and shadow passes.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MaterialSurface {
	/// A shallow translucent rain film drawn over authored opaque receivers.
	pub wet_surface: bool,
	/// A wet material can use its base-color UV x as interpolated shoreline coverage.
	pub wet_vertex_coverage: bool,
	/// Coverage threshold for a masked material. A value above one hides it.
	pub alpha_cutoff: Option<f32>,
	/// Linear light emitted by a material without an emissive texture.
	pub emissive_factor: [f32; 3],
}

#[derive(Clone)]
pub struct VulkanMaterial {
	texture: Arc<VulkanTexture>,
	normal_map: Option<(Arc<VulkanTexture>, f32)>,
	double_sided: bool,
	base_color_factor: [f32; 4],
	surface: MaterialSurface,
	water_sort_center: Option<[f32; 3]>,
	pbr: Option<Arc<VulkanPbrBinding>>,
}

impl VulkanMaterial {
	pub fn new(
		texture: Arc<VulkanTexture>,
		double_sided: bool,
		base_color_factor: [f32; 4],
	) -> Self {
		Self {
			texture,
			normal_map: None,
			double_sided,
			base_color_factor,
			surface: MaterialSurface::default(),
			water_sort_center: None,
			pbr: None,
		}
	}

	pub fn with_surface(mut self, surface: MaterialSurface) -> Self {
		self.surface = surface;
		if surface.wet_surface {
			self.pbr = None;
		}
		self
	}

	/// Draw a static water mesh with the water pipeline. The center is local to
	/// the mesh and supplies its back-to-front sort point. Base RGB is linear
	/// tint, alpha is opacity, and the repeating texture modulates the pattern.
	pub fn with_water_surface(mut self, local_center: [f32; 3]) -> Self {
		let center = if local_center.iter().all(|component| component.is_finite()) {
			local_center
		} else {
			[0.0; 3]
		};
		self.water_sort_center = Some(center);
		self.pbr = None;
		self
	}

	pub(crate) fn water_sort_center(&self) -> Option<[f32; 3]> {
		self.water_sort_center
	}

	/// Bind a tangent-space map uploaded as linear RGBA8 on the base texture's device.
	pub fn with_normal_map(mut self, texture: Arc<VulkanTexture>, scale: f32) -> Self {
		if scale.is_finite()
			&& scale != 0.0
			&& texture.color_space() == TextureColorSpace::Linear
			&& texture.shares_device(&self.texture)
		{
			self.normal_map = Some((texture, scale));
			self.pbr = None;
		}
		self
	}

	pub(super) fn normal_map(&self) -> Option<(vk::DescriptorSet, f32)> {
		self.normal_map
			.as_ref()
			.map(|(image, scale)| (image.descriptor_set(), *scale))
	}

	pub(crate) fn normal_texture_arc(&self) -> Option<&Arc<VulkanTexture>> {
		self.normal_map.as_ref().map(|(texture, _)| texture)
	}

	/// Retained renderer resource used by resolved PBR materials.
	pub fn pbr_binding(&self) -> Option<&Arc<VulkanPbrBinding>> {
		self.pbr.as_ref()
	}

	pub(crate) fn with_pbr_binding(mut self, binding: VulkanPbrBinding) -> Self {
		self.pbr = Some(Arc::new(binding));
		self
	}

	pub(crate) fn surface(&self) -> MaterialSurface {
		self.surface
	}

	pub(super) fn apply_surface_constants(&self, constants: &mut ModelPushConstants) {
		if let Some(cutoff) = self.surface.alpha_cutoff {
			constants.flags[0] |=
				ModelPushConstants::ALPHA_TEST | ModelPushConstants::MATERIAL_ALPHA_CUTOFF;
			constants.flags[3] = cutoff.to_bits();
		}
		constants.emissive_factor[..3].copy_from_slice(&self.surface.emissive_factor);
	}

	pub fn descriptor_set_layout(&self) -> vk::DescriptorSetLayout {
		self.texture.descriptor_set_layout()
	}

	pub fn descriptor_set(&self) -> vk::DescriptorSet {
		self.texture.descriptor_set()
	}

	pub fn texture(&self) -> &VulkanTexture {
		&self.texture
	}

	pub fn texture_arc(&self) -> &Arc<VulkanTexture> {
		&self.texture
	}

	pub fn double_sided(&self) -> bool {
		self.double_sided
	}

	/// A whole triangle contributes opaque depth without cutouts or blending.
	pub fn is_opaque_depth_surface(&self) -> bool {
		!self.surface.wet_surface
			&& self.surface.alpha_cutoff.is_none()
			&& self.water_sort_center.is_none()
			&& self.base_color_factor[3] >= 1.0
	}

	pub fn base_color_factor(&self) -> [f32; 4] {
		self.base_color_factor
	}
}
