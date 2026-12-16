use std::sync::Arc;

use ash::vk;

use super::WindowRenderer;
use crate::{
	EditorShadingMode,
	vulkan::{
		ReflectionProbe, RenderObject, VulkanTexture, exposure::HDR_COLOR,
		reflection::{PlanarTarget, planar_extent},
	},
};

impl WindowRenderer {
	/// Configure one bounded, box-projected environment. Without a dedicated
	/// panorama the probe projects the current sky, including the gradient fallback.
	pub fn set_reflection_probe(
		&mut self,
		probe: Option<ReflectionProbe>,
		panorama: Option<Arc<VulkanTexture>>,
	) -> Result<(), String> {
		if let Some(probe) = probe {
			probe.validate()?;
		} else if panorama.is_some() {
			return Err("A reflection probe panorama requires probe bounds".into());
		}
		if panorama.as_ref().is_some_and(|image| !image.belongs_to(self.resources.device.raw())) {
			return Err("Reflection probe texture belongs to a different Vulkan device".into());
		}
		let changed = match (&self.resources.probe_panorama, &panorama) {
			(Some(old), Some(new)) => !Arc::ptr_eq(old, new),
			(None, None) => false,
			_ => true,
		};
		if changed {
			self.wait_for_scene_draw()?;
			self.resources.camera.replace_probe_panorama(panorama.as_deref());
			self.resources.probe_panorama = panorama;
			self.invalidate_exposure_measurement();
		}
		self.reflection_probe = probe;
		Ok(())
	}

	/// Select one horizontal mirror at this world Y coordinate. The caller supplies
	/// the normal camera and includes off-camera candidates in the object list.
	pub fn set_planar_reflection(&mut self, height: Option<f32>) -> Result<(), String> {
		if height.is_some_and(|y| !(2.0 * y).is_finite()) {
			return Err("Planar reflection height must be finite and representable".into());
		}
		if height.is_none() && self.resources.camera.planar().is_some() {
			self.wait_for_scene_draw()?;
			self.resources.camera.replace_planar(None);
			self.planar_active = false;
		}
		self.reflection_plane = height;
		Ok(())
	}

	pub(super) fn prepare_reflections(
		&mut self,
		hdr: bool,
		shading: Option<EditorShadingMode>,
		extent: vk::Extent2D,
		objects: &[RenderObject<'_>],
	) -> Result<(), String> {
		let active = self.reflection_plane.is_some()
			&& shading.is_none_or(|mode| mode == EditorShadingMode::Lit)
			&& objects.iter().any(RenderObject::needs_planar_reflection);
		let resources = &**self.resources;
		let extent = planar_extent(extent);
		let color = if hdr {
			HDR_COLOR
		} else {
			resources.targets.as_ref().expect("prepared targets").swapchain.format()
		};
		if active && resources.camera.planar().is_none_or(|target| !target.accepts(extent, color)) {
			let target = PlanarTarget::new(
				resources.instance.raw(), &resources.device,
				resources.camera.descriptor_set_layout(), extent, color,
			)?;
			self.wait_for_scene_draw()?;
			self.resources.camera.replace_planar(Some(target));
		} else if active != self.planar_active {
			// Keep the bounded target across temporary occlusion or diagnostic views.
			self.wait_for_scene_draw()?;
			self.resources.camera.set_planar_sampling(active);
		}
		self.planar_active = active;
		Ok(())
	}
}
