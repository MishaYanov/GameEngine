use std::ops::Range;

use glam::{Mat3, Mat4};

use super::{ModelPushConstants, VulkanMaterial, VulkanMesh};

pub struct RenderObject<'a> {
	mesh: &'a VulkanMesh,
	material: &'a VulkanMaterial,
	transform: ModelPushConstants,
	saturation: f32,
	restoration_weight: f32,
	palette: Option<&'a [[f32; 16]]>,
	vertex_markers: bool,
	index_range: Option<Range<u32>>,
	visible: bool,
	shadow_caster: bool,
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
		self.shadow_caster = false;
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
			palette: None,
			vertex_markers: false,
			index_range: None,
			visible: true,
			shadow_caster: true,
			local_shadow_faces: None,
			reflected,
		}
	}

	/// Select the passes that need this object after view and light culling.
	pub fn with_pass_visibility(mut self, visible: bool, shadow_caster: bool) -> Self {
		self.visible = visible;
		self.shadow_caster = shadow_caster;
		self
	}

	/// Override local shadow visibility with one bit per light-space layer.
	/// Bit zero is the Spot projection or the first face of a Point light.
	pub fn with_local_shadow_visibility(mut self, face_mask: u8) -> Self {
		self.local_shadow_faces = Some(face_mask & 0b0011_1111);
		self
	}

	pub(crate) fn local_shadow_faces(&self) -> u8 {
		self.local_shadow_faces
			.unwrap_or(if self.shadow_caster { 0b0011_1111 } else { 0 })
	}

	pub(crate) fn visible(&self) -> bool {
		self.visible
	}

	pub(crate) fn shadow_caster(&self) -> bool {
		self.shadow_caster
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
