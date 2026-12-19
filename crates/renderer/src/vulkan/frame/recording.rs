use ash::vk;

use super::{FrameTargets, FrameView, VulkanFrame, VulkanFrameError, draw_plan::DrawBatch};
use crate::{
	EditorShadingMode,
	vulkan::{
		DrawMetrics, ModelPushConstants, RenderObject, VulkanCamera, VulkanMaterialPipelines,
		pipeline::MeshPass, skinning,
	},
};

const WIREFRAME_EDGE_COLOR: u32 = 32;
const VERTEX_MARKER_COLOR: u32 = 64;
const WIREFRAME_SURFACE_COLOR: u32 = 128;

#[derive(Clone, Copy)]
enum DrawTarget {
	Color,
	Reflection,
	HdrWorld,
	AtmosphereOpaque,
	AtmosphereEffects,
	Overlay,
	DirectionalShadow,
	NearDirectionalShadow,
	LocalShadow(u32),
}

impl VulkanFrame {
	pub(super) fn record_draw_commands(
		&self,
		targets: FrameTargets<'_>,
		image_index: u32,
		pipelines: &VulkanMaterialPipelines,
		camera: &VulkanCamera,
		shadow_enabled: bool,
		near_shadow_enabled: bool,
		local_shadow_enabled: bool,
		objects: &[RenderObject<'_>],
		view: &FrameView<'_>,
	) -> Result<DrawMetrics, VulkanFrameError> {
		let region = view.region;
		let image = targets.swapchain.images()[image_index as usize];
		let image_view = targets.swapchain.image_views()[image_index as usize];
		let extent = targets.swapchain.extent();
		let depth_image = targets.depth_buffer.image();
		let depth_view = targets.depth_buffer.view();
		let exposure = view.exposure.as_ref();
		let atmosphere = view.atmosphere.as_ref();

		let begin_info = vk::CommandBufferBeginInfo::default()
			.flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);

		unsafe {
			self.device
				.begin_command_buffer(self.command_buffer, &begin_info)?;
			if let Some(timer) = &self.timer {
				timer.record_begin(self.command_buffer);
			}
		}

		let camera_descriptor_set = camera.descriptor_set();
		let mut far_shadow_work = DrawMetrics::default();
		let mut near_shadow_work = DrawMetrics::default();
		if let Some(shadow) = camera.shadow_map() {
			let draw = shadow_enabled.then_some(|| {
				far_shadow_work = self.record_mesh_draws(
					pipelines,
					camera_descriptor_set,
					objects,
					view,
					DrawTarget::DirectionalShadow,
				);
			});
			let draw_near = near_shadow_enabled.then_some(|| {
				near_shadow_work = self.record_mesh_draws(
					pipelines,
					camera_descriptor_set,
					objects,
					view,
					DrawTarget::NearDirectionalShadow,
				);
			});
			let stages = if atmosphere.is_some() {
				vk::PipelineStageFlags::FRAGMENT_SHADER | vk::PipelineStageFlags::COMPUTE_SHADER
			} else {
				vk::PipelineStageFlags::FRAGMENT_SHADER
			};
			shadow.record_cascades(self.command_buffer, stages, draw, draw_near);
		}
		let mut local_shadow_draw_calls = 0;
		if let Some(shadow) = camera.local_shadow_map() {
			shadow.record(
				self.command_buffer,
				local_shadow_enabled.then_some(|layer| {
					local_shadow_draw_calls += self
						.record_mesh_draws(
							pipelines,
							camera_descriptor_set,
							objects,
							view,
							DrawTarget::LocalShadow(layer),
						)
						.draw_calls;
				}),
			);
		}
		if let Some(timer) = &self.timer {
			unsafe { timer.record_boundary(self.command_buffer) };
		}
		let reflected = camera.planar()
			.filter(|_| self.lighting.reflections.plane[2] > 0.0)
			.map(|target| {
				target.record(self.command_buffer, |descriptor| {
					self.record_mesh_draws(
						exposure.map_or(pipelines, |frame| frame.world_pipelines),
						descriptor,
						objects,
						view,
						DrawTarget::Reflection,
					)
				})
			});

		let range = vk::ImageSubresourceRange::default()
			.aspect_mask(vk::ImageAspectFlags::COLOR)
			.base_mip_level(0)
			.level_count(1)
			.base_array_layer(0)
			.layer_count(1);

		let to_color_attachment = vk::ImageMemoryBarrier::default()
			.src_access_mask(vk::AccessFlags::empty())
			.dst_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
			.old_layout(vk::ImageLayout::UNDEFINED)
			.new_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
			.src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
			.dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
			.image(image)
			.subresource_range(range);

		unsafe {
			self.device.cmd_pipeline_barrier(
				self.command_buffer,
				vk::PipelineStageFlags::TOP_OF_PIPE,
				vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
				vk::DependencyFlags::empty(),
				&[],
				&[],
				&[to_color_attachment],
			);
		}
		if let Some(exposure) = exposure {
			exposure.target.prepare_attachment(self.command_buffer);
		}

		let depth_range = vk::ImageSubresourceRange::default()
			.aspect_mask(vk::ImageAspectFlags::DEPTH)
			.base_mip_level(0)
			.level_count(1)
			.base_array_layer(0)
			.layer_count(1);

		let to_depth_attachment = vk::ImageMemoryBarrier::default()
			.src_access_mask(vk::AccessFlags::empty())
			.dst_access_mask(vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE)
			.old_layout(vk::ImageLayout::UNDEFINED)
			.new_layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL)
			.src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
			.dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
			.image(depth_image)
			.subresource_range(depth_range);

