//! Optional fog preparation and analytic fallback for a presentation view.

use ash::vk;
use glam::Mat4;

use super::WindowRenderer;
use crate::{
	EditorShadingMode,
	vulkan::{CameraUniform, VolumetricFog, VulkanDepthBuffer, atmosphere::AtmosphereTarget},
};

#[derive(Default)]
pub(super) struct AtmosphereState {
	profile: Option<VolumetricFog>,
	fallback: Option<(vk::Extent2D, String)>,
	diagnostic: Option<String>,
}

impl WindowRenderer {
	/// Choose a height-dependent fog volume. An absent profile retains ordinary
	/// analytic fog. A zero-density profile suppresses fog without dispatching.
	pub fn set_volumetric_fog(&mut self, profile: Option<VolumetricFog>) -> Result<(), String> {
		if let Some(profile) = profile {
			profile.validate().map_err(str::to_owned)?;
		}
		if self.atmosphere.profile != profile {
			self.atmosphere.profile = profile;
			self.atmosphere.fallback = None;
			self.atmosphere.diagnostic = None;
			self.invalidate_exposure_measurement();
		}
		Ok(())
	}

	/// Explains why the requested profile most recently fell back to analytic fog.
	pub fn volumetric_fog_diagnostic(&self) -> Option<&str> {
		self.atmosphere.diagnostic.as_deref()
	}

	pub(super) fn prepare_atmosphere(
		&mut self,
		hdr: bool,
		shading: Option<EditorShadingMode>,
		camera: &CameraUniform,
	) -> Result<Option<VolumetricFog>, String> {
		if shading.is_some_and(|mode| mode != EditorShadingMode::Lit) {
			self.atmosphere.diagnostic = None;
			return Ok(None);
		}
		let Some(profile) = self.atmosphere.profile else {
			self.retire_atmosphere()?;
			return Ok(None);
		};
		if profile.density == 0.0 {
			self.retire_atmosphere()?;
			self.atmosphere.diagnostic = None;
			return Ok(Some(profile));
		}
		if !hdr {
			self.retire_atmosphere()?;
			let reason = self
				.exposure_diagnostic()
				.unwrap_or("Choose Manual or Adaptive exposure");
			if self
				.atmosphere
				.diagnostic
				.as_deref()
				.is_none_or(|message| !message.ends_with(reason))
			{
				self.atmosphere.diagnostic = Some(format!("Volumetric fog needs HDR. {reason}"));
			}
			return Ok(None);
		}
		let view = Mat4::from_cols_array(&camera.view_projection);
		let determinant = view.determinant();
		if !determinant.is_finite() || determinant == 0.0 || !view.inverse().is_finite() {
			self.atmosphere.diagnostic =
				Some("Volumetric fog needs a finite, invertible camera".into());
			return Ok(None);
		}
		let targets = self
			.resources
			.targets
			.as_ref()
			.expect("prepared render targets");
		let extent = targets.depth.extent();
		if let Some((_, error)) = self
			.atmosphere
			.fallback
			.as_ref()
			.filter(|(failed, _)| *failed == extent)
		{
			if self.atmosphere.diagnostic.as_ref() != Some(error) {
				self.atmosphere.diagnostic = Some(error.clone());
			}
			return Ok(None);
		}
		if self.resources.atmosphere.is_none() {
			match self.atmosphere_candidate(extent) {
				Ok((candidate, depth)) => {
					self.wait_for_scene_draw()?;
					if let Some(depth) = depth {
						let targets = self
							.resources
							.targets
							.as_mut()
							.expect("prepared render targets");
						targets.depth = depth;
						targets.depth_sampled = true;
					}
					self.resources.atmosphere = Some(candidate);
				}
				Err(error) => {
					self.atmosphere.diagnostic = Some(error.clone());
					self.atmosphere.fallback = Some((extent, error));
					return Ok(None);
				}
			}
		}
		self.atmosphere.diagnostic = None;
		self.atmosphere.fallback = None;
		Ok(Some(profile))
	}

	fn retire_atmosphere(&mut self) -> Result<(), String> {
		if self.resources.atmosphere.is_some() {
			self.wait_for_scene_draw()?;
			self.resources.atmosphere = None;
		}
		Ok(())
	}

	fn atmosphere_candidate(
		&self,
		extent: vk::Extent2D,
	) -> Result<(Box<AtmosphereTarget>, Option<VulkanDepthBuffer>), String> {
		let resources = &**self.resources;
		let instance = resources.instance.raw();
		let device = &resources.device;
		AtmosphereTarget::verify_support(instance, device, extent)?;
		let shadow = resources
			.camera
			.shadow_map()
			.ok_or("Volumetric fog requires a directional depth descriptor")?;
		let targets = resources.targets.as_ref().expect("prepared render targets");
		let depth = (!targets.depth_sampled)
			.then(|| {
				VulkanDepthBuffer::sampled(instance, device, extent, targets.depth.format())
					.map_err(|error| format!("Prepare sampleable atmosphere depth: {error}"))
			})
			.transpose()?;
		let target = AtmosphereTarget::new(
			instance,
			device,
			depth.as_ref().unwrap_or(&targets.depth),
			shadow.descriptor(),
		)?;
		Ok((Box::new(target), depth))
	}
}
