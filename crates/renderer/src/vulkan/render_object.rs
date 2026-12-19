use std::ops::Range;

use glam::{Mat3, Mat4};

use super::{LightingUniform, ModelPushConstants, VulkanMaterial, VulkanMesh};

/// Per-instance modifiers for an ordinary or physically based surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceControls {
	/// Linear base texture RGB contribution from white (0) to the original sample (1).
	pub texture_contribution: f32,
	/// Multiplier for the material normal map scale in 0..=2.
	pub normal_strength: f32,
	/// Multiplier for the material's linear emissive RGB in 0..=16.
	pub emission_intensity: f32,
	/// UV-space coverage removed in both color and shadow passes in 0..=1.
	pub dissolve: f32,
	/// Fraction of opacity removed in 0..=1. Blended surfaces cast no shadows.
	pub transparency: f32,
	/// Vertical wave amplitude in 0..=2 world units, applied as A * sin(world X) * cos(world Z).
	pub displacement: f32,
	/// View-dependent environment and local probe reflection in 0..=1.
	pub reflection: f32,
	/// Dynamic horizontal mirror contribution in 0..=1.
	pub planar_reflection: f32,
}

impl Default for SurfaceControls {
	fn default() -> Self {
		Self {
			texture_contribution: 1.0,
			normal_strength: 1.0,
			emission_intensity: 1.0,
			dissolve: 0.0,
			transparency: 0.0,
			displacement: 0.0,
			reflection: 0.0,
			planar_reflection: 0.0,
		}
	}
}

impl SurfaceControls {
	fn validated(self) -> Self {
		let bounded = |value, max, neutral| {
			if (0.0..=max).contains(&value) { value } else { neutral }
		};
		Self {
			texture_contribution: bounded(self.texture_contribution, 1.0, 1.0),
			normal_strength: bounded(self.normal_strength, 2.0, 1.0),
			emission_intensity: bounded(self.emission_intensity, 16.0, 1.0),
			dissolve: bounded(self.dissolve, 1.0, 0.0),
			transparency: bounded(self.transparency, 1.0, 0.0),
			displacement: bounded(self.displacement, 2.0, 0.0),
			reflection: bounded(self.reflection, 1.0, 0.0),
			planar_reflection: bounded(self.planar_reflection, 1.0, 0.0),
		}
	}
}

pub struct RenderObject<'a> {
	mesh: &'a VulkanMesh,
	material: &'a VulkanMaterial,
	transform: ModelPushConstants,
	saturation: f32,
	restoration_weight: f32,
	controls: SurfaceControls,
	material_effect: u32,
	palette: Option<&'a [[f32; 16]]>,
	vertex_markers: bool,
	index_range: Option<Range<u32>>,
	visible: bool,
	reflection_visible: bool,
	directional_shadow_mask: u8,
	local_shadow_faces: Option<u8>,
	reflected: bool,
}