		unsafe {
			self.device.cmd_pipeline_barrier(
				self.command_buffer,
				vk::PipelineStageFlags::TOP_OF_PIPE,
				vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
					| vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
				vk::DependencyFlags::empty(),
				&[],
				&[],
				&[to_depth_attachment],
			);
		}

		let clear_value = vk::ClearValue {
			color: vk::ClearColorValue {
				float32: if view.shading.is_some() || view.editor.is_some() {
					[0.08, 0.095, 0.12, 1.0]
				} else {
					[0.04, 0.08, 0.16, 1.0]
				},
			},
		};

		let black = vk::ClearValue {
			color: vk::ClearColorValue {
				float32: [0.0, 0.0, 0.0, 1.0],
			},
		};
		let color_attachment = vk::RenderingAttachmentInfo::default()
			.image_view(exposure.map_or(image_view, |frame| frame.target.view()))
			.image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
			.load_op(vk::AttachmentLoadOp::CLEAR)
			.store_op(vk::AttachmentStoreOp::STORE)
			.clear_value(
				if region.extent == extent && view.shading != Some(EditorShadingMode::Overdraw) {
					clear_value
				} else {
					black
				},
			);

		let color_attachments = [color_attachment];

		let depth_clear_value = vk::ClearValue {
			depth_stencil: vk::ClearDepthStencilValue {
				depth: 1.0,
				stencil: 0,
			},
		};

