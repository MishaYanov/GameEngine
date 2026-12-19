use std::{
	error::Error,
	fmt::{Display, Formatter},
	sync::atomic::{AtomicBool, Ordering},
};

use ash::{Device, vk};
use engine_logger::metrics::{FrameFenceReadiness, GpuFrameTiming};

use crate::frame_profile::{self, Phase};

use super::{
	CameraUniform, DrawMetrics, LightingUniform, RenderObject, VulkanBuffer, VulkanBufferError,
	VulkanCamera, VulkanCameraError, VulkanDepthBuffer, VulkanDevice, VulkanMaterialPipelines,
	VulkanSwapchain, instancing::InstanceData,
};

use super::local_shadow_geometry::LocalShadowViews;
use draw_plan::{DrawBatch, TransparentOrder};
use timing::GpuTimer;

mod draw_plan;
mod recording;
pub(super) mod timing;

// Bounds both CPU scratch storage and the reusable GPU allocation (124 MiB).
const MAX_FRAME_INSTANCES: usize = 1_048_576;

/// Extent-independent allocation and scratch retained between ordinary resizes.
struct InstanceStorage {
	buffer: VulkanBuffer,
	capacity: usize,
	data: Vec<InstanceData>,
	order: Vec<usize>,
	transparent_order: Vec<TransparentOrder>,
	batches: Vec<DrawBatch>,
}

impl InstanceStorage {
	fn new(device: &VulkanDevice) -> Result<Self, VulkanFrameError> {
		let capacity = 64;
		Ok(Self {
			buffer: VulkanBuffer::host_vertex(
				device,
				(capacity * size_of::<InstanceData>()) as u64,
			)?,
			capacity,
			data: Vec::with_capacity(capacity),
			order: Vec::with_capacity(capacity),
			transparent_order: Vec::new(),
			batches: Vec::with_capacity(capacity),
		})
	}
}

pub struct VulkanFrame {
	_metrics: Vec<engine_logger::metrics::ResourceGuard>,
	device: Device,

	command_pool: vk::CommandPool,
	command_buffer: vk::CommandBuffer,

	image_available: vk::Semaphore,
	render_finished: Vec<vk::Semaphore>,

	in_flight: vk::Fence,
	acquisition_fence: vk::Fence,
	acquisition_pending: bool,
	submission_pending: bool,
	completion_observed: AtomicBool,
	invalidated: bool,
	// None only while consuming a completed frame to transfer its storage.
	instances: Option<InstanceStorage>,
	palettes: Option<super::skinning::PaletteStorage>,
	timer: Option<GpuTimer>,
	pending_gpu_submission: Option<u64>,
	completed_gpu: Option<GpuFrameTiming>,
	metrics: DrawMetrics,
	lighting: LightingUniform,
}

/// Borrowed color and depth targets used together for a frame.
pub struct FrameTargets<'a> {
	pub swapchain: &'a VulkanSwapchain,
	pub depth_buffer: &'a VulkanDepthBuffer,
}

pub(crate) struct FrameEditor<'a> {
	pub pass: &'a mut super::editor::EditorPass,
	pub visuals: &'a crate::EditorVisuals,
}

pub(crate) struct FrameView<'a> {
	pub uniform: &'a CameraUniform,
	pub region: vk::Rect2D,
	pub editor: Option<FrameEditor<'a>>,
	pub sky: Option<FrameSky<'a>>,
	pub shading: Option<crate::EditorShadingMode>,
	pub vertex_markers: bool,
	pub normal_maps: bool,
	pub local_shadow: Option<&'a LocalShadowViews>,
	pub exposure: Option<super::exposure::ExposureFrame<'a>>,
	pub atmosphere: Option<super::atmosphere::AtmosphereFrame<'a>>,
	pub atmosphere_transparent: bool,
}

pub(crate) struct FrameSky<'a> {
	pub pass: &'a super::sky::SkyPass,
	pub gradient: super::SkyGradient,
	pub panorama: Option<&'a super::VulkanTexture>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameStatus {
	Rendered,
	SwapchainNeedsRebuild,
}

