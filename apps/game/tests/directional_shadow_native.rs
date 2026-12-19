//! Synthetic directional-shadow workload for matched native Release captures.
#![cfg(windows)]

use glam::{Mat4, Vec3};
use renderer::{
	DrawStatus, WindowRenderer,
	vulkan::{
		CameraUniform, Light, MaterialSurface, ModelPushConstants, RenderObject, Vertex,
		VulkanMaterial, mesh::SkinInfluence,
	},
};
use serde_json::json;
use std::{sync::Arc, time::Instant};
use winit::{
	application::ApplicationHandler,
	dpi::PhysicalSize,
	event::WindowEvent,
	event_loop::{ActiveEventLoop, EventLoop},
	platform::windows::EventLoopBuilderExtWindows,
	window::{Window, WindowId},
};

const EXTENT: [u32; 2] = [1920, 1080];
const WARM: usize = 20;
const MEASURED: usize = 120;

fn summary(mut samples: Vec<f64>) -> serde_json::Value {
	if samples.is_empty() {
		return serde_json::Value::Null;
	}
	samples.sort_by(f64::total_cmp);
	let percentile = |fraction: f64| samples[(samples.len() as f64 * fraction).ceil() as usize - 1];
	json!({"count":samples.len(), "p50_ms":percentile(0.5), "p95_ms":percentile(0.95), "max_ms":samples.last()})
}

fn phase_summary(
	presentation: Option<engine_logger::metrics::PresentationMetrics>,
) -> serde_json::Value {
	let Some(presentation) = presentation else {
		return serde_json::Value::Null;
	};
	let mut fence = Vec::new();
	let mut acquisition = Vec::new();
	let mut recording = Vec::new();
	let mut shadow_setup = Vec::new();
	let mut color_post = Vec::new();
	for detail in presentation
		.samples
		.iter()
		.rev()
		.take(MEASURED)
		.filter_map(|sample| sample.detail.as_deref())
	{
		if let Some(us) = detail.cpu.frame_fence_wait_us {
			fence.push(us as f64 / 1000.0);
		}
		if let Some(us) = detail.cpu.acquire_image_us {
			acquisition.push(us as f64 / 1000.0);
		}
		if let Some(us) = detail.cpu.record_commands_us {
			recording.push(us as f64 / 1000.0);
		}
		if let Some(gpu) = detail.gpu
			&& let Some(prefix) = gpu.shadow_and_setup_ms
		{
			shadow_setup.push(prefix);
			color_post.push((gpu.total_ms - prefix).max(0.0));
		}
	}
	json!({"cpu_frame_fence_wait":summary(fence),"cpu_image_acquisition":summary(acquisition),
		"cpu_command_recording":summary(recording),"gpu_shadow_and_setup":summary(shadow_setup),"gpu_color_and_post":summary(color_post)})
}

fn panel(position: [f32; 3], rotation: [f32; 3], scale: [f32; 3]) -> ModelPushConstants {
	ModelPushConstants::from_3d(position, rotation, scale)
}

#[derive(Default)]
struct Probe {
	completed: bool,
}