		let depth_attachment = vk::RenderingAttachmentInfo::default()
			.image_view(depth_view)
			.image_layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL)
			.load_op(vk::AttachmentLoadOp::CLEAR)
			.store_op(if exposure.is_some() {
				vk::AttachmentStoreOp::STORE
			} else {
				vk::AttachmentStoreOp::DONT_CARE
			})
			.clear_value(depth_clear_value);

		let render_area = vk::Rect2D {
			offset: vk::Offset2D { x: 0, y: 0 },

			extent,
		};

		let rendering_info = vk::RenderingInfo::default()
			.render_area(render_area)
			.layer_count(1)
			.color_attachments(&color_attachments)
			.depth_attachment(&depth_attachment);

		unsafe {
			self.device
				.cmd_begin_rendering(self.command_buffer, &rendering_info);
			if region != render_area {
				let color = vk::ClearAttachment::default()
					.aspect_mask(vk::ImageAspectFlags::COLOR)
					.color_attachment(0)
					.clear_value(clear_value);
				let content = vk::ClearRect::default().rect(region).layer_count(1);
				self.device
					.cmd_clear_attachments(self.command_buffer, &[color], &[content]);
			}
		}

		let viewport = vk::Viewport {
			x: region.offset.x as f32,
			y: region.offset.y as f32,
			width: region.extent.width as f32,
			height: region.extent.height as f32,

			min_depth: 0.0,
			max_depth: 1.0,
		};

		let mut mesh_metrics;
		unsafe {
			self.device
				.cmd_set_viewport(self.command_buffer, 0, &[viewport]);

			self.device
				.cmd_set_scissor(self.command_buffer, 0, &[region]);

			if let Some(sky) = &view.sky {
				sky.pass.record(
					self.command_buffer,
					view.uniform,
					sky.gradient,
					sky.panorama,
				);
			}

			mesh_metrics = self.record_mesh_draws(
				exposure.map_or(pipelines, |frame| frame.world_pipelines),
				camera_descriptor_set,
				objects,
				view,
				match (atmosphere, exposure) {
					(Some(_), _) => DrawTarget::AtmosphereOpaque,
					(None, Some(_)) => DrawTarget::HdrWorld,
					(None, None) => DrawTarget::Color,
				},
			);

			if let Some(exposure) = exposure {
				self.device.cmd_end_rendering(self.command_buffer);
				if let Some(atmosphere) = atmosphere {
					let fog = atmosphere.target;
					fog.record_integrate(self.command_buffer, targets.depth_buffer, region.extent);
					fog.record_resolve(self.command_buffer, color_attachment, region);
					fog.resume_depth(self.command_buffer, depth_image);
					if objects
						.iter()
						.any(|object| object.visible() && atmosphere_effect(object))
					{
						let dependency = vk::MemoryBarrier::default()
							.src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
							.dst_access_mask(
								vk::AccessFlags::COLOR_ATTACHMENT_READ
									| vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
							);
						let color_output = vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT;
						self.device.cmd_pipeline_barrier(
							self.command_buffer,
							color_output,
							color_output,
							vk::DependencyFlags::BY_REGION,
							&[dependency],
							&[],
							&[],
						);
						let color = [color_attachment.load_op(vk::AttachmentLoadOp::LOAD)];
						let depth = depth_attachment.load_op(vk::AttachmentLoadOp::LOAD);
						let translucent = rendering_info
							.color_attachments(&color)
							.depth_attachment(&depth);
						self.device
							.cmd_begin_rendering(self.command_buffer, &translucent);
						let draws = self.record_mesh_draws(
							exposure.world_pipelines,
							camera_descriptor_set,
							objects,
							view,
							DrawTarget::AtmosphereEffects,
						);
						self.device.cmd_end_rendering(self.command_buffer);
						mesh_metrics.add_color_work(draws);
					}
					mesh_metrics.draw_calls += 1;
					mesh_metrics.triangles += 1;
					mesh_metrics.atmosphere_integration_dispatches = 1;
					mesh_metrics.atmosphere_ray_steps = atmosphere.profile.quality.steps();
					mesh_metrics.atmosphere_resolve_draw_calls = 1;
					let half = crate::vulkan::atmosphere::half_extent(region.extent);
					mesh_metrics.atmosphere_resolution = [half.width, half.height];
					mesh_metrics.atmosphere_allocation_bytes = fog.allocation_bytes();
				}
				exposure
					.target
					.prepare_sample(self.command_buffer, exposure.meter);
				let depth_tests = vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
					| vk::PipelineStageFlags::LATE_FRAGMENT_TESTS;
				let depth_dependency = vk::MemoryBarrier::default()
					.src_access_mask(vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE)
					.dst_access_mask(
						vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_READ
							| vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
					);
				self.device.cmd_pipeline_barrier(
					self.command_buffer,
					depth_tests,
					depth_tests,
					vk::DependencyFlags::BY_REGION,
					&[depth_dependency],
					&[],
					&[],
				);
				let display = [color_attachment.image_view(image_view).clear_value(black)];
				let depth = depth_attachment
					.load_op(vk::AttachmentLoadOp::LOAD)
					.store_op(vk::AttachmentStoreOp::DONT_CARE);
				let composite = rendering_info
					.color_attachments(&display)
					.depth_attachment(&depth);
				self.device
					.cmd_begin_rendering(self.command_buffer, &composite);
				exposure
					.target
					.record_present(self.command_buffer, exposure.present);
				let overlays = self.record_mesh_draws(
					pipelines,
					camera_descriptor_set,
					objects,
					view,
					DrawTarget::Overlay,
				);
				mesh_metrics.add_color_work(overlays);
				mesh_metrics.draw_calls += 1;
				mesh_metrics.triangles += 1;
				mesh_metrics.exposure_draw_calls = 1;
				mesh_metrics.exposure_meter_dispatches = u64::from(exposure.meter.is_some());
			}

			if let Some(editor) = &view.editor {
				editor.pass.record(&self.device, self.command_buffer);
			}
			self.device.cmd_end_rendering(self.command_buffer);
		}

		let to_present = vk::ImageMemoryBarrier::default()
			.src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
			.dst_access_mask(vk::AccessFlags::empty())
			.old_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
			.new_layout(vk::ImageLayout::PRESENT_SRC_KHR)
			.src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
			.dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
			.image(image)
			.subresource_range(range);

		unsafe {
			self.device.cmd_pipeline_barrier(
				self.command_buffer,
				vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
				vk::PipelineStageFlags::BOTTOM_OF_PIPE,
				vk::DependencyFlags::empty(),
				&[],
				&[],
				&[to_present],
			);
			if let Some(timer) = &self.timer {
				timer.record_end(self.command_buffer);
			}

			self.device.end_command_buffer(self.command_buffer)?;
		}

		mesh_metrics.directional_shadow_draw_calls =
			far_shadow_work.draw_calls + near_shadow_work.draw_calls;
		mesh_metrics.directional_shadow_triangles =
			far_shadow_work.triangles + near_shadow_work.triangles;
		mesh_metrics.near_directional_shadow_draw_calls = near_shadow_work.draw_calls;
		mesh_metrics.near_directional_shadow_allocation_bytes = camera
			.shadow_map()
			.map_or(0, |map| map.near_allocation_bytes());
		mesh_metrics.local_shadow_draw_calls = local_shadow_draw_calls;
		if let Some(draws) = reflected {
			mesh_metrics.planar_reflection_draw_calls = draws.draw_calls;
			mesh_metrics.add_color_work(draws);
		}
		mesh_metrics.planar_reflection_allocation_bytes =
			camera.planar().map_or(0, |target| target.allocation_bytes());
		Ok(mesh_metrics)
	}

	fn record_mesh_draws(
		&self,
		pipelines: &VulkanMaterialPipelines,
		camera_descriptor_set: vk::DescriptorSet,
		objects: &[RenderObject<'_>],
		view: &FrameView<'_>,
		target: DrawTarget,
	) -> DrawMetrics {
		let shadow = matches!(
			target,
			DrawTarget::DirectionalShadow | DrawTarget::NearDirectionalShadow | DrawTarget::LocalShadow(_)
		);
		let reflection = matches!(target, DrawTarget::Reflection);
		let wireframe = view.shading == Some(EditorShadingMode::Wireframe);
		let passes = if shadow {
			[Some(MeshPass::Shadow), None, None]
		} else if matches!(target, DrawTarget::Overlay | DrawTarget::AtmosphereEffects | DrawTarget::Reflection) {
			[Some(MeshPass::Surface), None, None]
		} else {
			[
				Some(MeshPass::Surface),
				wireframe.then_some(MeshPass::WireEdges),
				view.vertex_markers.then_some(MeshPass::VertexMarkers),
			]
		};
		let instances = self.instances.as_ref().expect("live frame storage");
		let mut metrics = DrawMetrics {
			instances: objects.iter().filter(|object| object.visible()).count() as u64,
			..DrawMetrics::default()
		};
		let viewport_width = view.region.extent.width.min(u16::MAX.into());
		let viewport_height = view.region.extent.height.min(u16::MAX.into());
		for pass in passes.into_iter().flatten() {
			let markers = pass == MeshPass::VertexMarkers;
			let batch_draws = (!markers)
				.then_some(instances.batches.as_slice())
				.into_iter()
				.flatten()
				.copied();
			let marker_draws = markers
				.then_some(objects)
				.into_iter()
				.flatten()
				.enumerate()
				.filter_map(|(object, item)| {
					item.shows_vertex_markers().then_some(DrawBatch {
						object,
						first_instance: 0,
						count: 1,
						instanced: false,
					})
				});
			let mut bound_pipeline = vk::Pipeline::null();
			let mut bound_material = vk::DescriptorSet::null();
			let mut bound_normal = vk::DescriptorSet::null();
			let mut front_face = None;
			let mut bound_mesh = None;
			let mut camera_bound = false;
			for batch in batch_draws.chain(marker_draws) {
				let object = &objects[batch.object];
				let mesh = object.mesh();
				let material = object.material();
				let object_flags = object.transform().flags[0];
				let overlay = object_flags & (2 | 8) != 0;
				let water_material = material.water_sort_center().is_some();
				let included_in_shadow = match target {
					DrawTarget::Color
					| DrawTarget::Reflection
					| DrawTarget::HdrWorld
					| DrawTarget::Overlay
					| DrawTarget::AtmosphereOpaque
					| DrawTarget::AtmosphereEffects => false,
					DrawTarget::DirectionalShadow => object.directional_shadow_mask() & 1 != 0,
					DrawTarget::NearDirectionalShadow => object.directional_shadow_mask() & 2 != 0,
					DrawTarget::LocalShadow(layer) => {
						object.local_shadow_faces() & (1 << layer) != 0
					}
				};
				if (shadow
					&& !casts_shadow(
						included_in_shadow && !object.transparent_surface(),
						object_flags,
						material.surface().wet_surface,
						water_material,
					)) || (!shadow && !reflection && !object.visible())
				{
					continue;
				}
				let omitted = match target {
					DrawTarget::Reflection => !object.reflection_visible() || overlay
						|| material.surface().wet_surface || atmosphere_effect(object),
					DrawTarget::HdrWorld => overlay,
					DrawTarget::Overlay => !overlay,
					DrawTarget::AtmosphereOpaque => overlay || atmosphere_effect(object),
					DrawTarget::AtmosphereEffects => !atmosphere_effect(object),
					_ => false,
				};
				if omitted {
					continue;
				}
				let edges = if wireframe && !overlay && object.uses_full_mesh() {
					mesh.editor_edges()
				} else {
					None
				};
				let mesh_pass = match pass {
					MeshPass::Surface
						if !overlay && view.shading == Some(EditorShadingMode::Overdraw) =>
					{
						if water_material || material.surface().wet_surface {
							continue;
						}
						MeshPass::Overdraw
					}
					MeshPass::Surface if water_material && !overlay => MeshPass::Water,
					MeshPass::Surface if object_flags & ModelPushConstants::PARTICLE_OPACITY != 0 => MeshPass::ParticleAlpha,
					MeshPass::Surface if wireframe && edges.is_some() => MeshPass::WireSurface,
					MeshPass::Surface if material.surface().wet_surface && !overlay => {
						MeshPass::WetSurface
					}
					MeshPass::Surface if object.transparent_surface() => {
						if material.pbr_binding().is_some() {
							MeshPass::TransparentPbr
						} else {
							MeshPass::Transparent
						}
					}
					MeshPass::Surface if material.pbr_binding().is_some() && !overlay => {
						MeshPass::PbrSurface
					}
					MeshPass::WireEdges if edges.is_none() => continue,
					MeshPass::VertexMarkers if overlay => continue,
					pass => pass,
				};
				let (index_buffer, first_index, index_count) = match mesh_pass {
					MeshPass::WireEdges => {
						let (buffer, count) = edges.expect("prepared edge buffer");
						(buffer, 0, count)
					}
					_ => {
						let range = object.index_range();
						(mesh.index_buffer(), range.start, range.end - range.start)
					}
				};
				let palette = if mesh_pass == MeshPass::Water {
					None
				} else {
					object
						.skin_palette()
						.and(self.palettes.as_ref())
						.and_then(|storage| storage.ranges[batch.object])
				};
				let pipeline = pipelines.for_mesh_pass(
					mesh_pass,
					palette.is_some(),
					material.double_sided(),
					overlay,
				);
				let pipeline_layout = pipeline.layout();
				let winding = front_winding(object.reflected() ^ reflection, overlay || markers);
				let normal_map = (view.normal_maps
					&& (mesh_pass.is_surface() || mesh_pass == MeshPass::WetSurface)
					&& !overlay && !wireframe
					&& view.shading != Some(EditorShadingMode::Unlit)
					&& object_flags & (1 | 4) == 0)
					.then(|| material.normal_map())
					.flatten();
				// Frame buffer bindings and the pipeline's common descriptor sizes are
				// fixed for the duration of command recording.
				unsafe {
					if bound_pipeline != pipeline.raw() {
						self.device.cmd_bind_pipeline(
							self.command_buffer,
							vk::PipelineBindPoint::GRAPHICS,
							pipeline.raw(),
						);
						bound_pipeline = pipeline.raw();
					}
					if front_face != Some(winding) {
						self.device.cmd_set_front_face(self.command_buffer, winding);
						front_face = Some(winding);
					}
					// All material pipeline variants have compatible set layouts.
					if !camera_bound {
						self.device.cmd_bind_descriptor_sets(
							self.command_buffer,
							vk::PipelineBindPoint::GRAPHICS,
							pipeline_layout,
							0,
							&[camera_descriptor_set],
							&[],
						);
						camera_bound = true;
					}

					/*
					 * Set 1 contains this object's material.
					 */
					let material_sets = [material.descriptor_set()];

					if bound_material != material_sets[0] {
						self.device.cmd_bind_descriptor_sets(
							self.command_buffer,
							vk::PipelineBindPoint::GRAPHICS,
							pipeline_layout,
							1,
							&material_sets,
							&[],
						);
						bound_material = material_sets[0];
					}

					let vertex_buffers = [mesh.vertex_buffer().raw(), instances.buffer.raw()];

					let vertex_offsets = [0, 0];

					let mesh_buffers = [mesh.vertex_buffer().raw(), index_buffer.raw()];
					if bound_mesh != Some(mesh_buffers) {
						let binding_count = if markers { 1 } else { vertex_buffers.len() };
						self.device.cmd_bind_vertex_buffers(
							self.command_buffer,
							0,
							&vertex_buffers[..binding_count],
							&vertex_offsets[..binding_count],
						);
						if !markers {
							self.device.cmd_bind_index_buffer(
								self.command_buffer,
								index_buffer.raw(),
								0,
								vk::IndexType::UINT32,
							);
						}
						bound_mesh = Some(mesh_buffers);
					}

					if palette.is_some() {
						self.device.cmd_bind_vertex_buffers(
							self.command_buffer,
							2,
							&[mesh.skin_buffer().expect("validated skin buffer").raw()],
							&[0],
						);
						self.device.cmd_bind_descriptor_sets(
							self.command_buffer,
							vk::PipelineBindPoint::GRAPHICS,
							pipeline_layout,
							2,
							&[self.palettes.as_ref().unwrap().set],
							&[],
						);
					}
					// A valid descriptor stays bound even when the normal branch is disabled.
					// In that case set 3 reuses the base-color set and is never sampled.
					let normal_set = if mesh_pass.is_pbr() {
						material.pbr_binding().expect("resolved PBR material").set()
					} else {
						normal_map.map_or(material_sets[0], |(set, _)| set)
					};
					if !matches!(mesh_pass, MeshPass::Shadow | MeshPass::Water)
						&& bound_normal != normal_set
					{
						self.device.cmd_bind_descriptor_sets(
							self.command_buffer,
							vk::PipelineBindPoint::GRAPHICS,
							pipeline_layout,
							3,
							&[normal_set],
							&[],
						);
						bound_normal = normal_set;
					}
					let mut push_constants = *object.transform();
					if let DrawTarget::LocalShadow(layer) = target {
						push_constants.flags[0] |= ModelPushConstants::LOCAL_SHADOW
							| (layer << ModelPushConstants::LOCAL_SHADOW_LAYER_SHIFT);
					}
					if matches!(target, DrawTarget::NearDirectionalShadow) {
						push_constants.flags[0] |= ModelPushConstants::NEAR_DIRECTIONAL_SHADOW;
					}
					if let Some((_, scale)) = normal_map {
						push_constants.flags[0] |= ModelPushConstants::NORMAL_MAP;
						push_constants.emissive_factor[3] = scale;
					}
					material.apply_surface_constants(&mut push_constants);
					if let Some((base, count)) = palette {
						skinning::apply_palette_range(&mut push_constants, base, count);
					}
					for (component, factor) in push_constants
						.base_color_factor
						.iter_mut()
						.zip(material.base_color_factor())
					{
						*component *= factor;
					}
					if batch.instanced {
						push_constants.flags[0] |= 16;
					}
					match mesh_pass {
						MeshPass::WetSurface => {
							push_constants.flags[0] |= ModelPushConstants::WET_SURFACE;
							if material.surface().wet_vertex_coverage {
								push_constants.flags[0] |= ModelPushConstants::WET_VERTEX_COVERAGE;
							}
						}
						MeshPass::Overdraw => push_constants.flags[0] |= 5 << 19,
						MeshPass::WireSurface => push_constants.flags[0] |= WIREFRAME_SURFACE_COLOR,
						MeshPass::WireEdges => push_constants.flags[0] |= WIREFRAME_EDGE_COLOR,
						MeshPass::VertexMarkers => {
							push_constants.flags[0] |= VERTEX_MARKER_COLOR;
							push_constants.flags[3] = viewport_width | (viewport_height << 16);
							// Markers instance the mesh vertices. Their unused emissive lane
							// carries the object's displacement instead of an instance stream.
							push_constants.emissive_factor[0] = object.surface_controls().displacement;
						}
						MeshPass::Surface
						| MeshPass::PbrSurface
						| MeshPass::Transparent
						| MeshPass::TransparentPbr
						| MeshPass::Shadow
						| MeshPass::ParticleAlpha
						| MeshPass::Water => {}
					}

					if !overlay && mesh_pass.is_surface() {
						if view.shading == Some(EditorShadingMode::Unlit) {
							push_constants.flags[0] |= 1;
						}
						// Bits 19..21 select an editor diagnostic. Bits 22..29 hold its
						// parameter, leaving skinning and alpha cutoff inputs untouched.
						let (mode, parameter) = match view.shading {
							Some(EditorShadingMode::Normals) => (1, 0),
							Some(EditorShadingMode::Slope(degrees)) => (2, u32::from(degrees)),
							Some(EditorShadingMode::Lighting) => (3, 0),
							Some(EditorShadingMode::Complexity) => {
								(4, (index_count / 3).max(1).ilog2())
							}
							_ => (0, 0),
						};
						push_constants.flags[0] |= mode << 19 | parameter << 22;
					}

					self.device.cmd_push_constants(
						self.command_buffer,
						pipeline_layout,
						vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
						ModelPushConstants::OFFSET,
						push_constants.as_bytes(),
					);

					if markers {
						let vertex_count = mesh.editor_vertex_count();
						self.device
							.cmd_draw(self.command_buffer, 6, vertex_count, 0, 0);
						metrics.triangles += 2 * u64::from(vertex_count);
					} else {
						self.device.cmd_draw_indexed(
							self.command_buffer,
							index_count,
							batch.count,
							first_index,
							0,
							batch.first_instance,
						);
						if mesh_pass != MeshPass::WireEdges {
							metrics.triangles +=
								u64::from(index_count / 3) * u64::from(batch.count);
						}
					}
				}
				metrics.draw_calls += 1;
				metrics.water_draw_calls += u64::from(mesh_pass == MeshPass::Water);
				metrics.pbr_draw_calls += u64::from(mesh_pass.is_pbr());
				metrics.instanced_draw_calls += u64::from(batch.count > 1);
				metrics.skinned_draw_calls += u64::from(palette.is_some());
			}
		}
		metrics
	}
}

