use std::{
	cell::OnceCell,
	mem::ManuallyDrop,
	sync::{
		Arc,
		atomic::{AtomicBool, Ordering},
	},
};

use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

use crate::{
	EditorShadingMode,
	frame_profile::{self, Phase},
	vulkan::{mesh::EditorTopologyBudget, *},
};

use crate::vulkan::{local_shadow_geometry::LocalShadowViews, local_shadow_map::LocalShadowMap};

mod adaptive_wake;
mod atmosphere;
mod exposure;
mod reflection;
mod targets;

use targets::finish_draw;

trait WindowOwner: HasDisplayHandle + HasWindowHandle {}
impl<T: HasDisplayHandle + HasWindowHandle> WindowOwner for T {}

struct RendererResources {
	max_viewport_dimensions: [u32; 2],
	viewport_bounds: [f32; 2],
	atmosphere: Option<Box<crate::vulkan::atmosphere::AtmosphereTarget>>,
	targets: Option<RenderTargets>,
	hdr: Option<Box<exposure::ExposureResources>>,
	editor: Option<crate::vulkan::editor::EditorPass>,
	sky: Option<crate::vulkan::sky::SkyPass>,
	sky_panorama_pass: Option<crate::vulkan::sky::SkyPass>,
	sky_panorama: Option<Arc<VulkanTexture>>,
	probe_panorama: Option<Arc<VulkanTexture>>,
	pipelines: Option<VulkanMaterialPipelines>,
	camera: VulkanCamera,
	material_layout: Arc<VulkanMaterialLayout>,
	pbr_material_layout: OnceCell<Arc<pbr_material::PbrMaterialLayout>>,
	device: VulkanDevice,
	surface: VulkanSurface,
	instance: VulkanInstance,
	_window: Arc<dyn WindowOwner>,
}

struct RenderTargets {
	frame: VulkanFrame,
	depth: VulkanDepthBuffer,
	depth_sampled: bool,
	swapchain: VulkanSwapchain,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawStatus {
	Rendered,
	Suspended,
	NeedsRedraw,
}

/// Owns a presentation renderer. Uploaded resources must be released before this owner.
/// Field order releases GPU dependants before the device, surface, instance and window.
pub struct WindowRenderer {
	// Vulkan dispatch tables make this ownership tree large. Heap ownership
	// keeps debug constructor/move temporaries off the native main stack while
	// retaining the same ordered shutdown and uncertain-completion policy.
	resources: ManuallyDrop<Box<RendererResources>>,
	size: [u32; 2],
	dirty: bool,
	// Includes the program table. Keep the renderer handle small and reuse this
	// allocation when replacing lights or publishing per-view material programs.
	lighting: Box<LightingUniform>,
	local_shadow: Option<Box<LocalShadowViews>>,
	local_shadow_source: Option<(usize, Light)>,
	probe_grid_digest: Option<[u8; 32]>,
	exposure: exposure::ExposureState,
	atmosphere: atmosphere::AtmosphereState,
	editor_visuals: crate::EditorVisuals,
	sky: Option<SkyGradient>,
	reflection_probe: Option<ReflectionProbe>,
	reflection_plane: Option<f32>,
	planar_active: bool,
	editor_topology: Option<EditorTopologyBudget>,
	external_resources_retained: AtomicBool,
}

impl WindowRenderer {
	pub fn new<W: HasDisplayHandle + HasWindowHandle + 'static>(
		window: Arc<W>,
		width: u32,
		height: u32,
	) -> Result<Self, String> {
		Self::create(window, width, height, None)
	}

