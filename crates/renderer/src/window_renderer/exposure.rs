//! Opt-in exposure lifetime and per-view adaptation clock.

use std::time::Instant;

use ash::{Device, vk};

use super::{WindowRenderer, adaptive_wake::AdaptiveWake};
use crate::{
	EditorShadingMode,
	vulkan::{
		ExposureSettings, LightingUniform, PostProcessSettings, RestorationSphere,
		VulkanMaterialPipelines,
		exposure::{ExposureFrame, ExposureTarget, HDR_COLOR},
		exposure_reference::frame_delta,
		sky::SkyPass,
	},
};

#[derive(Clone, Copy, PartialEq, Eq)]
struct TargetKey {
	extent: vk::Extent2D,
	display: vk::Format,
	depth: vk::Format,
	adaptive: bool,
}

pub(super) struct ExposureState {
	settings: ExposureSettings,
	post_process: PostProcessSettings,
	reset_key: u64,
	region: Option<vk::Rect2D>,
	last_present: Option<Instant>,
	wake: AdaptiveWake,
	last_lighting: Option<Box<LightingUniform>>,
	fallback: Option<(TargetKey, String)>,
}

pub(super) struct ExposureResources {
	target: ExposureTarget,
	world_pipelines: VulkanMaterialPipelines,
	sky: Option<SkyPass>,
	panorama_sky: Option<SkyPass>,
}

pub(super) struct PreparePipelines<'a> {
	pub(super) device: &'a Device,
	pub(super) camera: vk::DescriptorSetLayout,
	pub(super) texture: vk::DescriptorSetLayout,
	pub(super) pbr: Option<vk::DescriptorSetLayout>,
	pub(super) edges: bool,
	pub(super) markers: bool,
}

impl Default for ExposureState {
	fn default() -> Self {
		Self {
			settings: ExposureSettings::Legacy,
			post_process: PostProcessSettings::default(),
			reset_key: 0,
			region: None,
			last_present: None,
			wake: AdaptiveWake::default(),
			last_lighting: None,
			fallback: None,
		}
	}
}

impl ExposureState {
	fn set(&mut self, settings: ExposureSettings, reset_key: u64) -> Result<(), String> {
		settings.validate().map_err(str::to_owned)?;
		let entering = matches!(settings, ExposureSettings::Adaptive(_))
			&& !matches!(self.settings, ExposureSettings::Adaptive(_));
		if entering || self.reset_key != reset_key {
			self.reset();
			self.fallback = None;
		}
		if self.settings != settings {
			self.fallback = None;
			self.wake.invalidate();
			if !matches!(settings, ExposureSettings::Adaptive(_)) {
				self.last_lighting = None;
			}
		}
		self.settings = settings;
		if settings == ExposureSettings::Legacy {
			self.post_process = PostProcessSettings::default();
		}
		self.reset_key = reset_key;
		Ok(())
	}

	fn set_post_process(&mut self, settings: PostProcessSettings) -> Result<(), String> {
		settings.validate().map_err(str::to_owned)?;
		if settings.active() && self.settings == ExposureSettings::Legacy {
			return Err("Post-processing requires Manual or Adaptive exposure".into());
		}
		self.post_process = settings;
		Ok(())
	}

	pub(super) fn restoration_active(&self) -> bool {
		self.post_process.saturation != 1.0
	}

	pub(super) fn set_region(&mut self, region: vk::Rect2D) {
		if self.region != Some(region) {
			self.region = Some(region);
			self.reset();
		}
	}

	pub(super) fn reset(&mut self) {
		self.last_present = None;
		self.wake.reset();
	}

	pub(super) fn finish(&mut self, now: Instant, rendered_hdr: bool) {
		if !rendered_hdr {
			self.reset();
			return;
		}
		if let ExposureSettings::Adaptive(settings) = self.settings {
			self.wake.consume(
				self.delta(now),
				settings.brighten_seconds.max(settings.darken_seconds),
			);
		}
		self.last_present = Some(now);
	}

	pub(super) fn observe_world(&mut self, camera: [f32; 16], lighting: LightingUniform) {
		if !matches!(self.settings, ExposureSettings::Adaptive(_)) {
			return;
		}
		self.wake.observe_camera(camera);
		let previous = self.last_lighting.get_or_insert_with(|| Box::new(lighting));
		if !previous.same_meter_lighting(&lighting) {
			**previous = lighting;
			self.wake.invalidate();
		}
	}