fn casts_shadow(in_light_volume: bool, object_flags: u32, wet_film: bool, water: bool) -> bool {
	in_light_volume
		&& object_flags & (1 | 2 | 4 | 8 | ModelPushConstants::ATMOSPHERE_TRANSLUCENT) == 0
		&& !wet_film
		&& !water
}

fn atmosphere_effect(object: &RenderObject<'_>) -> bool {
	let flags = object.transform().flags[0];
	flags & (2 | 8) == 0
		&& (flags & ModelPushConstants::ATMOSPHERE_TRANSLUCENT != 0
			|| object.material().water_sort_center().is_some()
			|| object.transparent_surface())
}

fn front_winding(reflected: bool, screen_space: bool) -> vk::FrontFace {
	// Both world and shadow projections already flip Y for Vulkan. Mirroring
	// reverses the mesh winding. UI and marker quads use their own clip-space order.
	if screen_space || reflected {
		vk::FrontFace::CLOCKWISE
	} else {
		vk::FrontFace::COUNTER_CLOCKWISE
	}
}

#[cfg(test)]
mod saturation;

#[cfg(test)]
mod surfaces;

#[cfg(test)]
mod reflections;

#[cfg(test)]
mod effects;

#[cfg(test)]
mod tests {
	use super::*;
	use crate::vulkan::CameraUniform;
	use glam::{Mat4, Vec3};