#[derive(Debug)]
pub enum VulkanFrameError {
	Vulkan(vk::Result),
	Camera(VulkanCameraError),
	Buffer(VulkanBufferError),
	TooManyInstances,
	Editor(String),
	Material(String),
	Atmosphere(&'static str),
}

impl Display for VulkanFrameError {
	fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
		match self {
			Self::Vulkan(error) => {
				write!(formatter, "Vulkan frame error: {error:?}",)
			}

			Self::Camera(error) => {
				write!(formatter, "Vulkan camera update error: {error}",)
			}
			Self::Buffer(error) => write!(formatter, "Vulkan instance buffer error: {error}"),
			Self::TooManyInstances => write!(
				formatter,
				"frame exceeds {MAX_FRAME_INSTANCES} render instances"
			),
			Self::Editor(error) => write!(formatter, "Editor visualization failed: {error}"),
			Self::Material(error) => write!(formatter, "Material preparation failed: {error}"),
			Self::Atmosphere(error) => {
				write!(formatter, "Volumetric fog preparation failed: {error}")
			}
		}
	}
}

impl Error for VulkanFrameError {
	fn source(&self) -> Option<&(dyn Error + 'static)> {
		match self {
			Self::Vulkan(error) => Some(error),
			Self::Camera(error) => Some(error),
			Self::Buffer(error) => Some(error),
			Self::TooManyInstances | Self::Editor(_) | Self::Material(_) | Self::Atmosphere(_) => {
				None
			}
		}
	}
}

impl From<vk::Result> for VulkanFrameError {
	fn from(value: vk::Result) -> Self {
		Self::Vulkan(value)
	}
}

impl From<VulkanCameraError> for VulkanFrameError {
	fn from(value: VulkanCameraError) -> Self {
		Self::Camera(value)
	}
}

impl From<VulkanBufferError> for VulkanFrameError {
	fn from(value: VulkanBufferError) -> Self {
		Self::Buffer(value)
	}
}

impl VulkanFrame {
	pub fn wait_complete(&self) -> Result<(), VulkanFrameError> {
		self.wait_complete_raw().map_err(Into::into)
	}

	pub(crate) fn wait_complete_raw(&self) -> Result<(), vk::Result> {
		self.wait_complete_for(Phase::ResourceFenceWait)
	}

	pub(crate) fn wait_complete_for(&self, reason: Phase) -> Result<(), vk::Result> {
		if self.completion_observed.load(Ordering::Acquire) {
			return Ok(());
		}
		let mut fences = [vk::Fence::null(); 2];
		let mut count = 0;
		if self.acquisition_pending {
			fences[count] = self.acquisition_fence;
			count += 1;
		}
		if self.submission_pending {
			fences[count] = self.in_flight;
			count += 1;
		}
		if count != 0 {
			frame_profile::record_previous_frame_fences(|| {
				let signaled = |pending, fence| {
					if pending {
						// The same frame owns both handles throughout this wait.
						unsafe { self.device.get_fence_status(fence) }.ok()
					} else {
						None
					}
				};
				FrameFenceReadiness {
					acquisition_signaled: signaled(
						self.acquisition_pending,
						self.acquisition_fence,
					),
					submission_signaled: signaled(self.submission_pending, self.in_flight),
				}
			});
			let _timing = frame_profile::phase(reason);
			unsafe {
				self.device
					.wait_for_fences(&fences[..count], true, u64::MAX)?;
			}
		}
		self.completion_observed.store(true, Ordering::Release);
		Ok(())
	}
	pub fn new(
		device: &VulkanDevice,
		swapchain: &VulkanSwapchain,
	) -> Result<Self, VulkanFrameError> {
		Self::with_image_count(device, swapchain.images().len())
	}

	fn with_image_count(
		device: &VulkanDevice,
		image_count: usize,
	) -> Result<Self, VulkanFrameError> {
		Self::with_storage(device, image_count, None)
	}

