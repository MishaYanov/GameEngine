//! Native scene-color checks for sky, box probes and a moving off-camera object.

use std::sync::Arc;

use super::*;
use crate::vulkan::{
	CameraUniform, ExposureSettings, LightingUniform, ReflectionProbe, SkyGradient, SurfaceControls,
	Vertex, VulkanDepthBuffer, VulkanMaterial, VulkanMaterialLayout, VulkanMesh, VulkanTexture,
	exposure::{
		ExposureTarget, HDR_COLOR,
		tests::{CONTENT, DISPLAY, EXTENT, Readback, begin_color, with_validation},
	},
	reflection::PlanarTarget,
	upload,
};

fn rgb(pixels: &[u8], x: usize) -> [u8; 3] {
	let start = (4 * EXTENT.width as usize + x) * 4;
	pixels[start..start + 3].try_into().unwrap()
}

#[test]
#[ignore = "requires a Vulkan 1.3 GPU and validation-layer SDK"]
fn reflections_resolve_sky_box_probe_and_clipped_moving_geometry() {
	with_validation(|instance, device| {
		let mut camera = VulkanCamera::new(instance, device).unwrap();
		let uniform = CameraUniform::orthographic(
			[0., 3., 0.], [0.; 3], [0., 0., -1.], 2., 1., 0.1, 10.,
		);
		camera.update(&uniform).unwrap();
		let layout = Arc::new(VulkanMaterialLayout::new(device.raw()).unwrap());
		let texture = |rgba| Arc::new(VulkanTexture::from_rgba8(
			instance, device, layout.clone(), 1, 1, rgba,
		).unwrap());
		let sky = texture(&[0, 0, 255, 255]);
		let local = texture(&[0, 255, 0, 255]);
		let material = VulkanMaterial::new(texture(&[255; 4]), true, [1.; 4]);
		let pipelines = |depth| VulkanMaterialPipelines::new_hdr_world(
			device.raw(), HDR_COLOR, depth, camera.descriptor_set_layout(), layout.raw(),
		).unwrap();
		let main = pipelines(vk::Format::UNDEFINED);
		let reflected = pipelines(VulkanDepthBuffer::FORMAT);
		let vertex = |x, z| Vertex::new([x, 0., z], [0., 0.]).with_normal([0., 1., 0.]);
		let vertices = [vertex(-1., -1.), vertex(1., -1.), vertex(-1., 1.), vertex(1., 1.)];
		let mesh = VulkanMesh::new(instance, device, &vertices, &[0, 2, 1, 1, 2, 3]).unwrap();
		let target = ExposureTarget::new(
			instance, device, EXTENT, DISPLAY, vk::Format::UNDEFINED, false,
		).unwrap();
		let output = Readback::new(device);
		let view = FrameView {
			uniform: &uniform, region: CONTENT, editor: None, sky: None, shading: None,
			vertex_markers: false, normal_maps: true, local_shadow: None, exposure: None,
			atmosphere: None, atmosphere_transparent: false,
		};
		let mut frame = VulkanFrame::with_image_count(device, 1).unwrap();
		let created = || crate::metrics::snapshot(device.raw()).map(|m| m.totals.created_resources);
		let mut draw = |camera: &VulkanCamera, lighting: LightingUniform, objects: &[RenderObject<'_>]| {
			let before = created();
			frame.prepare_instances(device, objects, &uniform).unwrap();
			camera.update_lighting(&lighting).unwrap();
			if let Some(capture) = camera.planar() {
				capture.prepare(camera, &uniform, lighting).unwrap();
			}
			assert_eq!(created(), before);
			upload::submit(device, (), |_, raw, command| {
				let previous = std::mem::replace(&mut frame.command_buffer, command);
				camera.shadow_map().unwrap().record(command, None::<fn()>);
				camera.local_shadow_map().unwrap().record(command, None::<fn(u32)>);
				if let Some(capture) = camera.planar() {
					let work = capture.record(command, |descriptor| {
						frame.record_mesh_draws(&reflected, descriptor, objects, &view, DrawTarget::Reflection)
					});
					assert_eq!(work.draw_calls, 2, "only moving and clipped objects enter the mirror");
				}
				target.prepare_attachment(command);
				begin_color(raw, command, target.view(), [0., 0., 0., 1.]);
				unsafe {
					raw.cmd_set_scissor(command, 0, &[CONTENT]);
					raw.cmd_set_viewport(command, 0, &[vk::Viewport {
						x: CONTENT.offset.x as f32, y: CONTENT.offset.y as f32,
						width: CONTENT.extent.width as f32, height: CONTENT.extent.height as f32,
						min_depth: 0., max_depth: 1.,
					}]);
				}
				let work = frame.record_mesh_draws(
					&main, camera.descriptor_set(), objects, &view, DrawTarget::HdrWorld,
				);
				assert_eq!(work.draw_calls, 1);
				frame.command_buffer = previous;
				unsafe { raw.cmd_end_rendering(command) };
				let (meter, present) = target.inputs(
					ExposureSettings::Manual { compensation_ev: 0. }, CONTENT, 0., false,
				).unwrap();
				target.prepare_sample(command, meter);
				output.record(command, &target, present);
			}).unwrap();
			output.pixels()
		};
		let mut lights = LightingUniform::from_lights(&[]).unwrap();
		lights.set_ambient([0.; 3]).unwrap();
		lights.set_fog_camera(&uniform);
		lights.set_surface_sky(Some(SkyGradient {
			horizon: [0., 0., 1.], zenith: [0., 0., 1.], exposure_ev: 0., yaw_degrees: 0.,
		}));
		let floor = |reflection, planar_reflection| {
			RenderObject::new(&mesh, &material, ModelPushConstants::identity())
				.with_reflection_visibility(false)
				.with_surface_controls(SurfaceControls { reflection, planar_reflection, ..Default::default() })
		};
		lights.set_reflections(None, false, false, None, CONTENT);
		let neutral = draw(&camera, lights, &[floor(0., 0.)]);
		assert_eq!(rgb(&neutral, 6), [0; 3]);
		let gradient = draw(&camera, lights, &[floor(1., 0.)]);
		assert!(rgb(&gradient, 6)[2] > 20);
		let probe = ReflectionProbe { center: [0.; 3], half_extents: [0.3, 1., 1.], intensity: 1.0 };
		camera.replace_environment(Some(&sky));
		camera.replace_probe_panorama(Some(&local));
		lights.set_reflections(Some(probe), true, true, None, CONTENT);
		let captured = draw(&camera, lights, &[floor(1., 0.)]);
		assert!(rgb(&captured, 6)[1] > 20 && rgb(&captured, 6)[2] == 0);
		assert!(rgb(&captured, 4)[2] > 20 && rgb(&captured, 4)[1] == 0);
		camera.replace_probe_panorama(None);
		lights.set_reflections(Some(probe), true, false, None, CONTENT);
		let sky_probe = draw(&camera, lights, &[floor(1., 0.)]);
		assert!(rgb(&sky_probe, 6)[2] > 20 && rgb(&sky_probe, 6)[1] == 0);
		camera.replace_environment(None);
		let mirror = PlanarTarget::new(
			instance, device, camera.descriptor_set_layout(), CONTENT.extent, HDR_COLOR,
		).unwrap();
		assert!(mirror.allocation_bytes() < 16 * 1024 * 1024);
		camera.replace_planar(Some(mirror));
		lights.set_reflections(None, false, false, Some(0.), CONTENT);
		let shape = |x, y, tint| RenderObject::new(
			&mesh, &material, ModelPushConstants::from_3d([x, y, 0.], [0.; 3], [0.23, 1., 1.]),
		).with_tint(tint).unlit().with_pass_visibility(false, false);
		for (x, red, blue) in [(-4. / 7., 4, 8), (4. / 7., 8, 4), (-4. / 7., 4, 8)] {
			let objects = [
				floor(0., 1.),
				shape(x, 1., [1., 0., 0., 1.]),
				shape(x, -1., [0., 1., 0., 1.]),
				shape(x, 0.25, [0., 1., 0., 1.]).with_reflection_visibility(false),
				shape(x, 0.5, [0., 1., 0., 1.]).with_surface_controls(SurfaceControls {
					transparency: 0.1, ..Default::default()
				}),
			];
			let pixels = draw(&camera, lights, &objects);
			let [r, g, b] = rgb(&pixels, red);
			assert!(r > 150 && g < 3 && b < 3, "moving object {r} {g} {b}");
			assert!(rgb(&pixels, blue)[2] > 100);
		}
		camera.replace_planar(None);
		lights.set_reflections(None, false, false, None, CONTENT);
		assert_eq!(draw(&camera, lights, &[floor(0., 0.)]), neutral);
	});
}