	#[test]
	#[ignore = "requires a Vulkan 1.3 GPU and validation-layer SDK"]
	fn local_shadow_passes_record_on_device_without_a_surface() {
		use crate::vulkan::{
			Light, LightingUniform, MaterialSurface, Vertex, VulkanDevice, VulkanInstance,
			VulkanMaterial, VulkanMaterialLayout, VulkanMesh, VulkanTexture,
			local_shadow_map::LocalShadowMap,
		};
		use ash::ext::debug_utils;
		use std::{
			ffi::CStr,
			sync::{
				Arc,
				atomic::{AtomicUsize, Ordering},
			},
		};

		static ERRORS: AtomicUsize = AtomicUsize::new(0);
		unsafe extern "system" fn report(
			_: vk::DebugUtilsMessageSeverityFlagsEXT,
			_: vk::DebugUtilsMessageTypeFlagsEXT,
			data: *const vk::DebugUtilsMessengerCallbackDataEXT<'_>,
			_: *mut std::ffi::c_void,
		) -> vk::Bool32 {
			if let Some(data) = unsafe { data.as_ref() } {
				eprintln!("{:?}", unsafe { CStr::from_ptr(data.p_message) });
				ERRORS.fetch_add(1, Ordering::Relaxed);
			}
			vk::FALSE
		}
		let instance = VulkanInstance::new().unwrap();
		let raw_instance = instance.raw();
		let debug = debug_utils::Instance::new(instance.entry(), raw_instance);
		let error_report = unsafe {
			debug.create_debug_utils_messenger(
				&vk::DebugUtilsMessengerCreateInfoEXT::default()
					.message_severity(vk::DebugUtilsMessageSeverityFlagsEXT::ERROR)
					.message_type(vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION)
					.pfn_user_callback(Some(report)),
				None,
			)
		}
		.unwrap();
		{
			let device = VulkanDevice::rendering_for_test(raw_instance).unwrap();
			let raw = device.raw();
			let mut camera = VulkanCamera::new(raw_instance, &device).unwrap();
			let material_layout = Arc::new(VulkanMaterialLayout::new(raw).unwrap());
			let pipelines = VulkanMaterialPipelines::new(
				raw,
				vk::Format::B8G8R8A8_SRGB,
				vk::Format::D32_SFLOAT,
				camera.descriptor_set_layout(),
				material_layout.raw(),
			)
			.unwrap();
			let mut frame = VulkanFrame::with_image_count(&device, 1).unwrap();
			let vertices = [
				Vertex::new([-0.5, -0.5, -3.0], [0.0, 0.0]),
				Vertex::new([0.0, 0.5, -3.0], [0.5, 1.0]),
				Vertex::new([0.5, -0.5, -3.0], [1.0, 0.0]),
			];
			let mesh = VulkanMesh::new(raw_instance, &device, &vertices, &[0, 1, 2]).unwrap();
			let texture = Arc::new(
				VulkanTexture::from_rgba8(
					raw_instance,
					&device,
					material_layout,
					2,
					1,
					&[255, 255, 255, 255, 255, 255, 255, 0],
				)
				.unwrap(),
			);
			let material =
				VulkanMaterial::new(texture, true, [1.0; 4]).with_surface(MaterialSurface {
					alpha_cutoff: Some(0.5),
					..Default::default()
				});
			let uniform = CameraUniform::from_view_projection(Mat4::IDENTITY);
			let view = FrameView {
				uniform: &uniform,
				region: vk::Rect2D::default(),
				editor: None,
				sky: None,
				shading: None,
				vertex_markers: false,
				normal_maps: true,
				local_shadow: None,
				exposure: None,
				atmosphere: None,
				atmosphere_transparent: false,
			};
			for (light, expected_layers) in [
				(
					Light::Point {
						position: [0.0; 3],
						color: [1.0; 3],
						intensity: 1.0,
						range: 12.0,
					},
					6,
				),
				(
					Light::Spot {
						position: [0.0; 3],
						color: [1.0; 3],
						intensity: 1.0,
						range: 12.0,
						direction: [0.0, 0.0, -1.0],
						inner_half_angle: 0.3,
						outer_half_angle: 0.45,
					},
					1,
				),
			] {
				let shadow = LightingUniform::prepare_local_shadow(&[light], Some(0))
					.unwrap()
					.unwrap();
				assert_eq!(shadow.layer_count(), expected_layers);
				camera.replace_local_shadow(
					LocalShadowMap::new(raw_instance, &device, expected_layers).unwrap(),
				);
				camera.update_local_shadow(&shadow.uniform()).unwrap();
				let mask = 1 << (expected_layers - 1);
				let objects = [
					RenderObject::new(&mesh, &material, ModelPushConstants::identity())
						.with_surface_controls(crate::vulkan::SurfaceControls {
							dissolve: 0.5,
							displacement: 0.25,
							..Default::default()
						})
						.with_pass_visibility(false, false)
						.with_local_shadow_visibility(mask),
				];
				frame
					.prepare_instances(&device, &objects, &uniform)
					.unwrap();
				let mut layer_count = 0;
				let mut draw_count = 0;
				let mut directional_count = 0;
				crate::vulkan::upload::submit(&device, (), |_, _, command| {
					// The test submits through the regular renderer's command
					// owner to keep uploads and resource lifetimes identical.
					let previous = frame.command_buffer;
					frame.command_buffer = command;
					camera.shadow_map().unwrap().record(
						command,
						Some(|| {
							directional_count = frame
								.record_mesh_draws(
									&pipelines,
									camera.descriptor_set(),
									&objects,
									&view,
									DrawTarget::DirectionalShadow,
								)
								.draw_calls;
						}),
					);
					camera.local_shadow_map().unwrap().record(
						command,
						Some(|layer| {
							layer_count += 1;
							draw_count += frame
								.record_mesh_draws(
									&pipelines,
									camera.descriptor_set(),
									&objects,
									&view,
									DrawTarget::LocalShadow(layer),
								)
								.draw_calls;
						}),
					);
					frame.command_buffer = previous;
				})
				.unwrap();
				assert_eq!(layer_count, expected_layers);
				assert_eq!(
					draw_count, 1,
					"only the selected view submits the masked caster"
				);
				assert_eq!(
					directional_count, 0,
					"local-only casters do not leak into directional draws"
				);
			}
		}
		unsafe { debug.destroy_debug_utils_messenger(error_report, None) };
		assert_eq!(ERRORS.load(Ordering::Relaxed), 0);
	}