	fn delta(&self, now: Instant) -> f32 {
		if self.wake.has_active_interval() {
			self.last_present.map_or(0.0, |last| {
				frame_delta(now.saturating_duration_since(last).as_secs_f32())
			})
		} else {
			0.0
		}
	}

	pub(super) fn frame<'a>(
		&self,
		resources: &'a ExposureResources,
		region: vk::Rect2D,
		now: Instant,
	) -> Result<ExposureFrame<'a>, &'static str> {
		let seconds = self.delta(now);
		let (meter, present) =
			resources
				.target
				.inputs(self.settings, region, seconds, self.last_present.is_none())?;
		Ok(ExposureFrame {
			target: &resources.target,
			world_pipelines: &resources.world_pipelines,
			meter,
			present: present.with_post_process(self.post_process),
		})
	}
}

impl WindowRenderer {
	/// Configure an exposure mode for this view. Change the reset key when the scene,
	/// camera, or composition changes discontinuously. Adaptation starts at the
	/// clamped compensation on a reset, resize, mode re-entry, or interrupted draw,
	/// then uses monotonic frame intervals clamped to 0.25 seconds.
	/// Unsupported HDR resources leave rendering available in legacy mode.
	pub fn set_exposure(
		&mut self,
		settings: ExposureSettings,
		reset_key: u64,
	) -> Result<(), String> {
		self.exposure.set(settings, reset_key)?;
		if settings == ExposureSettings::Legacy {
			self.lighting.set_restoration_spheres(&[])?;
		}
		Ok(())
	}

	/// Set after exposure for this view. Active effects require Manual or Adaptive exposure.
	/// Legacy clears the profile. Unsupported HDR and diagnostic views bypass it.
	/// The meter sees the original world radiance, and overlays draw after the composite.
	pub fn set_post_process(&mut self, settings: PostProcessSettings) -> Result<(), String> {
		self.exposure.set_post_process(settings)
	}

	/// Replace up to eight areas after setting Manual or Adaptive exposure. An empty slice
	/// clears the areas. Overlaps take the maximum of the surface and sphere weights.
	pub fn set_restoration_spheres(&mut self, spheres: &[RestorationSphere]) -> Result<(), String> {
		if !spheres.is_empty() && self.exposure.settings == ExposureSettings::Legacy {
			return Err("Restoration spheres require Manual or Adaptive exposure".into());
		}
		self.lighting.set_restoration_spheres(spheres)
	}

	/// The most recent reason the selected view rendered in legacy mode.
	pub fn exposure_diagnostic(&self) -> Option<&str> {
		self.exposure
			.fallback
			.as_ref()
			.map(|(_, error)| error.as_str())
	}

	/// Whether the latest presented frame used adaptive exposure and should keep
	/// receiving frames while this view remains active.
	pub fn exposure_needs_frames(&self) -> bool {
		matches!(self.exposure.settings, ExposureSettings::Adaptive(_))
			&& self.exposure.last_present.is_some()
			&& self.exposure.wake.wants_frames()
	}

	/// Resume adaptive metering after a continuous scene change, retaining the
	/// current EV. Use a new reset key for changes that should start at compensation.
	pub fn invalidate_exposure_measurement(&mut self) {
		if matches!(self.exposure.settings, ExposureSettings::Adaptive(_)) {
			self.exposure.wake.invalidate();
		}
	}

