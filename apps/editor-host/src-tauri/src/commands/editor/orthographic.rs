//! Small orthographic inspection views share the native Scene's picking geometry.
//! Rasterize outside the workspace lock and never change the editable camera.
use super::{trusted_window, workspace, EditorState, State, WebviewWindow};
use crate::viewport_tools::{pick_nearest, PickTarget, Ray};
use base64::{engine::general_purpose::STANDARD, Engine};
use glam::{Vec2, Vec3};
use image::{codecs::png::PngEncoder, ExtendedColorType, ImageEncoder};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Axis {
	Top,
	Front,
	Right,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
pub struct Framing {
	center: [f32; 2],
	span: f32,
}

#[derive(Deserialize)]
pub struct ProjectionRequest {
	generation: u64,
	revision: u64,
	axis: Axis,
	width: u32,
	height: u32,
	frame: Option<Framing>,
	fit_selection: bool,
	#[serde(default)]
	cutaway: bool,
	pick: Option<[f32; 2]>,
}

#[derive(Serialize)]
pub struct ProjectionResult {
	frame: Framing,
	image: Option<String>,
	selected: Option<String>,
	bounds_only: usize,
	limited: bool,
}

struct View {
	axis: Axis,
	size: Vec2,
	center: Vec2,
	scale: f32,
}

struct Raster {
	clip: f32,
	width: usize,
	height: usize,
	depth: Vec<f32>,
	rgb: Vec<u8>,
}

impl Axis {
	// X points right, Y down in image space, Z towards the observer.
	fn project(self, p: Vec3) -> Vec3 {
		match self {
			Self::Top => Vec3::new(p.x, p.z, p.y),
			Self::Front => Vec3::new(p.x, -p.y, p.z),
			Self::Right => Vec3::new(-p.z, -p.y, p.x),
		}
	}
	fn world(self, p: Vec3) -> Vec3 {
		match self {
			Self::Top => Vec3::new(p.x, p.z, p.y),
			Self::Front => Vec3::new(p.x, -p.y, p.z),
			Self::Right => Vec3::new(p.z, -p.y, -p.x),
		}
	}
	fn bounds(self, target: &PickTarget) -> (Vec3, Vec3) {
		let a = self.project(Vec3::from_array(target.bounds.min()));
		let b = self.project(Vec3::from_array(target.bounds.max()));
		(a.min(b), a.max(b))
	}
}

impl View {
	fn screen(&self, p: Vec3) -> Vec3 {
		((p.truncate() - self.center) * self.scale + self.size * 0.5).extend(p.z)
	}
}

impl Raster {
	fn new(width: usize, height: usize) -> Self {
		Self {
			clip: f32::INFINITY,
			width,
			height,
			depth: vec![f32::NEG_INFINITY; width * height],
			rgb: [34, 39, 46].repeat(width * height),
		}
	}
	fn pixel(&mut self, x: usize, y: usize, z: f32, color: [u8; 3]) {
		let index = y * self.width + x;
		if z <= self.clip && z > self.depth[index] {
			self.depth[index] = z;
			self.rgb[index * 3..index * 3 + 3].copy_from_slice(&color);
		}
	}
	// Darken the far side of depth breaks so adjacent walls read at small pane sizes.
	fn accent_edges(&mut self, scale: f32) {
		for y in 1..self.height - 1 {
			for x in 1..self.width - 1 {
				let i = y * self.width + x;
				let depth = self.depth[i];
				if !depth.is_finite() {
					continue;
				}
				let edge = [i - 1, i + 1, i - self.width, i + self.width]
					.into_iter()
					.any(|j| (self.depth[j] - depth) * scale > 3.);
				if edge {
					for channel in &mut self.rgb[3 * i..3 * i + 3] {
						*channel = (*channel as f32 * 0.62) as u8;
					}
				}
			}
		}
	}
	fn outline(&mut self, a: Vec3, b: Vec3, color: [u8; 3]) {
		let (left, right, top, bottom) = (a.x.floor(), b.x.floor(), a.y.floor(), b.y.floor());
		for x in left as usize..=(right as usize).min(self.width - 1) {
			for y in [top, bottom] {
				if y >= 0.0 && y < self.height as f32 {
					self.pixel(x, y as usize, b.z, color);
				}
			}
		}
		for y in top as usize..=(bottom as usize).min(self.height - 1) {
			for x in [left, right] {
				if x >= 0.0 && x < self.width as f32 {
					self.pixel(x as usize, y, b.z, color);
				}
			}
		}
	}
	fn triangle(&mut self, [a, b, c]: [Vec3; 3], selected: bool, budget: &mut usize) -> bool {
		let min = a.min(b).min(c);
		let max = a.max(b).max(c);
		if max.x < 0.0 || max.y < 0.0 || min.x >= self.width as f32 || min.y >= self.height as f32 {
			return true;
		}
		let u = b - a;
		let v = c - a;
		let cross = u.cross(v);
		if cross.z.abs() < 1e-6 {
			return true;
		}
		let normal = cross.normalize() * cross.z.signum();
		let shade = 0.50 + 0.49 * normal.dot(Vec3::new(-0.45, -0.63, 0.63));
		let tint = if selected {
			[115., 250., 207.]
		} else {
			[167., 190., 211.]
		};
		let color = tint.map(|value| (value * shade) as u8);
		let x0 = min.x as usize;
		let y0 = min.y as usize;
		let x1 = (max.x.ceil() as usize).min(self.width);
		let y1 = (max.y.ceil() as usize).min(self.height);
		let cost = (x1 - x0) * (y1 - y0);
		if cost > *budget {
			return false;
		}
		*budget -= cost;
		let inv = 1. / cross.z;
		for y in y0..y1 {
			let dy = y as f32 + 0.5 - a.y;
			for x in x0..x1 {
				let dx = x as f32 + 0.5 - a.x;
				let s = (dx * v.y - dy * v.x) * inv;
				let t = (dy * u.x - dx * u.y) * inv;
				if s >= 0. && t >= 0. && s + t <= 1. {
					self.pixel(x, y, a.z + s * u.z + t * v.z, color);
				}
			}
		}
		true
	}
}

fn render(
	request: ProjectionRequest,
	targets: &[PickTarget],
	selected: &HashSet<String>,
) -> Result<ProjectionResult, String> {
	let ProjectionRequest {
		axis,
		width,
		height,
		frame,
		fit_selection,
		cutaway,
		pick,
		..
	} = request;
	if !(32..=900).contains(&width) || !(32..=900).contains(&height) {
		return Err("Invalid inspection view size".into());
	}
	let size = Vec2::new(width as f32, height as f32);
	let has_selection = targets.iter().any(|t| selected.contains(&t.key));
	let fit = fit_selection && has_selection;
	let mut selection_front = f32::NEG_INFINITY;
	let (mut min, mut max) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
	let mut near = f32::NEG_INFINITY;
	let mut far = f32::INFINITY;
	for target in targets {
		let (a, b) = axis.bounds(target);
		near = near.max(b.z);
		if selected.contains(&target.key) {
			selection_front = selection_front.max(b.z);
		}
		far = far.min(a.z);
		if !fit || selected.contains(&target.key) {
			min = min.min(a);
			max = max.max(b);
		}
	}
	if targets.is_empty() {
		min = Vec3::splat(-5.);
		max = Vec3::splat(5.);
		near = 5.;
		far = -5.;
	}
	let extent = max - min;
	let frame = frame.unwrap_or(Framing {
		center: ((min + max) * 0.5).truncate().to_array(),
		span: (extent.x.max(extent.y * size.x / size.y) * 1.12).max(0.5),
	});
	let center = Vec2::from_array(frame.center);
	if !center.is_finite() || !(0.001..=1e8).contains(&frame.span) {
		return Err("Invalid inspection framing".into());
	}
	let view = View {
		axis,
		size,
		center,
		scale: size.x / frame.span,
	};
	// Start picking at exactly the same plane as the rasterizer. Large terrain
	// meshes can straddle it, so clip individual fragments rather than objects.
	let clip = if cutaway && has_selection {
		selection_front + 0.05
	} else {
		near + 1.
	};
	if let Some(point) = pick {
		let p = Vec2::from_array(point);
		if !p.is_finite() || p.min_element() < 0. || p.max_element() > 1. {
			return Err("Invalid pick".into());
		}
		let origin = axis.world((center + (p - Vec2::splat(0.5)) * size / view.scale).extend(clip));
		let ray = Ray {
			origin,
			direction: axis.world(-Vec3::Z),
			max_distance: near - far + 2.,
		};
		return Ok(ProjectionResult {
			frame,
			image: None,
			selected: pick_nearest(ray, targets).map(str::to_owned),
			bounds_only: 0,
			limited: false,
		});
	}
	let mut raster = Raster::new(width as usize, height as usize);
	raster.clip = clip;
	let mut bounds_only = 0;
	let mut pixels = 120_000_000usize;
	let mut triangles = 12_000_000usize;
	let mut limited = false;
	// Prioritize the selection when a very large scene reaches the inspection budget.
	let mut ordered: Vec<_> = targets.iter().collect();
	ordered.sort_by_key(|t| !selected.contains(&t.key));
	for target in ordered {
		let (a, b) = axis.bounds(target);
		let (a, b) = (view.screen(a), view.screen(b));
		if a.z > clip || b.x < 0. || b.y < 0. || a.x >= size.x || a.y >= size.y {
			continue;
		}
		let active = selected.contains(&target.key);
		if !active && (b.x - a.x).max(b.y - a.y) < 1. {
			continue;
		}
		let mut fallback = true;
		if !limited {
			if let Some(faces) = target.projected_triangles() {
				for face in faces {
					if triangles == 0
						|| !raster.triangle(
							face.map(|p| view.screen(view.axis.project(p))),
							active,
							&mut pixels,
						) {
						limited = true;
						fallback = true;
						break;
					}
					triangles -= 1;
					fallback = false;
				}
			}
		}
		if fallback {
			bounds_only += 1;
			raster.outline(
				a,
				b.min(Vec3::new(f32::INFINITY, f32::INFINITY, clip)),
				if active {
					[110, 244, 201]
				} else {
					[116, 107, 87]
				},
			);
		}
	}
	raster.accent_edges(view.scale);
	let mut png = Vec::new();
	PngEncoder::new(&mut png)
		.write_image(&raster.rgb, width, height, ExtendedColorType::Rgb8)
		.map_err(|e| e.to_string())?;
	Ok(ProjectionResult {
		frame,
		image: Some(format!("data:image/png;base64,{}", STANDARD.encode(png))),
		selected: None,
		bounds_only,
		limited,
	})
}

#[tauri::command]
pub async fn editor_orthographic_view(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	request: ProjectionRequest,
) -> Result<ProjectionResult, String> {
	trusted_window(&window)?;
	let generation = request.generation;
	let revision = request.revision;
	let (targets, selected) = workspace(state, false, None, move |w| {
		let session = w.backend.session();
		if w.generation != generation || session.revision() != revision {
			return Err("Scene changed. Refresh the view.".into());
		}
		let keys = session
			.selection()
			.iter()
			.map(|k| k.as_str().to_owned())
			.collect();
		Ok((w.diagnostic_targets()?, keys))
	})
	.await?;
	tauri::async_runtime::spawn_blocking(move || render(request, &targets, &selected))
		.await
		.map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn projection_and_pick_axes_are_inverses() {
		let point = Vec3::new(3., -7., 11.);
		for axis in [Axis::Top, Axis::Front, Axis::Right] {
			assert_eq!(axis.world(axis.project(point)), point);
		}
	}
	#[test]
	fn cutaway_preserves_the_visible_part_of_a_crossing_triangle() {
		let mut image = Raster::new(32, 32);
		image.clip = 0.;
		let face = [
			Vec3::new(0., 0., -1.),
			Vec3::new(32., 0., 1.),
			Vec3::new(0., 32., -1.),
		];
		let mut budget = 4096;
		assert!(image.triangle(face, false, &mut budget));
		assert!(image.depth[32 + 4].is_finite());
		assert_eq!(image.depth[32 + 20], f32::NEG_INFINITY);
	}
	#[test]
	fn closer_geometry_wins_in_both_winding_orders() {
		let mut image = Raster::new(32, 32);
		let mut budget = 4096;
		for (z, selected) in [(2., true), (1., false)] {
			let mut face = [
				Vec3::new(1., 1., z),
				Vec3::new(1., 25., z),
				Vec3::new(25., 1., z),
			];
			if selected {
				face.reverse();
			}
			assert!(image.triangle(face, selected, &mut budget));
		}
		let color = &image.rgb[3 * 66..3 * 66 + 3];
		assert!(color[1] > color[2]);
	}
}