	/// The caller must establish device idle before retiring the previous frame.
	/// Synchronization handles are always fresh, including after failed draws.
	pub(crate) fn recreate(
		device: &VulkanDevice,
		swapchain: &VulkanSwapchain,
		previous: Self,
	) -> Result<Self, VulkanFrameError> {
		Self::with_storage(device, swapchain.images().len(), Some(previous))
	}

	fn with_storage(
		device: &VulkanDevice,
		image_count: usize,
		previous: Option<Self>,
	) -> Result<Self, VulkanFrameError> {
		let ash_device = device.raw().clone();
		let instances = match previous {
			Some(mut previous) if !previous.invalidated => {
				previous.instances.take().expect("live frame storage")
			}
			_ => InstanceStorage::new(device)?,
		};
		let timer = GpuTimer::with_boundary(device, frame_profile::frame_profile_enabled())?;
		let metrics = DrawMetrics {
			gpu_timestamps_supported: timer.is_some(),
			..DrawMetrics::default()
		};

		let pool_create_info = vk::CommandPoolCreateInfo::default()
			.flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER)
			.queue_family_index(device.queue_families().graphics);

		let command_pool = unsafe { ash_device.create_command_pool(&pool_create_info, None)? };
		let owned_pool = super::rollback::Rollback::new(command_pool, |pool| unsafe {
			ash_device.destroy_command_pool(pool, None);
		});

		let allocate_info = vk::CommandBufferAllocateInfo::default()
			.command_pool(command_pool)
			.level(vk::CommandBufferLevel::PRIMARY)
			.command_buffer_count(1);

		let command_buffers = unsafe { ash_device.allocate_command_buffers(&allocate_info)? };

		let command_buffer = command_buffers[0];

		let semaphore_info = vk::SemaphoreCreateInfo::default();

		let image_available = unsafe { ash_device.create_semaphore(&semaphore_info, None)? };
		let owned_available = super::rollback::Rollback::new(image_available, |semaphore| unsafe {
			ash_device.destroy_semaphore(semaphore, None);
		});

		let mut render_finished = super::rollback::Rollback::new(
			Vec::with_capacity(image_count),
			|semaphores: Vec<vk::Semaphore>| unsafe {
				for semaphore in semaphores {
					ash_device.destroy_semaphore(semaphore, None);
				}
			},
		);

		for _ in 0..image_count {
			let semaphore = unsafe { ash_device.create_semaphore(&semaphore_info, None)? };

			render_finished.value_mut().push(semaphore);
		}