impl<'a> RenderObject<'a> {
	pub fn with_skin_palette(mut self, palette: &'a [[f32; 16]]) -> Self {
		self.palette = Some(palette);
		self
	}
	pub fn skin_palette(&self) -> Option<&'a [[f32; 16]]> {
		self.palette
	}
	/// Multiplies the material's factor without replacing the shared material.
	pub fn with_tint(mut self, tint: [f32; 4]) -> Self {
		for (component, factor) in self.transform.base_color_factor.iter_mut().zip(tint) {
			*component *= factor;
		}
		self
	}
	/// Scale the linear albedo chroma of a static mesh without changing the shared material.
	/// Zero gives grayscale. One (the default) and invalid values preserve the source color.
	pub fn with_saturation(mut self, saturation: f32) -> Self {
		self.saturation = if (0.0..=1.0).contains(&saturation) {
			saturation
		} else {
			1.0
		};
		self
	}
	pub(super) fn saturation(&self) -> f32 {
		self.saturation
	}
	/// Restore the lit surface toward neutral HDR saturation without changing the material.
	/// Zero (the default) and invalid weights leave the global grade in effect.
	pub fn with_restoration_weight(mut self, weight: f32) -> Self {
		self.restoration_weight = if (0.0..=1.0).contains(&weight) {
			weight
		} else {
			0.0
		};
		self
	}
	pub(super) fn restoration_weight(&self) -> f32 {
		self.restoration_weight
	}
	/// Invalid components individually fall back to their neutral values.
	pub fn with_surface_controls(mut self, controls: SurfaceControls) -> Self {
		self.controls = controls.validated();
		self
	}
	/// Select one of the view's eight material programs. Missing or invalid slots
	/// retain the ordinary surface. Program selection never mutates the material.
	pub fn with_material_effect(mut self, slot: u32) -> Self {
		self.material_effect = if slot <= LightingUniform::MAX_MATERIAL_EFFECTS as u32 { slot } else { 0 };
		self
	}
	fn supports_surface_controls(&self) -> bool {
		self.transform.flags[0] & (2 | 4 | 8 | ModelPushConstants::PARTICLE_OPACITY) == 0
			&& !self.material.surface().wet_surface
			&& self.material.water_sort_center().is_none()
	}
	pub(super) fn material_effect(&self) -> u32 {
		if self.material_effect != 0 && self.supports_surface_controls() {
			self.material_effect
		} else {
			0
		}
	}
	pub(super) fn surface_controls(&self) -> SurfaceControls {
		if self.supports_surface_controls() {
			self.controls
		} else {
			SurfaceControls::default()
		}
	}
	pub(crate) fn transparent_surface(&self) -> bool {
		self.controls.transparency > 0.0 && self.surface_controls().transparency > 0.0
	}
	pub fn unlit(mut self) -> Self {
		self.transform.flags[0] |= 1;
		self
	}
	pub fn screen_space(mut self) -> Self {
		self.transform.flags[0] |= 3;
		self
	}
	/// Draw a textured screen-space quad with texture alpha and per-draw tint.
	pub fn screen_ui(mut self) -> Self {
		self.transform.flags[0] |= 2 | 2048;
		self.directional_shadow_mask = 0;
		self
	}
	/// Draw particles or other translucent world effects after the opaque fog resolve.
	/// The material keeps its blend and depth behavior and the effect casts no shadow.
	pub fn with_atmosphere_translucency(mut self) -> Self {
		self.transform.flags[0] |= ModelPushConstants::ATMOSPHERE_TRANSLUCENT;
		self
	}
	/// Blend particle opacity from `Vertex::normal_uv[0]` and texture alpha while depth testing.
	/// Legacy cutout sprites use sampled alpha as a mask against the same depth buffer.
	pub fn with_particle_opacity(mut self) -> Self {
		self.transform.flags[0] |= ModelPushConstants::PARTICLE_OPACITY;
		self.with_atmosphere_translucency()
	}
	/// Request depth-tested vertex markers for this object in an editor draw.
	pub fn with_vertex_markers(mut self) -> Self {
		self.vertex_markers = true;
		self
	}
	pub(crate) fn shows_vertex_markers(&self) -> bool {
		self.uses_full_mesh() && self.vertex_markers && self.mesh.editor_vertex_count() != 0
	}
	/// Draw a contiguous, validated triangle range using this object's material.
	pub fn with_index_range(mut self, range: Range<u32>) -> Option<Self> {
		if range.start >= range.end
			|| range.end > self.mesh.index_count()
			|| !range.start.is_multiple_of(3)
			|| !range.end.is_multiple_of(3)
		{
			return None;
		}
		self.index_range = Some(range);
		Some(self)
	}
	pub(crate) fn uses_full_mesh(&self) -> bool {
		self.index_range.is_none()
	}
	pub fn index_range(&self) -> Range<u32> {
		self.index_range
			.clone()
			.unwrap_or(0..self.mesh.index_count())
	}
	pub fn new(
		mesh: &'a VulkanMesh,
		material: &'a VulkanMaterial,
		transform: ModelPushConstants,
	) -> Self {
		let reflected =
			Mat3::from_mat4(Mat4::from_cols_array(&transform.model)).determinant() < 0.0;
		Self {
			mesh,
			material,
			transform,
			saturation: 1.0,
			restoration_weight: 0.0,
			controls: SurfaceControls::default(),
			material_effect: 0,
			palette: None,
			vertex_markers: false,
			index_range: None,
			visible: true,
			reflection_visible: true,
			directional_shadow_mask: 0b11,
			local_shadow_faces: None,
			reflected,
		}
	}

	/// Select the passes that need this object after view and light culling.
	pub fn with_pass_visibility(mut self, visible: bool, shadow_caster: bool) -> Self {
		self.visible = visible;
		self.directional_shadow_mask = if shadow_caster { 0b11 } else { 0 };
		self
	}

	/// Override directional shadow visibility. Bit zero is the far map, bit one is the near map.
	pub fn with_directional_shadow_visibility(mut self, mask: u8) -> Self {
		self.directional_shadow_mask = mask & 0b11;
		self
	}

	/// Mirror visibility is independent of main-camera culling. Turn this off on
	/// shadow-only geometry when a different LOD supplies the reflected surface.
	pub fn with_reflection_visibility(mut self, visible: bool) -> Self {
		self.reflection_visible = visible;
		self
	}

	pub(super) fn reflection_visible(&self) -> bool {
		self.reflection_visible
	}

	pub(crate) fn needs_planar_reflection(&self) -> bool {
		self.visible && self.controls.planar_reflection > 0.0
			&& self.surface_controls().planar_reflection > 0.0
	}

	/// Override local shadow visibility with one bit per light-space layer.
	/// Bit zero is the Spot projection or the first face of a Point light.
	pub fn with_local_shadow_visibility(mut self, face_mask: u8) -> Self {
		self.local_shadow_faces = Some(face_mask & 0b0011_1111);
		self
	}

	pub(crate) fn local_shadow_faces(&self) -> u8 {
		self.local_shadow_faces
			.unwrap_or(if self.directional_shadow_mask != 0 { 0b0011_1111 } else { 0 })
	}

	pub(crate) fn visible(&self) -> bool {
		self.visible
	}

	pub(crate) fn directional_shadow_mask(&self) -> u8 {
		self.directional_shadow_mask
	}

	pub(super) fn reflected(&self) -> bool {
		self.reflected
	}

	pub fn mesh(&self) -> &VulkanMesh {
		self.mesh
	}

	pub fn material(&self) -> &VulkanMaterial {
		self.material
	}

	pub fn transform(&self) -> &ModelPushConstants {
		&self.transform
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn surface_controls_preserve_limits_and_reject_invalid_values_individually() {
		let limits = SurfaceControls {
			texture_contribution: 0.0,
			normal_strength: 2.0,
			emission_intensity: 16.0,
			dissolve: 1.0,
			transparency: 1.0,
			displacement: 2.0,
			reflection: 1.0,
			planar_reflection: 1.0,
		};
		assert_eq!(limits.validated(), limits);
		for invalid in [f32::NAN, f32::INFINITY, -0.01, 16.01] {
			let values = SurfaceControls {
				texture_contribution: invalid,
				normal_strength: invalid,
				emission_intensity: invalid,
				dissolve: invalid,
				transparency: invalid,
				displacement: invalid,
				reflection: invalid,
				planar_reflection: invalid,
			};
			assert_eq!(values.validated(), SurfaceControls::default());
		}
		let mixed = SurfaceControls { normal_strength: 2.01, ..limits }.validated();
		assert_eq!(mixed, SurfaceControls { normal_strength: 1.0, ..limits });
		let invalid = SurfaceControls { displacement: 2.01, ..limits }.validated();
		assert_eq!(invalid, SurfaceControls { displacement: 0.0, ..limits });
	}
}