	#[test]
	fn transparent_water_never_submits_shadow_geometry() {
		assert!(casts_shadow(true, 0, false, false));
		assert!(!casts_shadow(true, 0, false, true));
		assert!(!casts_shadow(true, 0, true, false));
		assert!(!casts_shadow(false, 0, false, false));
		assert!(!casts_shadow(true, 2, false, false));
		assert_eq!(DrawMetrics::default().water_draw_calls, 0);
	}
	#[test]
	fn projected_outward_triangle_faces_the_camera_even_when_mirrored() {
		let eye = [0., 0., 3.];
		let target = [0.; 3];
		let up = Vec3::Y.to_array();
		for camera in [
			CameraUniform::perspective(eye, target, up, 1., 1., 0.1, 10.),
			CameraUniform::orthographic(eye, target, up, 4., 1., 0.1, 10.),
		] {
			let projection = Mat4::from_cols_array(&camera.view_projection);
			for scale in [1., -1.] {
				let model = Mat4::from_scale(Vec3::new(scale, 1., 1.));
				let [a, b, c] = [Vec3::ZERO, Vec3::X, Vec3::Y]
					.map(|p| (projection * model).project_point3(p).truncate());
				// With a positive-height viewport the framebuffer Y axis points down.
				let ccw = (b - a).perp_dot(c - a) < 0.;
				let winding = front_winding(model.determinant() < 0., false);
				assert_eq!(ccw, winding == vk::FrontFace::COUNTER_CLOCKWISE);
			}
		}
		assert_eq!(front_winding(false, true), vk::FrontFace::CLOCKWISE);
	}
}