	/// Retain mesh data for editor wireframe draws and static surface picking.
	pub fn new_editor<W: HasDisplayHandle + HasWindowHandle + 'static>(
		window: Arc<W>,
		width: u32,
		height: u32,
	) -> Result<Self, String> {
		Self::create(window, width, height, Some(EditorTopologyBudget::default()))
	}

	fn create<W: HasDisplayHandle + HasWindowHandle + 'static>(
		window: Arc<W>,
		width: u32,
		height: u32,
		editor_topology: Option<EditorTopologyBudget>,
	) -> Result<Self, String> {
		let display = window.display_handle().map_err(|e| e.to_string())?.as_raw();
		let handle = window.window_handle().map_err(|e| e.to_string())?.as_raw();
		let instance = VulkanInstance::for_display(display).map_err(|e| e.to_string())?;
		let surface = VulkanSurface::new(&instance, display, handle).map_err(|e| e.to_string())?;
		let device =
			VulkanDevice::for_surface(instance.raw(), &surface).map_err(|e| e.to_string())?;
		let camera = VulkanCamera::new(instance.raw(), &device).map_err(|e| e.to_string())?;
		let limits = unsafe {
			instance
				.raw()
				.get_physical_device_properties(device.physical_device())
		}
		.limits;
		let material_layout =
			Arc::new(VulkanMaterialLayout::new(device.raw()).map_err(|e| e.to_string())?);
		let mut renderer = Self {
			resources: ManuallyDrop::new(Box::new(RendererResources {
				max_viewport_dimensions: limits.max_viewport_dimensions,
				viewport_bounds: limits.viewport_bounds_range,
				targets: None,
				atmosphere: None,
				hdr: None,
				editor: None,
				sky: None,
				sky_panorama_pass: None,
				sky_panorama: None,
				probe_panorama: None,
				pipelines: None,
				camera,
				material_layout,
				pbr_material_layout: OnceCell::new(),
				device,
				surface,
				instance,
				_window: window,
			})),
			size: [width, height],
			dirty: true,
			lighting: Box::default(),
			local_shadow: None,
			local_shadow_source: None,
			probe_grid_digest: None,
			exposure: exposure::ExposureState::default(),
			atmosphere: atmosphere::AtmosphereState::default(),
			editor_visuals: crate::EditorVisuals::default(),
			sky: None,
			reflection_probe: None,
			reflection_plane: None,
			planar_active: false,
			editor_topology,
			external_resources_retained: AtomicBool::new(false),
		};
		renderer.prepare()?;
		Ok(renderer)
	}

	/// The physical device actually selected for this presentation surface.
	pub fn physical_device_info(&self) -> PhysicalDeviceInfo {
		let p = unsafe {
			self.resources
				.instance
				.raw()
				.get_physical_device_properties(self.resources.device.physical_device())
		};
		PhysicalDeviceInfo {
			name: unsafe { std::ffi::CStr::from_ptr(p.device_name.as_ptr()) }
				.to_string_lossy()
				.into_owned(),
			device_type: p.device_type,
			api_version: p.api_version,
			driver_version: p.driver_version,
			vendor_id: p.vendor_id,
			device_id: p.device_id,
		}
	}
	/// Upload a bounded group with one submission. Results preserve input order
	/// and are ready to draw on return; staging is retained until completion.
	pub fn upload_batch(
		&self,
		meshes: &[crate::MeshUpload<'_>],
		textures: &[crate::Rgba8Upload<'_>],
	) -> Result<crate::UploadedBatch, String> {
		let textures: Vec<_> = textures.iter().copied().map(Into::into).collect();
		self.upload_batch_with_color_space(meshes, &textures)
	}

	/// Upload a bounded group with explicit color space for each texture.
	pub fn upload_batch_with_color_space(
		&self,
		meshes: &[crate::MeshUpload<'_>],
		textures: &[crate::Rgba8UploadWithColorSpace<'_>],
	) -> Result<crate::UploadedBatch, String> {
		let mut uploaded = crate::vulkan::upload_batch::upload(
			self.resources.instance.raw(),
			&self.resources.device,
			&self.resources.material_layout,
			meshes,
			textures,
		)?;
		if let Some(budget) = &self.editor_topology {
			for (mesh, input) in uploaded.meshes.iter_mut().zip(meshes) {
				mesh.retain_editor_topology(budget, input.indices);
				mesh.retain_editor_pick_geometry(budget, input.vertices, input.indices);
			}
		}
		Ok(uploaded)
	}
	/// Exact instrumented allocation sizes, including alignment and staging,
	/// with driver-owned presentation memory explicitly excluded.
	pub fn resource_metrics(&self) -> Option<engine_logger::metrics::MetricsSnapshot> {
		crate::metrics::snapshot(self.resources.device.raw())
	}
	pub fn create_dynamic_mesh(
		&self,
		vertices: usize,
		indices: usize,
	) -> Result<VulkanMesh, String> {
		VulkanMesh::dynamic(
			self.resources.instance.raw(),
			&self.resources.device,
			vertices,
			indices,
		)
		.map_err(|e| e.to_string())
	}

	pub fn write_dynamic_mesh(
		&self,
		mesh: &mut VulkanMesh,
		vertices: &[Vertex],
		indices: &[u32],
	) -> Result<(), String> {
		if let Some(targets) = &self.resources.targets {
			targets
				.frame
				.wait_complete_for(Phase::MeshFenceWait)
				.map_err(|e| e.to_string())?;
		}
		mesh.write_dynamic(vertices, indices)
			.map_err(|e| e.to_string())
	}
	/// Validated CPU state; upload occurs after the previous frame completes.
	/// The active directional map's clip transform, for culling shadow casters.
	pub fn directional_shadow_view_projection(
		&self,
		camera: &CameraUniform,
		shading: Option<EditorShadingMode>,
	) -> Option<glam::Mat4> {
		self.directional_shadow_view_projections(camera, shading)[0]
	}

	/// Directional light clip transforms in far, near order for independent caster culling.
	pub fn directional_shadow_view_projections(
		&self,
		camera: &CameraUniform,
		shading: Option<EditorShadingMode>,
	) -> [Option<glam::Mat4>; 2] {
		if !self
			.resources
			.pipelines
			.as_ref()
			.is_some_and(VulkanMaterialPipelines::has_shadows)
		{
			return [None; 2];
		}
		let shadow = self
			.resources
			.camera
			.shadow_map()
			.and_then(|map| map.cascaded_uniform(camera, &self.lighting, shading));
		shadow.map_or([None; 2], |shadow| {
			[Some(shadow.view_projection()), shadow.near_view_projection()]
		})
	}

	/// Replace this view's program table. A slot is one-based, zero disables the effect.
	/// Invalid input preserves the complete previous table. Empty input clears it.
	pub fn set_material_effects(&mut self, programs: &[[[u32; 4]; 17]]) -> Result<(), String> {
		self.lighting.set_material_effects(programs)
	}

	/// Advance wet surfaces and material effects with the host's environmental time.
	pub fn set_surface_weather(&mut self, elapsed_seconds: f64, rain_intensity: f32) {
		self.lighting.set_surface_time_seconds(elapsed_seconds);
		self.lighting.set_surface_rain_intensity(rain_intensity);
	}

	pub fn set_lights(&mut self, lights: &[Light]) -> Result<(), String> {
		self.set_lights_with_local_shadow(lights, None)
	}

	/// Set scene lights and the optional rendered index of one local shadow caster.
	/// A rejected selection or allocation leaves the preceding lighting intact.
	pub fn set_lights_with_local_shadow(
		&mut self,
		lights: &[Light],
		selected_index: Option<usize>,
	) -> Result<(), String> {
		let mut lighting = LightingUniform::from_lights(lights)?;
		let selected = selected_index
			.map(|index| {
				lights
					.get(index)
					.copied()
					.map(|light| (index, light))
					.ok_or("Local shadow selection is outside the active lights")
			})
			.transpose()?;
		lighting.retain_environment(&self.lighting);
		if selected == self.local_shadow_source {
			*self.lighting = lighting;
			return Ok(());
		}
		let local = LightingUniform::prepare_local_shadow(lights, selected_index)?.map(Box::new);
		let layers = local.as_ref().map_or(0, |views| views.layer_count());
		let previous_layers = self
			.resources
			.camera
			.local_shadow_map()
			.map_or(0, LocalShadowMap::active_layers);
		if previous_layers != layers {
			let candidate = LocalShadowMap::new(
				self.resources.instance.raw(),
				&self.resources.device,
				layers,
			)
			.map_err(|error| format!("Prepare local light shadow: {error}"))?;
			self.wait_for_scene_draw()?;
			self.resources.camera.replace_local_shadow(candidate);
		}
		*self.lighting = lighting;
		self.local_shadow = local;
		self.local_shadow_source = selected;
		self.invalidate_exposure_measurement();
		Ok(())
	}

	/// Local light view projections for conservative scene-frustum culling.
	pub fn local_shadow_view_projections(&self) -> impl ExactSizeIterator<Item = glam::Mat4> + '_ {
		let views = self.local_shadow.as_deref();
		let count = views.map_or(0, LocalShadowViews::layer_count);
		(0..count).map(move |layer| {
			views
				.expect("positive layer count")
				.view_projection(layer as usize)
		})
	}

	pub fn set_ambient(&mut self, ambient: [f32; 3]) -> Result<(), String> {
		self.lighting.set_ambient(ambient)
	}

	/// Upload one static irradiance grid for this view, keyed by its asset content digest.
	/// A failed validation or upload leaves the preceding grid active.
	pub fn set_probe_grid(
		&mut self,
		input: Option<([u8; 32], ProbeGridInput<'_>)>,
	) -> Result<(), String> {
		let digest = input.as_ref().map(|&(digest, _)| digest);
		if digest == self.probe_grid_digest {
			return Ok(());
		}
		let candidate = input
			.map(|(_, input)| input.upload(self.resources.instance.raw(), &self.resources.device))
			.transpose()?;
		self.wait_for_scene_draw()?;
		self.resources.camera.replace_probe_grid(candidate);
		self.probe_grid_digest = digest;
		self.invalidate_exposure_measurement();
		Ok(())
	}

	/// Estimate linear RGB light reaching a forward-facing aperture at the given eye position.
	pub fn aperture_light(&self, eye: [f32; 3], target: [f32; 3]) -> [f32; 3] {
		self.lighting.aperture_light(eye, target)
	}

	/// Configure height and distance fog for the active scene.
	pub fn set_fog(&mut self, fog: Option<Fog>) -> Result<(), String> {
		self.lighting.set_fog(fog)
	}

	/// Active scene background. An absent sky uses the existing color clear.
	pub fn set_sky(&mut self, sky: Option<SkyGradient>) {
		self.sky = sky;
	}

	/// Retain the currently sampled texture until Vulkan finishes its last draw.
	pub fn set_sky_panorama(&mut self, panorama: Option<Arc<VulkanTexture>>) -> Result<(), String> {
		if panorama
			.as_ref()
			.is_some_and(|texture| !texture.belongs_to(self.resources.device.raw()))
		{
			return Err("Sky Panorama texture belongs to a different Vulkan device".into());
		}
		let current = self.resources.sky_panorama.as_ref();
		if (current.is_none() && panorama.is_none())
			|| current
				.zip(panorama.as_ref())
				.is_some_and(|(old, new)| Arc::ptr_eq(old, new))
		{
			return Ok(());
		}
		if current.is_some() {
			self.wait_idle()?;
		} else {
			self.wait_for_scene_draw()?;
		}
		self.resources.camera.replace_environment(panorama.as_deref());
		self.resources.sky_panorama = panorama;
		self.invalidate_exposure_measurement();
		Ok(())
	}

	/// Editor-only presentation; no scene entities/materials are created.
	pub fn set_editor_visuals(&mut self, visuals: &crate::EditorVisuals) -> Result<(), String> {
		visuals.validate()?;
		self.editor_visuals.grid = visuals.grid;
		self.editor_visuals.lines.clone_from(&visuals.lines);
		Ok(())
	}

	pub fn last_metrics(&self) -> DrawMetrics {
		self.resources
			.targets
			.as_ref()
			.map(|targets| targets.frame.last_metrics())
			.unwrap_or_default()
	}

	pub fn draw(
		&mut self,
		camera: &CameraUniform,
		objects: &[RenderObject<'_>],
	) -> Result<DrawStatus, String> {
		self.draw_region(camera, objects, None, None, true)
	}

	/// Render into physical [x, y, width, height]. Screen-space geometry uses content-local coordinates.
	pub fn draw_in_rect(
		&mut self,
		camera: &CameraUniform,
		objects: &[RenderObject<'_>],
		pixels: [u32; 4],
	) -> Result<DrawStatus, String> {
		self.draw_region(camera, objects, Some(pixels), None, true)
	}

	/// Draw editor geometry and overlays in physical [x, y, width, height].
	pub fn draw_editor_in_rect(
		&mut self,
		camera: &CameraUniform,
		objects: &[RenderObject<'_>],
		pixels: [u32; 4],
		mode: EditorShadingMode,
	) -> Result<DrawStatus, String> {
		self.draw_region(camera, objects, Some(pixels), Some(mode), true)
	}

	/// Draw a Prop preview with a per-draw normal detail toggle.
	pub fn draw_prop_preview_in_rect(
		&mut self,
		camera: &CameraUniform,
		objects: &[RenderObject<'_>],
		pixels: [u32; 4],
		shading: EditorShadingMode,
		normal_maps: bool,
	) -> Result<DrawStatus, String> {
		self.draw_region(camera, objects, Some(pixels), Some(shading), normal_maps)
	}

	fn draw_region(
		&mut self,
		camera: &CameraUniform,
		objects: &[RenderObject<'_>],
		pixels: Option<[u32; 4]>,
		shading: Option<EditorShadingMode>,
		normal_maps: bool,
	) -> Result<DrawStatus, String> {
		let _capture = frame_profile::profile_frame(None);
		let status = self.draw_region_inner(camera, objects, pixels, shading, normal_maps);
		if !matches!(status, Ok(DrawStatus::Rendered)) {
			self.exposure.reset();
		}
		status
	}

	fn draw_region_inner(
		&mut self,
		camera: &CameraUniform,
		objects: &[RenderObject<'_>],
		pixels: Option<[u32; 4]>,
		shading: Option<EditorShadingMode>,
		normal_maps: bool,
	) -> Result<DrawStatus, String> {
		let preparation = frame_profile::phase(Phase::RendererPrepare);
		let Some(extent) = self.prepare()? else {
			return Ok(DrawStatus::Suspended);
		};
		let wireframe = shading == Some(EditorShadingMode::Wireframe);
		let markers = shading.is_some() && objects.iter().any(RenderObject::shows_vertex_markers);
		if wireframe {
			for object in objects {
				object
					.mesh()
					.prepare_editor_edges(self.resources.instance.raw(), &self.resources.device);
			}
		}
		let edges = wireframe
			&& objects
				.iter()
				.any(|object| object.mesh().editor_edges().is_some());
		let region = validated_region(
			pixels.unwrap_or([0, 0, extent[0], extent[1]]),
			extent,
			self.resources.max_viewport_dimensions,
			self.resources.viewport_bounds,
		)?;
		let hdr = self.prepare_exposure(edges, markers, shading)?;
		let volumetrics = self.prepare_atmosphere(hdr, shading, camera)?;
		self.prepare_reflections(hdr, shading, region.extent, objects)?;
		let now = std::time::Instant::now();
		self.exposure.set_region(region);
		let resources = &mut **self.resources;
		let pipelines = resources.pipelines.as_mut().expect("prepared pipelines");
		let prepare_pipelines = exposure::PreparePipelines {
			device: resources.device.raw(),
			camera: resources.camera.descriptor_set_layout(),
			texture: resources.material_layout.raw(),
			pbr: (!hdr)
				.then(|| resources.pbr_material_layout.get())
				.flatten()
				.map(|layout| layout.raw()),
			edges: !hdr && edges,
			markers: !hdr && markers,
		};
		prepare_pipelines.apply(pipelines)?;
		let world = resources
			.hdr
			.as_deref_mut()
			.filter(|_| hdr)
			.map_or(&mut *pipelines, exposure::ExposureResources::world_pipelines);
		world.prepare_translucency(
			resources.device.raw(),
			resources.camera.descriptor_set_layout(),
			resources.material_layout.raw(),
			resources.pbr_material_layout.get().map(|layout| layout.raw()),
			objects,
		)?;
		let overdraw = shading == Some(EditorShadingMode::Overdraw);
		if overdraw {
			pipelines.prepare_overdraw(
				resources.device.raw(),
				resources.camera.descriptor_set_layout(),
				resources.material_layout.raw(),
			)?;
		}
		let targets = resources.targets.as_mut().expect("prepared render targets");
		let hdr_resources = resources.hdr.as_deref().filter(|_| hdr);
		let sky = if let Some(gradient) = self.sky.filter(|_| !overdraw) {
			let color = targets.swapchain.format();
			let depth = targets.depth.format();
			let texture = resources.sky_panorama.as_deref();
			let pass = if let Some(hdr) = hdr_resources {
				hdr.sky_pass(texture.is_some())
			} else {
				let pass_slot = if texture.is_some() {
					&mut resources.sky_panorama_pass
				} else {
					&mut resources.sky
				};
				exposure::prepare_sky(
					pass_slot,
					resources.device.raw(),
					color,
					depth,
					texture.map(|_| resources.material_layout.raw()),
				)?
			};
			Some(crate::vulkan::frame::FrameSky {
				pass,
				gradient,
				panorama: texture,
			})
		} else {
			None
		};
		let editor = if self.editor_visuals.is_empty() {
			None
		} else {
			if resources.editor.as_ref().is_none_or(|pass| {
				!pass.supports_formats(targets.swapchain.format(), targets.depth.format())
			}) {
				resources.editor = Some(crate::vulkan::editor::EditorPass::new(
					&resources.device,
					targets.swapchain.format(),
					targets.depth.format(),
				)?);
			}
			let pass = resources.editor.as_mut().expect("editor pass initialized");
			Some(crate::vulkan::frame::FrameEditor {
				pass,
				visuals: &self.editor_visuals,
			})
		};
		let mut lighting = *self.lighting;
		lighting.set_restoration_active(hdr && self.exposure.restoration_active());
		lighting.set_fog_camera(camera);
		lighting.set_surface_sky(self.sky);
		lighting.set_reflections(
			self.reflection_probe,
			resources.sky_panorama.is_some(),
			resources.probe_panorama.is_some(),
			self.reflection_plane.filter(|_| self.planar_active),
			region,
		);
		if hdr {
			self.exposure
				.observe_world(camera.view_projection, lighting);
		}
		targets.frame.set_lighting(lighting);
		let exposure = hdr_resources
			.map(|resources| self.exposure.frame(resources, region, now))
			.transpose()
			.map_err(str::to_owned)?;
		let atmosphere = volumetrics
			.filter(|profile| profile.density > 0.0)
			.map(|profile| crate::vulkan::atmosphere::AtmosphereFrame {
				target: resources
					.atmosphere
					.as_deref()
					.expect("prepared atmospheric pass"),
				profile,
			});
		drop(preparation);
		let result = targets.frame.draw_with_editor(
			&resources.device,
			FrameTargets {
				swapchain: &targets.swapchain,
				depth_buffer: &targets.depth,
			},
			pipelines,
			&resources.camera,
			objects,
			crate::vulkan::frame::FrameView {
				uniform: camera,
				region,
				editor,
				sky,
				shading,
				vertex_markers: markers,
				normal_maps,
				local_shadow: self.local_shadow.as_deref(),
				exposure,
				atmosphere,
				atmosphere_transparent: volumetrics.is_some_and(|profile| profile.density == 0.0),
			},
		);
		let status = finish_draw(&mut self.dirty, result);
		self.exposure
			.finish(now, hdr && matches!(status, Ok(DrawStatus::Rendered)));
		status
	}

	pub fn upload_mesh(
		&self,
		vertices: &[Vertex],
		indices: &[u32],
	) -> Result<VulkanMesh, VulkanMeshError> {
		let mut mesh = VulkanMesh::new(
			self.resources.instance.raw(),
			&self.resources.device,
			vertices,
			indices,
		)?;
		if let Some(budget) = &self.editor_topology {
			mesh.retain_editor_topology(budget, indices);
			mesh.retain_editor_pick_geometry(budget, vertices, indices);
		}
		Ok(mesh)
	}

	pub fn upload_skinned_mesh(
		&self,
		vertices: &[Vertex],
		indices: &[u32],
		influences: &[crate::vulkan::mesh::SkinInfluence],
	) -> Result<VulkanMesh, VulkanMeshError> {
		let mut mesh = VulkanMesh::new_skinned(
			self.resources.instance.raw(),
			&self.resources.device,
			vertices,
			indices,
			influences,
		)?;
		if let Some(budget) = &self.editor_topology {
			mesh.retain_editor_topology(budget, indices);
		}
		Ok(mesh)
	}

	pub fn upload_rgba8(
		&self,
		width: u32,
		height: u32,
		pixels: &[u8],
	) -> Result<VulkanTexture, VulkanTextureError> {
		VulkanTexture::from_rgba8(
			self.resources.instance.raw(),
			&self.resources.device,
			Arc::clone(&self.resources.material_layout),
			width,
			height,
			pixels,
		)
	}

	/// Upload color or data without changing the established sRGB upload path.
	pub fn upload_rgba8_with_color_space(
		&self,
		width: u32,
		height: u32,
		pixels: &[u8],
		color_space: TextureColorSpace,
	) -> Result<VulkanTexture, VulkanTextureError> {
		VulkanTexture::from_rgba8_with_color_space(
			self.resources.instance.raw(),
			&self.resources.device,
			Arc::clone(&self.resources.material_layout),
			width,
			height,
			pixels,
			color_space,
		)
	}

	/// Upload a complete authored mip chain with linear minification and mip interpolation.
	pub fn upload_rgba8_mips(
		&self,
		upload: crate::Rgba8MipUpload<'_>,
	) -> Result<VulkanTexture, VulkanTextureError> {
		VulkanTexture::from_rgba8_mips(
			self.resources.instance.raw(),
			&self.resources.device,
			Arc::clone(&self.resources.material_layout),
			upload,
		)
	}

	/// Resolve a material with its base and normal textures already configured.
	pub fn prepare_pbr_material(
		&self,
		material: VulkanMaterial,
		input: PbrMaterialInput,
	) -> Result<VulkanMaterial, String> {
		if material.surface().wet_surface || material.water_sort_center().is_some() {
			return Err("PBR requires a dry opaque or masked surface".into());
		}
		let resources = &**self.resources;
		let layout = match resources.pbr_material_layout.get() {
			Some(layout) => layout,
			None => {
				let layout = pbr_material::PbrMaterialLayout::new(resources.device.raw())
					.map_err(|error| error.to_string())?;
				resources
					.pbr_material_layout
					.get_or_init(|| Arc::new(layout))
			}
		};
		let binding = VulkanPbrBinding::new(
			resources.instance.raw(),
			&resources.device,
			Arc::clone(layout),
			material.texture_arc(),
			material.normal_texture_arc(),
			input,
		)?;
		Ok(material.with_pbr_binding(binding))
	}

	/// Wait for the current target's submitted draw to release its mesh and
	/// texture references. The presentation engine retains the swapchain image.
	pub fn wait_for_scene_draw(&self) -> Result<(), String> {
		if let Some(targets) = &self.resources.targets {
			targets
				.frame
				.wait_complete()
				.map_err(|error| error.to_string())?;
		}
		Ok(())
	}

	/// Call before releasing external meshes/textures that may still be in flight.
	pub fn wait_idle(&self) -> Result<(), String> {
		self.wait_idle_raw().map_err(|e| e.to_string())
	}

	/// Release external GPU owners after completion or device loss. If completion
	/// cannot be established, retain both these resources and the renderer's
	/// device/window ownership tree, even if a later wait succeeds.
	pub fn retire_resources<T: 'static>(&self, resources: T) -> Result<(), String> {
		retire_external(
			resources,
			self.wait_idle_raw(),
			&self.external_resources_retained,
		)
		.map_err(|error| error.to_string())
	}

	fn wait_idle_raw(&self) -> Result<(), ash::vk::Result> {
		if let Some(targets) = &self.resources.targets {
			targets.frame.wait_complete_raw()?;
		}
		let _timing = frame_profile::phase(Phase::DeviceIdleWait);
		unsafe { self.resources.device.raw().device_wait_idle() }
	}
}

fn validated_region(
	[x, y, width, height]: [u32; 4],
	extent: [u32; 2],
	max_dimensions: [u32; 2],
	bounds: [f32; 2],
) -> Result<ash::vk::Rect2D, String> {
	for (origin, size, limit, max_size) in [
		(x, width, extent[0], max_dimensions[0]),
		(y, height, extent[1], max_dimensions[1]),
	] {
		if size == 0
			|| size > max_size
			|| origin
				.checked_add(size)
				.is_none_or(|end| end > limit.min(i32::MAX as u32))
			|| (origin as f32) < bounds[0]
			|| (origin as f32 + size as f32) > bounds[1]
		{
			return Err(
				"Render rectangle exceeds the prepared attachment or device viewport limits".into(),
			);
		}
	}
	Ok(ash::vk::Rect2D {
		offset: ash::vk::Offset2D {
			x: x as i32,
			y: y as i32,
		},
		extent: ash::vk::Extent2D { width, height },
	})
}

impl Drop for WindowRenderer {
	fn drop(&mut self) {
		let completed = self.wait_idle_raw();
		// Drop is the only path that takes this owner; the field cannot drop again.
		let resources = unsafe { ManuallyDrop::take(&mut self.resources) };
		if *self.external_resources_retained.get_mut() {
			std::mem::forget(resources);
			return;
		}
		if let Err(error) = release_after_idle(resources, completed) {
			engine_logger::error!(
				"Retaining renderer resources after unrecoverable shutdown wait failure: {error:?}"
			);
		}
	}
}

fn retire_external<T>(
	resources: T,
	completed: Result<(), ash::vk::Result>,
	retained: &AtomicBool,
) -> Result<(), ash::vk::Result> {
	if let Err(error) = release_after_idle(resources, completed) {
		retained.store(true, Ordering::Release);
		return Err(error);
	}
	Ok(())
}

fn release_after_idle<T>(
	resources: T,
	completed: Result<(), ash::vk::Result>,
) -> Result<(), ash::vk::Result> {
	match completed {
		Ok(()) | Err(ash::vk::Result::ERROR_DEVICE_LOST) => {
			drop(resources);
			Ok(())
		}
		Err(error) => {
			// Pending draws may reference targets, uniforms and the native surface.
			// Retain their complete ownership tree, including the loader and window.
			std::mem::forget(resources);
			Err(error)
		}
	}
}

#[cfg(test)]
#[path = "../tests/unit/window_renderer.rs"]
mod tests;