		let fence_info = vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED);

		let in_flight = unsafe { ash_device.create_fence(&fence_info, None)? };
		let owned_in_flight = super::rollback::Rollback::new(in_flight, |fence| unsafe {
			ash_device.destroy_fence(fence, None);
		});
		let acquisition_fence =
			unsafe { ash_device.create_fence(&vk::FenceCreateInfo::default(), None)? };
		let in_flight = owned_in_flight.into_inner();
		let command_pool = owned_pool.into_inner();
		let image_available = owned_available.into_inner();
		let render_finished = render_finished.into_inner();

		Ok(Self {
			_metrics: vec![
				crate::metrics::object(
					&ash_device,
					"command_pool",
					command_pool,
					"Frame command pool",
					"",
				),
				crate::metrics::object(
					&ash_device,
					"command_buffer",
					command_buffer,
					"Frame command buffer",
					"",
				),
				crate::metrics::object(
					&ash_device,
					"semaphore",
					image_available,
					"Image acquisition semaphore",
					"",
				),
				crate::metrics::object(
					&ash_device,
					"fence",
					in_flight,
					"Frame completion fence",
					"",
				),
				crate::metrics::object(
					&ash_device,
					"fence",
					acquisition_fence,
					"Image acquisition completion fence",
					"",
				),
			]
			.into_iter()
			.chain(render_finished.iter().map(|&semaphore| {
				crate::metrics::object(
					&ash_device,
					"semaphore",
					semaphore,
					"Presentation semaphore",
					"",
				)
			}))
			.collect(),
			device: ash_device,

			command_pool,
			command_buffer,

			image_available,
			render_finished,

			in_flight,
			acquisition_fence,
			acquisition_pending: false,
			submission_pending: false,
			completion_observed: AtomicBool::new(true),
			invalidated: false,
			instances: Some(instances),
			palettes: None,
			timer,
			pending_gpu_submission: None,
			completed_gpu: None,
			metrics,
			lighting: LightingUniform::default(),
		})
	}

	pub fn last_metrics(&self) -> DrawMetrics {
		self.metrics
	}

	pub(crate) fn set_lighting(&mut self, lighting: LightingUniform) {
		self.lighting = lighting;
	}

	pub fn draw(
		&mut self,
		device: &VulkanDevice,
		targets: FrameTargets<'_>,
		pipelines: &VulkanMaterialPipelines,
		camera: &VulkanCamera,
		camera_uniform: &CameraUniform,
		objects: &[RenderObject<'_>],
	) -> Result<FrameStatus, VulkanFrameError> {
		let region = vk::Rect2D::default().extent(targets.swapchain.extent());
		self.draw_with_editor(
			device,
			targets,
			pipelines,
			camera,
			objects,
			FrameView {
				uniform: camera_uniform,
				region,
				editor: None,
				sky: None,
				shading: None,
				vertex_markers: false,
				normal_maps: true,
				local_shadow: None,
				exposure: None,
				atmosphere: None,
				atmosphere_transparent: false,
			},
		)
	}

	pub(crate) fn draw_with_editor(
		&mut self,
		device: &VulkanDevice,
		targets: FrameTargets<'_>,
		pipelines: &VulkanMaterialPipelines,
		camera: &VulkanCamera,
		objects: &[RenderObject<'_>],
		view: FrameView<'_>,
	) -> Result<FrameStatus, VulkanFrameError> {
		if self.invalidated {
			return Ok(FrameStatus::SwapchainNeedsRebuild);
		}
		let _capture = frame_profile::profile_frame(None);
		let result = self.draw_once(device, targets, pipelines, camera, objects, view);
		// Acquisition can leave its semaphore signaled even when recording or
		// submission fails. Only a fresh frame may acquire another image.
		if !matches!(result, Ok(FrameStatus::Rendered)) {
			self.invalidated = true;
		}
		result
	}

	fn draw_once(
		&mut self,
		device: &VulkanDevice,
		targets: FrameTargets<'_>,
		pipelines: &VulkanMaterialPipelines,
		camera: &VulkanCamera,
		objects: &[RenderObject<'_>],
		mut view: FrameView<'_>,
	) -> Result<FrameStatus, VulkanFrameError> {
		let swapchain = targets.swapchain;

		self.wait_complete_for(Phase::FrameFenceWait)?;
		let preparation = frame_profile::phase(Phase::FramePrepare);
		let color_pipelines = view
			.exposure
			.as_ref()
			.map_or(pipelines, |exposure| exposure.world_pipelines);
		if !color_pipelines.has_pbr()
			&& objects
				.iter()
				.any(|object| object.material().pbr_binding().is_some())
		{
			return Err(VulkanFrameError::Material(
				"Color pipelines for PBR materials were not prepared".into(),
			));
		}
		for object in objects {
			if !color_pipelines.has_particle_alpha()
				&& object.transform().flags[0] & super::ModelPushConstants::PARTICLE_OPACITY != 0
			{
				return Err(VulkanFrameError::Material(
					"Particle opacity pipeline was not prepared".into(),
				));
			}
			if !color_pipelines.has_transparency_for(object) {
				return Err(VulkanFrameError::Material(
					"Transparent surface pipeline was not prepared".into(),
				));
			}
		}
		self.acquisition_pending = false;
		self.submission_pending = false;
		if let Some(editor) = &mut view.editor {
			let extent = view.region.extent;
			editor
				.pass
				.prepare(
					device,
					editor.visuals,
					view.uniform,
					[extent.width, extent.height],
				)
				.map_err(VulkanFrameError::Editor)?;
		}

		if let Some(timer) = &mut self.timer
			&& timer.collect()?
			&& let Some((submission, total_ms)) = self.pending_gpu_submission.zip(timer.last_ms())
		{
			self.completed_gpu = Some(GpuFrameTiming {
				submission,
				total_ms,
				shadow_and_setup_ms: timer.last_boundary_ms(),
			});
		}

		self.prepare_instances(device, objects, view.uniform)?;
		if objects.iter().any(|object| object.skin_palette().is_some()) {
			if self.palettes.is_none() {
				self.palettes = Some(super::skinning::PaletteStorage::new(device)?);
			}
			self.palettes.as_mut().unwrap().prepare(objects)?;
		} else if let Some(palettes) = &mut self.palettes {
			palettes.prepare(objects)?;
		}

		camera.update(view.uniform)?;
		let mut lighting = self.lighting;
		lighting.set_probe_grid_active(camera.has_probe_grid());
		let shadow = camera
			.shadow_map()
			.filter(|_| pipelines.has_shadows() && !objects.is_empty())
			.and_then(|map| map.cascaded_uniform(view.uniform, &self.lighting, view.shading))
			.unwrap_or_default();
		camera.update_shadow(&shadow)?;
		if let Some(atmosphere) = &view.atmosphere {
			let region = view.region;
			let broad = lighting.atmosphere_broad_radiance();
			let sun = lighting.atmosphere_sun(shadow.enabled().then(|| shadow.view_projection()));
			let uniform = super::atmosphere_reference::AtmosphereUniform::new(
				atmosphere.profile,
				glam::Mat4::from_cols_array(&view.uniform.view_projection),
				[
					region.offset.x,
					region.offset.y,
					region.extent.width as i32,
					region.extent.height as i32,
				],
				broad,
				sun,
			)
			.map_err(VulkanFrameError::Atmosphere)?;
			atmosphere.target.collect_timing()?;
			atmosphere.target.update_uniform(&uniform)?;
			lighting.set_forward_atmosphere(atmosphere.profile, broad);
		} else if view.atmosphere_transparent {
			lighting.suppress_analytic_fog();
		}
		camera.update_lighting(&lighting)?;
		if let Some(target) = camera.planar().filter(|_| lighting.reflections.plane[2] > 0.0) {
			target.prepare(camera, view.uniform, lighting)?;
		}
		let local_shadow = view.local_shadow.filter(|_| {
			pipelines.has_shadows()
				&& !objects.is_empty()
				&& view.shading.is_none_or(|mode| {
					matches!(
						mode,
						crate::EditorShadingMode::Lit | crate::EditorShadingMode::Lighting
					)
				})
		});
		camera.update_local_shadow(
			&local_shadow
				.map(LocalShadowViews::uniform)
				.unwrap_or_default(),
		)?;
		unsafe {
			self.device
				.reset_fences(&[self.acquisition_fence, self.in_flight])?;
		}
		drop(preparation);

		let acquire = frame_profile::phase(Phase::AcquireImage);
		let (image_index, acquire_suboptimal) = match swapchain.acquire_next_image(
			u64::MAX,
			self.image_available,
			self.acquisition_fence,
		) {
			Ok(result) => result,

			Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
				return Ok(FrameStatus::SwapchainNeedsRebuild);
			}

			Err(error) => {
				return Err(error.into());
			}
		};
		drop(acquire);
		self.acquisition_pending = true;
		*self.completion_observed.get_mut() = false;

		let recording = frame_profile::phase(Phase::RecordCommands);
		unsafe {
			self.device
				.reset_command_pool(self.command_pool, vk::CommandPoolResetFlags::empty())?;
		}

		let mesh_metrics = self.record_draw_commands(
			targets,
			image_index,
			pipelines,
			camera,
			shadow.enabled(),
			shadow.near_view_projection().is_some(),
			local_shadow.is_some(),
			objects,
			&view,
		)?;
		drop(recording);

		let wait_semaphores = [self.image_available];

		let wait_stages = [vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT];

		let command_buffers = [self.command_buffer];

		let render_finished = self.render_finished[image_index as usize];

		let signal_semaphores = [render_finished];

		let submit_info = vk::SubmitInfo::default()
			.wait_semaphores(&wait_semaphores)
			.wait_dst_stage_mask(&wait_stages)
			.command_buffers(&command_buffers)
			.signal_semaphores(&signal_semaphores);

		{
			let _submit = frame_profile::phase(Phase::QueueSubmit);
			unsafe {
				self.device.queue_submit(
					device.graphics_queue(),
					&[submit_info],
					self.in_flight,
				)?;
			}
		}
		self.submission_pending = true;
		if let Some(timer) = &mut self.timer {
			timer.mark_submitted();
		}
		if let Some(atmosphere) = &view.atmosphere {
			atmosphere.target.mark_submitted();
		}
		let (editor_draws, editor_triangles) = view
			.editor
			.as_ref()
			.map_or((0, 0), |editor| editor.pass.draw_counts());
		self.metrics = DrawMetrics {
			skin_palette_matrices: self
				.palettes
				.as_ref()
				.map_or(0, |p| p.matrix_count() as u64),
			draw_calls: mesh_metrics.draw_calls + editor_draws,
			triangles: mesh_metrics.triangles + editor_triangles,
			gpu_time_ms: self.timer.as_ref().and_then(GpuTimer::last_ms),
			gpu_timestamps_supported: self.timer.is_some(),
			atmosphere_integration_gpu_ms: view
				.atmosphere
				.as_ref()
				.and_then(|atmosphere| atmosphere.target.integration_ms()),
			atmosphere_resolve_gpu_ms: view
				.atmosphere
				.as_ref()
				.and_then(|atmosphere| atmosphere.target.resolve_ms()),
			..mesh_metrics
		};

		let submission = crate::metrics::frame(&self.device, self.metrics);
		let present_started = crate::metrics::presentation_start();
		if present_started.is_some() {
			self.pending_gpu_submission = submission;
		}
		let present_suboptimal =
			match swapchain.present(device.present_queue(), &signal_semaphores, image_index) {
				Ok(suboptimal) => suboptimal,

				Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
					return Ok(FrameStatus::SwapchainNeedsRebuild);
				}

				Err(error) => {
					return Err(error.into());
				}
			};
		if let Some(started) = present_started {
			crate::metrics::presented(&self.device, started, submission, self.completed_gpu);
		}

		if acquire_suboptimal || present_suboptimal {
			return Ok(FrameStatus::SwapchainNeedsRebuild);
		}

		Ok(FrameStatus::Rendered)
	}

	fn prepare_instances(
		&mut self,
		device: &VulkanDevice,
		objects: &[RenderObject<'_>],
		camera: &CameraUniform,
	) -> Result<(), VulkanFrameError> {
		if objects.len() > MAX_FRAME_INSTANCES {
			return Err(VulkanFrameError::TooManyInstances);
		}
		let instances = self.instances.as_mut().expect("live frame storage");
		if objects.len() > instances.capacity {
			let capacity = objects.len().next_power_of_two().min(MAX_FRAME_INSTANCES);
			instances.buffer =
				VulkanBuffer::host_vertex(device, (capacity * size_of::<InstanceData>()) as u64)?;
			instances.capacity = capacity;
		}
		draw_plan::build(
			objects,
			camera,
			&mut instances.order,
			&mut instances.transparent_order,
			&mut instances.data,
			&mut instances.batches,
		);
		instances.buffer.write(&instances.data)?;
		Ok(())
	}
}

impl Drop for VulkanFrame {
	fn drop(&mut self) {
		unsafe {
			for semaphore in self.render_finished.drain(..) {
				self.device.destroy_semaphore(semaphore, None);
			}

			self.device.destroy_semaphore(self.image_available, None);

			self.device.destroy_fence(self.in_flight, None);
			self.device.destroy_fence(self.acquisition_fence, None);

			self.device.destroy_command_pool(self.command_pool, None);
		}
	}
}

#[cfg(test)]
#[path = "../../tests/unit/vulkan/frame.rs"]
mod construction_tests;