	pub(super) fn prepare_exposure(
		&mut self,
		edges: bool,
		markers: bool,
		shading: Option<EditorShadingMode>,
	) -> Result<bool, String> {
		if self.exposure.settings == ExposureSettings::Legacy {
			if self.resources.hdr.is_some() {
				self.wait_for_scene_draw()?;
				self.resources.hdr = None;
			}
			return Ok(false);
		}
		// Editor diagnostic modes keep their authored display colors.
		if shading.is_some_and(|mode| mode != EditorShadingMode::Lit) {
			return Ok(false);
		}
		let targets = self
			.resources
			.targets
			.as_ref()
			.expect("prepared render targets");
		let key = TargetKey {
			extent: targets.swapchain.extent(),
			display: targets.swapchain.format(),
			depth: targets.depth.format(),
			adaptive: matches!(self.exposure.settings, ExposureSettings::Adaptive(_)),
		};
		if self
			.exposure
			.fallback
			.as_ref()
			.is_some_and(|(failed, _)| *failed == key)
		{
			return Ok(false);
		}
		let replacing = self.resources.hdr.as_ref().is_none_or(|resources| {
			!resources
				.target
				.accepts(key.extent, key.display, key.depth, key.adaptive)
		});
		if replacing {
			self.exposure.reset();
			if self.resources.hdr.is_some() {
				self.wait_for_scene_draw()?;
				self.resources.hdr = None;
			}
		}
		let result = self.prepare_hdr(key, edges, markers);
		if let Err(error) = result {
			if self.resources.hdr.is_some() {
				self.wait_for_scene_draw()?;
				self.resources.hdr = None;
			}
			self.exposure.fallback = Some((key, error));
			return Ok(false);
		}
		self.exposure.fallback = None;
		Ok(true)
	}

	fn prepare_hdr(&mut self, key: TargetKey, edges: bool, markers: bool) -> Result<(), String> {
		let resources = &mut **self.resources;
		let camera = resources.camera.descriptor_set_layout();
		let material = resources.material_layout.raw();
		if resources.hdr.is_none() {
			let target = ExposureTarget::new(
				resources.instance.raw(),
				&resources.device,
				key.extent,
				key.display,
				key.depth,
				key.adaptive,
			)?;
			let world_pipelines = VulkanMaterialPipelines::new_hdr_world(
				resources.device.raw(),
				HDR_COLOR,
				key.depth,
				camera,
				material,
			)?;
			resources.hdr = Some(Box::new(ExposureResources {
				target,
				world_pipelines,
				sky: None,
				panorama_sky: None,
			}));
		}
		let hdr = resources.hdr.as_mut().expect("prepared HDR resources");
		PreparePipelines {
			device: resources.device.raw(),
			camera,
			texture: material,
			pbr: resources
				.pbr_material_layout
				.get()
				.map(|layout| layout.raw()),
			edges,
			markers,
		}
		.apply(&mut hdr.world_pipelines)?;
		if self.sky.is_some() {
			let (slot, texture) = if resources.sky_panorama.is_some() {
				(&mut hdr.panorama_sky, Some(material))
			} else {
				(&mut hdr.sky, None)
			};
			prepare_sky(slot, resources.device.raw(), HDR_COLOR, key.depth, texture)?;
		}
		Ok(())
	}
}

impl ExposureResources {
	pub(super) fn prepare_particle_alpha(
		&mut self,
		device: &Device,
		camera: vk::DescriptorSetLayout,
		texture: vk::DescriptorSetLayout,
	) -> Result<(), String> {
		self.world_pipelines.prepare_particle_alpha(device, camera, texture)
	}
	pub(super) fn sky_pass(&self, panorama: bool) -> &SkyPass {
		if panorama {
			self.panorama_sky.as_ref()
		} else {
			self.sky.as_ref()
		}
		.expect("prepared HDR sky")
	}
}

impl PreparePipelines<'_> {
	pub(super) fn apply(&self, pipelines: &mut VulkanMaterialPipelines) -> Result<(), String> {
		if let Some(layout) = self.pbr {
			pipelines.prepare_pbr(self.device, self.camera, self.texture, layout)?;
		}
		pipelines.prepare_editor_geometry(
			self.device,
			self.camera,
			self.texture,
			self.edges,
			self.markers,
		)
	}
}

