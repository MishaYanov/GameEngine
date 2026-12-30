//! Compare actual world and shadow coverage, then exercise source-over and HDR emission.

use std::sync::Arc;

use super::*;
use crate::vulkan::{
	CameraUniform, ExposureSettings, Light, LightingUniform, MaterialSurface, PbrMaterialInput,
	PostProcessSettings, SurfaceControls, TextureColorSpace, Vertex, VulkanMaterial,
	VulkanMaterialLayout, VulkanMesh, VulkanPbrBinding, VulkanTexture,
	exposure::{
		ExposureTarget, HDR_COLOR,
		tests::{CONTENT, DISPLAY, EXTENT, Readback, begin_color, with_validation},
	},
	mesh::SkinInfluence,
	pbr_material::PbrMaterialLayout,
	upload,
};

fn pixel(pixels: &[u8], x: usize, y: usize) -> [u8; 3] {
	let start = (y * EXTENT.width as usize + x) * 4;
	pixels[start..start + 3].try_into().unwrap()
}

#[test]
#[ignore = "requires a Vulkan 1.3 GPU and validation-layer SDK"]
fn surface_controls_match_shadow_coverage_blend_in_depth_order_and_feed_bloom() {
	with_validation(|instance, device| {
		let camera = VulkanCamera::new(instance, device).unwrap();
		let uniform = CameraUniform::from_view_projection(glam::Mat4::IDENTITY);
		camera.update(&uniform).unwrap();
		let layout = Arc::new(VulkanMaterialLayout::new(device.raw()).unwrap());
		let pbr_layout = Arc::new(PbrMaterialLayout::new(device.raw()).unwrap());
		let mut pipelines = VulkanMaterialPipelines::new(
			device.raw(), HDR_COLOR, vk::Format::UNDEFINED, camera.descriptor_set_layout(), layout.raw(),
		).unwrap();
		pipelines.prepare_pbr(
			device.raw(), camera.descriptor_set_layout(), layout.raw(), pbr_layout.raw(),
		).unwrap();
		let base = Arc::new(VulkanTexture::from_rgba8(
			instance, device, layout.clone(), 1, 1, &[255, 0, 0, 255],
		).unwrap());
		let normal = Arc::new(VulkanTexture::from_rgba8_with_color_space(
			instance, device, layout.clone(), 1, 1, &[255, 128, 128, 255], TextureColorSpace::Linear,
		).unwrap());
		let material = VulkanMaterial::new(base.clone(), true, [1.0; 4]);
		let mapped = material.clone().with_normal_map(normal, 1.0);
		let masked = material.clone().with_surface(MaterialSurface {
			alpha_cutoff: Some(0.5),
			..Default::default()
		});
		let emissive = material.clone().with_surface(MaterialSurface {
			emissive_factor: [0.5; 3],
			..Default::default()
		});
		let pbr = material.clone().with_pbr_binding(VulkanPbrBinding::new(
			instance, device, pbr_layout.clone(), &base, None,
			PbrMaterialInput {
				metallic_factor: 0.0,
				emissive_factor: [0.5; 3],
				..Default::default()
			},
		).unwrap());
		// Put each camera sample at the center of a dissolve cell. The directional
		// shadow filter's footprint then lies wholly inside that same cell.
		let vertex = |x: f32, y: f32| {
			let uv = [(0.5 + (x + 1.0) * 14.0) / 128.0, (0.5 + (y + 1.0) * 12.0) / 128.0];
			Vertex::new([x, y, 0.0], uv)
				.with_normal([0.0, 0.0, 1.0])
				.with_normal_map([1.0, 0.0, 0.0, 1.0], uv)
		};
		let vertices = [vertex(-1., -1.), vertex(1., -1.), vertex(-1., 1.), vertex(1., 1.)];
		let mesh = VulkanMesh::new(instance, device, &vertices, &[0, 2, 1, 1, 2, 3]).unwrap();
		let influence = SkinInfluence { joints: [0; 4], weights: [1.0, 0.0, 0.0, 0.0] };
		let skinned = VulkanMesh::new_skinned(
			instance, device, &vertices, &[0, 2, 1, 1, 2, 3], &[influence; 4],
		).unwrap();
		let upward = vertices.map(|vertex| vertex.with_normal([0.0, 1.0, 0.0]));
		let slope_mesh = VulkanMesh::new(instance, device, &upward, &[0, 2, 1, 1, 2, 3]).unwrap();
		let target = ExposureTarget::new(
			instance, device, EXTENT, DISPLAY, vk::Format::UNDEFINED, false,
		).unwrap();
		let output = Readback::new(device);
		let view = FrameView {
			uniform: &uniform,
			region: CONTENT,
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
		let mut frame = VulkanFrame::with_image_count(device, 1).unwrap();
		let cascades = std::cell::Cell::new(false);
		let created = || crate::metrics::snapshot(device.raw()).map(|m| m.totals.created_resources);
		let mut warm_sort = None;
		let mut draw = |objects: &[RenderObject<'_>], lighting: &LightingUniform, profile| {
			let before = created();
			pipelines.prepare_translucency(
				device.raw(), camera.descriptor_set_layout(), layout.raw(), Some(pbr_layout.raw()), objects,
			).unwrap();
			frame.prepare_instances(device, objects, &uniform).unwrap();
			if objects.iter().any(|object| object.skin_palette().is_some()) {
				frame.palettes.get_or_insert_with(|| skinning::PaletteStorage::new(device).unwrap())
					.prepare(objects).unwrap();
			}
			let instances = frame.instances.as_ref().unwrap();
			if !instances.transparent_order.is_empty() {
				let sort_storage = instances.transparent_order.as_ptr();
				if let Some(previous) = warm_sort {
					assert_eq!(sort_storage, previous);
					assert_eq!(before, created());
				}
				warm_sort = Some(sort_storage);
			}
			camera.update_lighting(lighting).unwrap();
			let shadow = camera.shadow_map().unwrap();
			let projection = if cascades.get() {
				shadow.cascaded_uniform(&uniform, lighting, None)
			} else {
				shadow.uniform(&uniform, lighting, None)
			};
			camera.update_shadow(&projection.unwrap_or_default()).unwrap();
			let mut shadow_draws = 0;
			let mut near_draws = 0;
			upload::submit(device, (), |_, raw, command| {
				let previous = std::mem::replace(&mut frame.command_buffer, command);
				shadow.record_cascades(command, vk::PipelineStageFlags::FRAGMENT_SHADER, projection.is_some().then_some(|| {
					shadow_draws = frame.record_mesh_draws(
						&pipelines, camera.descriptor_set(), objects, &view, DrawTarget::DirectionalShadow,
					).draw_calls;
				}), projection.and_then(|uniform| uniform.near_view_projection()).is_some().then_some(|| {
					near_draws = frame.record_mesh_draws(
						&pipelines, camera.descriptor_set(), objects, &view, DrawTarget::NearDirectionalShadow,
					).draw_calls;
				}));
				camera.local_shadow_map().unwrap().record(command, None::<fn(u32)>);
				target.prepare_attachment(command);
				begin_color(raw, command, target.view(), [0.0, 0.0, 0.0, 1.0]);
				unsafe {
					raw.cmd_set_scissor(command, 0, &[CONTENT]);
					raw.cmd_set_viewport(command, 0, &[vk::Viewport {
						x: CONTENT.offset.x as f32, y: CONTENT.offset.y as f32,
						width: CONTENT.extent.width as f32, height: CONTENT.extent.height as f32,
						min_depth: 0.0, max_depth: 1.0,
					}]);
				}
				frame.record_mesh_draws(
					&pipelines, camera.descriptor_set(), objects, &view, DrawTarget::HdrWorld,
				);
				frame.command_buffer = previous;
				unsafe { raw.cmd_end_rendering(command) };
				let (meter, present) = target.inputs(
					ExposureSettings::Manual { compensation_ev: 0.0 }, CONTENT, 0.0, false,
				).unwrap();
				target.prepare_sample(command, meter);
				output.record(command, &target, present.with_post_process(profile));
			}).unwrap();
			(output.pixels(), shadow_draws + near_draws)
		};
		let neutral = PostProcessSettings::default();
		let full = |z| ModelPushConstants::from_3d([0.0, 0.0, z], [0.0; 3], [1.0; 3]);
		let mut ambient = LightingUniform::from_lights(&[]).unwrap();
		ambient.set_ambient([1.0; 3]).unwrap();
		let mut directional = LightingUniform::from_lights(&[Light::Directional {
			direction: [0.0, 0.0, -1.0], color: [1.0; 3], intensity: 1.0,
		}]).unwrap();
		directional.set_ambient([0.0; 3]).unwrap();
		for (dissolve, alpha) in [(0.0, 1.0), (0.5, 1.0), (1.0, 1.0), (0.0, 0.25)] {
			let caster = || RenderObject::new(&mesh, &masked, full(0.75))
				.with_tint([1.0, 1.0, 1.0, alpha])
				.with_surface_controls(SurfaceControls { dissolve, ..Default::default() });
			let (direct, _) = draw(&[caster()], &ambient, neutral);
			let (receiver, count) = draw(&[
				caster().with_pass_visibility(false, true),
				RenderObject::new(&mesh, &material, full(0.25)).with_pass_visibility(true, false),
			], &directional, neutral);
			assert_eq!(count, 1);
			let mut visible = 0;
			for y in 2..7 {
				for x in 3..10 {
					let solid = pixel(&direct, x, y)[0] > 100;
					let shaded = pixel(&receiver, x, y)[0] < 100;
					assert_eq!(solid, shaded, "coverage ({x}, {y}), dissolve {dissolve}");
					visible += usize::from(solid);
				}
			}
			if alpha < 0.5 || dissolve == 1.0 {
				assert_eq!(visible, 0);
			} else if dissolve == 0.0 {
				assert_eq!(visible, 35);
			} else {
				assert!((1..35).contains(&visible));
			}
		}
		// At world X=4/7 and Z=0.75 the wave moves a small quad up by two samples.
		// Reaching X through a skin joint must produce the same camera and shadow coverage.
		let joint = glam::Mat4::from_translation(glam::Vec3::X * (32.0 / 7.0));
		let palette = [joint.to_cols_array()];
		for (geometry, skin, x) in [
			(&mesh, None, 4.0 / 7.0),
			(&skinned, Some(palette.as_slice()), 0.0),
		] {
			for (displacement, row) in [(0.0, 2), (1.7, 4)] {
				let caster = || {
					let transform = ModelPushConstants::from_3d(
						[x, -0.5, 0.75], [0.0; 3], [0.125, 0.125, 1.0],
					);
					let object = RenderObject::new(geometry, &material, transform)
						.with_surface_controls(SurfaceControls { displacement, ..Default::default() });
					match skin {
						Some(joints) => object.with_skin_palette(joints),
						None => object,
					}
				};
				let (direct, _) = draw(&[caster()], &ambient, neutral);
				let (receiver, count) = draw(&[
					caster().with_pass_visibility(false, true),
					RenderObject::new(&mesh, &material, full(0.25)).with_pass_visibility(true, false),
				], &directional, neutral);
				assert_eq!(count, 1);
				for y in 2..7 {
					assert_eq!(pixel(&direct, 8, y)[0] > 100, y == row);
					assert_eq!(pixel(&receiver, 8, y)[0] < 100, y == row);
				}
			}
		}
		// The analytic inverse transpose tilts a +Y normal toward -X, and
		// the tangent-space +X sample should follow the slope toward +Y.
		for (source, direction) in [(&material, [1., 0., 0.]), (&mapped, [0., -1., 0.])] {
			let mut light = LightingUniform::from_lights(&[Light::Directional {
				direction, color: [1.0; 3], intensity: 1.0,
			}]).unwrap();
			light.set_ambient([0.0; 3]).unwrap();
			for displacement in [0.0, 1.7] {
				let transform = ModelPushConstants::from_3d(
					[0.0, 1.0 / 6.0, 0.5], [0.0; 3], [0.125, 0.125, 1.0],
				);
				let object = RenderObject::new(&slope_mesh, source, transform)
					.with_pass_visibility(true, false)
					.with_surface_controls(SurfaceControls { displacement, ..Default::default() });
				let (pixels, _) = draw(&[object], &light, neutral);
				assert_eq!(pixel(&pixels, 6, 4)[0] > 100, displacement > 0.0);
			}
		}
		for strength in [0.0, 1.0] {
			let object = RenderObject::new(&mesh, &mapped, full(0.5))
				.with_pass_visibility(true, false)
				.with_surface_controls(SurfaceControls { normal_strength: strength, ..Default::default() });
			let (pixels, _) = draw(&[object], &directional, neutral);
			assert_eq!(pixel(&pixels, 6, 4)[0] > 100, strength == 0.0);
		}
		// Each pixel spans four texels and lands at a texel center. The base
		// alternates opposing normals. Their reduced levels use the +Z fallback.
		let stripes = [255, 128, 128, 255, 0, 127, 127, 255].repeat(128 * 128 / 2);
		let reduced = [64, 32, 16, 8, 4, 2, 1]
			.map(|side| [128, 128, 255, 255].repeat(side * side));
		let levels: Vec<_> = std::iter::once(stripes.as_slice())
			.chain(reduced.iter().map(Vec::as_slice))
			.collect();
		let linear = VulkanTexture::from_rgba8_with_color_space(
			instance, device, layout.clone(), 128, 128, &stripes, TextureColorSpace::Linear,
		).unwrap();
		let trilinear = VulkanTexture::from_rgba8_mips(
			instance, device, layout.clone(), crate::Rgba8MipUpload {
				width: 128, height: 128, levels: &levels, color_space: TextureColorSpace::Linear,
			},
		).unwrap();
		for (texture, lit) in [(linear, false), (trilinear, true)] {
			let mapped = material.clone().with_normal_map(Arc::new(texture), 1.0);
			let identity = [glam::Mat4::IDENTITY.to_cols_array()];
			for object in [
				RenderObject::new(&mesh, &mapped, full(0.5)),
				RenderObject::new(&skinned, &mapped, full(0.5)).with_skin_palette(&identity),
			] {
				let object = object.with_pass_visibility(true, false);
				let (pixels, _) = draw(&[object], &directional, neutral);
				assert_eq!(pixel(&pixels, 6, 4)[0] > 100, lit);
			}
		}
		let dark = LightingUniform::from_lights(&[]).unwrap();
		for source in [&emissive, &pbr] {
			let point = ModelPushConstants::from_3d(
				[0.0, 1.0 / 6.0, 0.5], [0.0; 3], [1.0 / 7.0, 1.0 / 6.0, 1.0],
			);
			let bloom = PostProcessSettings { bloom_intensity: 1.0, ..neutral };
			for intensity in [0.0, 16.0] {
				let object = RenderObject::new(&mesh, source, point)
					.with_surface_controls(SurfaceControls { emission_intensity: intensity, ..Default::default() });
				let (pixels, _) = draw(&[object], &dark, bloom);
				assert_eq!(pixel(&pixels, 5, 4)[1] > 0, intensity > 0.0);
			}
		}
		// Near green and far red must give the same image in either submission order.
		// The sampled base texture is red. A green contribution requires the RGB override.
		let blended = SurfaceControls {
			texture_contribution: 0.0, transparency: 0.5, emission_intensity: 0.0,
			..Default::default()
		};
		let mut warm = None;
		for reverse in [false, true, false] {
			let mut layers = [
				RenderObject::new(&mesh, &material, full(0.25)).with_tint([0., 1., 0., 1.])
					.with_surface_controls(blended),
				RenderObject::new(&mesh, &pbr, full(0.75)).with_tint([1., 0., 0., 1.]).unlit()
					.with_surface_controls(blended),
			];
			if reverse { layers.reverse(); }
			let (pixels, count) = draw(&layers, &directional, neutral);
			assert_eq!(count, 0);
			let rgb = pixel(&pixels, 6, 4);
			assert!(rgb[1] > rgb[0] && rgb[0] > rgb[2], "{rgb:?}");
			assert_eq!(rgb, *warm.get_or_insert(rgb));
		}
		// An exclusively near caster exercises the additional descriptor, pass and
		// the independent mask for both static and skinned alpha-tested geometry.
		if camera.shadow_map().unwrap().near_allocation_bytes() > 0 {
			cascades.set(true);
			for geometry in [&mesh, &skinned] {
				for dissolve in [0.0, 1.0] {
					let identity = [glam::Mat4::IDENTITY.to_cols_array()];
					let caster = RenderObject::new(geometry, &masked, full(0.75))
						.with_pass_visibility(false, false)
						.with_directional_shadow_visibility(0b10)
						.with_surface_controls(SurfaceControls { dissolve, ..Default::default() });
					let caster = if std::ptr::eq(geometry, &skinned) { caster.with_skin_palette(&identity) } else { caster };
					let (pixels, count) = draw(&[caster,
						RenderObject::new(&mesh, &material, full(0.25)).with_pass_visibility(true, false),
					], &directional, neutral);
					assert_eq!(count, 1);
					assert_eq!(pixel(&pixels, 6, 4)[0] < 100, dissolve == 0.0);
				}
			}
		}
	});
}