impl ApplicationHandler for Probe {
	fn resumed(&mut self, events: &ActiveEventLoop) {
		let window = Arc::new(
			events
				.create_window(
					Window::default_attributes()
						.with_visible(false)
						.with_decorations(false)
						.with_inner_size(PhysicalSize::new(EXTENT[0], EXTENT[1])),
				)
				.unwrap(),
		);
		let mut renderer = WindowRenderer::new(window.clone(), EXTENT[0], EXTENT[1]).unwrap();
		let device = renderer.physical_device_info();
		let vertices = [
			Vertex::new([-0.5, -0.5, 0.0], [0.0, 1.0]).with_normal([0.0, 0.0, 1.0]),
			Vertex::new([0.5, -0.5, 0.0], [1.0, 1.0]).with_normal([0.0, 0.0, 1.0]),
			Vertex::new([0.5, 0.5, 0.0], [1.0, 0.0]).with_normal([0.0, 0.0, 1.0]),
			Vertex::new([-0.5, 0.5, 0.0], [0.0, 0.0]).with_normal([0.0, 0.0, 1.0]),
		];
		let indices = [0, 1, 2, 0, 2, 3];
		let quad = renderer.upload_mesh(&vertices, &indices).unwrap();
		let influences = [SkinInfluence {
			joints: [0; 4],
			weights: [1.0, 0.0, 0.0, 0.0],
		}; 4];
		let skinned = renderer
			.upload_skinned_mesh(&vertices, &indices, &influences)
			.unwrap();
		let white = Arc::new(renderer.upload_rgba8(1, 1, &[255; 4]).unwrap());
		let neutral = VulkanMaterial::new(white.clone(), true, [0.65, 0.65, 0.65, 1.0]);
		let wet =
			VulkanMaterial::new(white, true, [0.6, 0.6, 0.6, 1.0]).with_surface(MaterialSurface {
				wet_surface: true,
				..Default::default()
			});
		let foliage_pixels: Vec<_> = (0..64)
			.flat_map(|i| {
				let alpha = if (i / 8 + i % 8) % 3 == 0 { 0 } else { 255 };
				[85, 140, 75, alpha]
			})
			.collect();
		let foliage = VulkanMaterial::new(
			Arc::new(renderer.upload_rgba8(8, 8, &foliage_pixels).unwrap()),
			true,
			[1.0; 4],
		)
		.with_surface(MaterialSurface {
			alpha_cutoff: Some(0.5),
			..Default::default()
		});
		let sun = Light::Directional {
			direction: [0.55, -1.0, -0.45],
			color: [1.0; 3],
			intensity: 1.0,
		};
		renderer.set_lights(&[sun]).unwrap();
		renderer.set_ambient([0.09; 3]).unwrap();
		renderer.set_surface_weather(0.0, 0.5);
		let horizontal = [-std::f32::consts::FRAC_PI_2, 0.0, 0.0];
		let mut objects = vec![
			RenderObject::new(
				&quad,
				&neutral,
				panel([0.0, 0.0, -7.0], horizontal, [22.0, 38.0, 1.0]),
			),
			RenderObject::new(
				&quad,
				&neutral,
				panel([-3.0, 0.7, -3.0], [-1.28, 0.0, 0.15], [5.0, 5.0, 1.0]),
			),
			RenderObject::new(
				&quad,
				&wet,
				panel([2.0, 0.02, 0.5], horizontal, [2.0, 2.0, 1.0]),
			),
		];
		for i in 0..32 {
			let x = -3.2 + i as f32 * 0.20;
			objects.push(RenderObject::new(
				&quad,
				&neutral,
				panel([x, 0.9, 1.4], [0.0, 0.2, 0.0], [0.06, 1.8, 1.0]),
			));
		}
		objects.push(RenderObject::new(
			&quad,
			&neutral,
			panel([0.0, 1.6, 1.4], [0.0, 0.2, 0.0], [6.4, 0.09, 1.0]),
		));
		for i in 0..8 {
			objects.push(RenderObject::new(
				&quad,
				&foliage,
				panel(
					[3.0, 1.3, -0.4 - i as f32 * 1.2],
					[0.0, i as f32 * 0.5, 0.0],
					[1.5, 2.6, 1.0],
				),
			));
		}
		for i in 0..8 {
			objects.push(RenderObject::new(
				&quad,
				&neutral,
				panel([-3.0 + i as f32, 1.0, -16.0], [0.0; 3], [0.2, 2.0, 1.0]),
			));
		}
		let mut reports = Vec::new();
		for moving in [false, true] {
			let mut wall = Vec::new();
			let mut gpu = Vec::new();
			let mut allocation = None;
			for frame in 0..WARM + MEASURED {
				let time = if moving {
					(frame as f32 / 60.0).clamp(0.0, 2.5)
				} else {
					0.0
				};
				let start = Instant::now();
				let _profile = renderer::profile_frame(None);
				assert_eq!(renderer.prepare().unwrap(), Some(EXTENT));
				let camera = CameraUniform::perspective(
					[0.25 * time, 5.0, 7.0 - 0.3 * time],
					[0.4 * time, 0.0, -3.0],
					[0.0, 1.0, 0.0],
					0.9,
					16.0 / 9.0,
					0.1,
					200.0,
				);
				let palette = [
					Mat4::from_translation(Vec3::new(0.4 * time.sin(), 0.0, 0.0)).to_cols_array(),
				];
				let mut current: Vec<_> = objects
					.iter()
					.map(|object| {
						RenderObject::new(object.mesh(), object.material(), *object.transform())
					})
					.collect();
				current.push(
					RenderObject::new(
						&skinned,
						&neutral,
						panel([-1.5, 1.5, -0.6], [0.0, 0.5, 0.2 * time], [0.4, 2.3, 1.0]),
					)
					.with_skin_palette(&palette),
				);
				assert_eq!(
					renderer.draw(&camera, &current).unwrap(),
					DrawStatus::Rendered
				);
				if frame == WARM - 1 {
					allocation = renderer
						.resource_metrics()
						.map(|m| m.totals.created_resources);
				}
				if frame >= WARM {
					wall.push(start.elapsed().as_secs_f64() * 1000.0);
					if let Some(ms) = renderer.last_metrics().gpu_time_ms {
						gpu.push(ms);
					}
				}
			}
			renderer.wait_idle().unwrap();
			let snapshot = renderer.resource_metrics().unwrap();
			let phases = phase_summary(snapshot.presentation);
			let metrics = snapshot.totals;
			assert_eq!(
				allocation,
				Some(metrics.created_resources),
				"steady frame allocation growth"
			);
			let draws = renderer.last_metrics();
			assert!(draws.directional_shadow_draw_calls > 0);
			assert!(draws.skinned_draw_calls > 0);
			reports.push(json!({"moving":moving, "frame_wall":summary(wall), "gpu_prior_frame":summary(gpu),
				"color_draws":draws.draw_calls,"color_triangles":draws.triangles,"directional_draws":draws.directional_shadow_draw_calls,
				"directional_triangles":draws.directional_shadow_triangles,"near_directional_draws":draws.near_directional_shadow_draw_calls,
				"near_map_allocation_bytes":draws.near_directional_shadow_allocation_bytes,
				"tracked_gpu_bytes":metrics.allocation_bytes,"live_resources":metrics.live_resources,"phases":phases}));
		}
		// Exercise a changed render list, disabled directional map and resize.
		renderer.set_lights(&[]).unwrap();
		let changed = [objects.remove(0)];
		let smaller = PhysicalSize::new(960, 540);
		let _ = window.request_inner_size(smaller);
		renderer.resize(smaller.width, smaller.height);
		let [width, height] = renderer.prepare().unwrap().unwrap();
		let camera = CameraUniform::perspective(
			[0.0, 5.0, 7.0],
			[0.0, 0.0, -3.0],
			[0.0, 1.0, 0.0],
			0.9,
			width as f32 / height as f32,
			0.1,
			200.0,
		);
		assert_eq!(
			renderer.draw(&camera, &changed).unwrap(),
			DrawStatus::Rendered
		);
		assert_eq!(renderer.last_metrics().directional_shadow_draw_calls, 0);
		renderer.set_lights(&[sun]).unwrap();
		assert_eq!(
			renderer.draw(&camera, &changed).unwrap(),
			DrawStatus::Rendered
		);
		assert!(renderer.last_metrics().directional_shadow_draw_calls > 0);
		renderer.wait_idle().unwrap();
		let before_release = renderer.resource_metrics().unwrap().totals.allocation_bytes;
		drop(changed);
		drop(objects);
		drop(foliage);
		drop(wet);
		drop(neutral);
		drop(skinned);
		drop(quad);
		let after_release = renderer.resource_metrics().unwrap().totals.allocation_bytes;
		assert!(
			after_release < before_release,
			"scene resources should be released"
		);
		println!(
			"SHADOW_REPORT {}",
			json!({"device":device.name,"driver_version":device.driver_version,"extent":EXTENT,"debug_assertions":cfg!(debug_assertions),"arms":reports,"resized_extent":[width,height],"released_scene_bytes":before_release-after_release})
		);
		self.completed = true;
		events.exit();
	}

	fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}

#[test]
#[ignore = "requires native Windows Vulkan; use Release for timing"]
fn directional_shadow_fixture() {
	let mut config = engine_logger::Config::new("directional-shadow-fixture");
	config.console = false;
	let _logging = engine_logger::init(config).unwrap();
	let mut probe = Probe::default();
	EventLoop::builder()
		.with_any_thread(true)
		.build()
		.unwrap()
		.run_app(&mut probe)
		.unwrap();
	assert!(probe.completed);
}