pub(super) fn prepare_sky<'a>(
	slot: &'a mut Option<SkyPass>,
	device: &Device,
	color: vk::Format,
	depth: vk::Format,
	texture: Option<vk::DescriptorSetLayout>,
) -> Result<&'a SkyPass, String> {
	if slot
		.as_ref()
		.is_none_or(|pass| !pass.supports_formats(color, depth))
	{
		*slot = Some(SkyPass::new(device, color, depth, texture)?);
	}
	Ok(slot.as_ref().expect("prepared sky pass"))
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::vulkan::AdaptiveExposure;

	#[test]
	fn post_process_preserves_meter_and_rejects_invalid_values_without_partial_updates() {
		let mut state = ExposureState::default();
		let neutral = PostProcessSettings { bloom_threshold: 0.0, ..Default::default() };
		let active = PostProcessSettings { saturation: 0.0, ..neutral };
		assert!(state.set_post_process(active).is_err());
		state.set_post_process(neutral).unwrap();
		state.set(ExposureSettings::Manual { compensation_ev: 0.0 }, 1).unwrap();
		let now = Instant::now();
		state.finish(now, true);
		state.set_post_process(active).unwrap();
		for invalid in [
			PostProcessSettings { saturation: -0.1, ..neutral },
			PostProcessSettings { contrast: f32::INFINITY, ..neutral },
			PostProcessSettings { tint: [1.0, f32::NAN, 1.0], ..neutral },
			PostProcessSettings { vignette: 1.1, ..neutral },
			PostProcessSettings { bloom_intensity: 2.1, ..neutral },
			PostProcessSettings { bloom_threshold: 16.1, ..neutral },
		] {
			assert!(state.set_post_process(invalid).is_err());
			assert_eq!(state.post_process, active);
			assert_eq!(state.last_present, Some(now));
		}
		state.set(ExposureSettings::Legacy, 1).unwrap();
		assert_eq!(state.post_process, PostProcessSettings::default());
	}

	#[test]
	fn view_clock_resets_for_new_region_key_and_adaptive_reentry() {
		let adaptive = ExposureSettings::Adaptive(AdaptiveExposure {
			compensation_ev: 0.0,
			minimum_ev: -5.0,
			maximum_ev: 5.0,
			brighten_seconds: 1.0,
			darken_seconds: 0.5,
		});
		let mut state = ExposureState::default();
		let now = Instant::now();
		let region = vk::Rect2D::default();
		state.set(adaptive, 1).unwrap();
		state.set_region(region);
		assert!(state.last_present.is_none());
		state.finish(now, true);
		state.set(adaptive, 1).unwrap();
		state.set_region(region);
		assert_eq!(state.last_present, Some(now));
		assert!(
			state
				.set(
					ExposureSettings::Manual {
						compensation_ev: f32::NAN
					},
					2
				)
				.is_err()
		);
		assert_eq!(state.last_present, Some(now));
		assert_eq!(state.settings, adaptive);
		state.set(adaptive, 2).unwrap();
		assert!(state.last_present.is_none());
		state.finish(now, true);
		let changed_region = vk::Rect2D {
			offset: vk::Offset2D { x: 1, y: 0 },
			..region
		};
		state.set_region(changed_region);
		assert!(state.last_present.is_none());
		state
			.set(
				ExposureSettings::Manual {
					compensation_ev: 0.0,
				},
				2,
			)
			.unwrap();
		state.finish(now, true);
		state.set(adaptive, 2).unwrap();
		assert!(state.last_present.is_none());
		state.finish(now, false);
		assert!(state.last_present.is_none());
	}

	#[test]
	fn settled_adaptation_renews_on_visible_change_without_charging_idle_time() {
		use std::time::Duration;

		let settings = ExposureSettings::Adaptive(AdaptiveExposure {
			compensation_ev: 0.0,
			minimum_ev: -5.0,
			maximum_ev: 5.0,
			brighten_seconds: 1.0,
			darken_seconds: 0.5,
		});
		let mut state = ExposureState::default();
		let initial = Instant::now();
		let mut lighting = LightingUniform::default();
		let camera = glam::Mat4::IDENTITY.to_cols_array();
		state.set(settings, 17).unwrap();
		state.observe_world(camera, lighting);
		state.finish(initial, true);
		for frame in 1..=20_u32 {
			lighting.set_surface_time_seconds(f64::from(frame));
			state.observe_world(camera, lighting);
			state.finish(
				initial + Duration::from_millis(250 * u64::from(frame)),
				true,
			);
		}
		assert!(!state.wake.wants_frames());
		let resumed = initial + Duration::from_secs(60);
		lighting.set_ambient([0.5; 3]).unwrap();
		state.observe_world(camera, lighting);
		assert!(state.wake.wants_frames());
		assert!(
			state.last_present.is_some(),
			"Continuous changes retain the metered EV"
		);
		assert_eq!(
			state.delta(resumed),
			0.0,
			"No adaptation accrues during settled idle"
		);
		state.finish(resumed, true);
		assert_eq!(state.delta(resumed + Duration::from_secs(2)), 0.25);
	}
}
