//! Orthographic contact-sheet previews. Keep a bounded sample of triangles and
//! reduced base-color maps so a multi-model Prop never retains all source images.
use glam::{Mat4, Vec2, Vec3, Vec4};
use image::{imageops, ImageBuffer, Rgba, RgbaImage};
use runtime::assets::gltf_loader::ImportedPrimitive;

pub(super) type Instance = (Mat4, Option<[f32; 4]>);
const THUMBNAIL_SIZE: u32 = 160;
const DETAIL_SIZE: u32 = 384;
const MAX_TRIANGLES: usize = 160_000;
const MAX_MATERIALS: usize = 96;
const MAX_PIXELS: usize = 24_000_000;

pub(super) struct Studio {
	size: u32,
	rotation: Mat4,
	triangles: Vec<Triangle>,
	materials: Vec<Swatch>,
}
struct Triangle {
	points: [Vec3; 3],
	uv: [Vec2; 3],
	tint: Vec4,
	material: usize,
}
struct Swatch {
	image: Option<RgbaImage>,
	factor: Vec4,
	cutoff: f32,
}
impl Swatch {
	fn sample(&self, uv: Vec2, tint: Vec4, light: f32) -> Option<Rgba<u8>> {
		let mut color = self.factor * tint;
		if let Some(image) = &self.image {
			let coord = |u: f32, n: u32| ((u.rem_euclid(1.) * n as f32) as u32).min(n - 1);
			let pixel = image.get_pixel(coord(uv.x, image.width()), coord(uv.y, image.height()));
			let [r, g, b, a] = pixel.0.map(|x| x as f32 / 255.);
			color *= Vec4::new(r * r, g * g, b * b, a);
		}
		if color.w < self.cutoff.max(0.02) {
			return None;
		}
		let rgb = (color.truncate() * light).sqrt() * 255.;
		Some(Rgba([rgb.x as u8, rgb.y as u8, rgb.z as u8, 255]))
	}
	fn sphere(&self, tint: Vec4, size: u32, rotation: Mat4) -> RgbaImage {
		let mut result = RgbaImage::new(size, size);
		for (x, y, pixel) in result.enumerate_pixels_mut() {
			let p = (Vec2::new(x as f32, y as f32) + 0.5 - Vec2::splat(size as f32 * 0.5))
				/ (size as f32 * 0.42);
			if p.length_squared() > 1. {
				continue;
			}
			let n = p.extend((1. - p.length_squared()).sqrt());
			let local = rotation
				.transpose()
				.transform_vector3(Vec3::new(n.x, -n.y, n.z));
			let uv = Vec2::new(
				0.5 + local.x.atan2(local.z) / std::f32::consts::TAU,
				0.5 - local.y.clamp(-1., 1.).asin() / std::f32::consts::PI,
			);
			if let Some(c) = self.sample(uv, tint, light(n)) {
				*pixel = c
			}
		}
		result
	}
}

fn light(normal: Vec3) -> f32 {
	0.38 + 0.82 * normal.dot(Vec3::new(-0.42, -0.64, 0.64)).max(0.)
}

impl Studio {
	/// Only the selected-asset preview requests an orbit. Grid tiles keep their smaller budget.
	pub(super) fn new(orbit: Option<[i16; 2]>) -> Self {
		let size = if orbit.is_some() {
			DETAIL_SIZE
		} else {
			THUMBNAIL_SIZE
		};
		let [yaw, pitch] = orbit
			.unwrap_or_default()
			.map(|degrees| f32::from(degrees).to_radians());
		Self {
			size,
			rotation: Mat4::from_rotation_x(pitch) * Mat4::from_rotation_y(yaw),
			triangles: Vec::new(),
			materials: Vec::new(),
		}
	}

	pub(super) fn full(&self) -> bool {
		self.materials.len() >= MAX_MATERIALS || self.triangles.len() >= MAX_TRIANGLES
	}

	pub(super) fn add(&mut self, parts: Vec<ImportedPrimitive>, instances: &[Instance]) {
		let view =
			glam::camera::rh::view::look_at_mat4(Vec3::new(1., 0.74, 1.42), Vec3::ZERO, Vec3::Y);
		for part in parts {
			if self.full() {
				break;
			}
			let material = self.materials.len();
			let image = part.material.base_color_image.as_ref().and_then(|src| {
				let img: ImageBuffer<Rgba<u8>, _> =
					ImageBuffer::from_raw(src.width(), src.height(), src.pixels())?;
				let ratio =
					(self.size.max(256) as f32 / src.width().max(src.height()) as f32).min(1.);
				Some(imageops::thumbnail(
					&img,
					(src.width() as f32 * ratio).max(1.) as u32,
					(src.height() as f32 * ratio).max(1.) as u32,
				))
			});
			self.materials.push(Swatch {
				image,
				factor: Vec4::from_array(part.material.base_color_factor),
				cutoff: part.surface.alpha_cutoff.unwrap_or(0.),
			});
			let vertices = part.mesh.vertices();
			let step = (part.mesh.indices().len() / 3)
				.saturating_mul(instances.len())
				.div_ceil(MAX_TRIANGLES - self.triangles.len())
				.max(1);
			for &(world, tint) in instances {
				let matrix =
					Mat4::from_scale(Vec3::new(1., -1., 1.)) * self.rotation * view * world;
				for tri in part.mesh.indices().chunks_exact(3).step_by(step) {
					if self.triangles.len() >= MAX_TRIANGLES {
						return;
					}
					let v = [tri[0], tri[1], tri[2]].map(|i| &vertices[i as usize]);
					let points = v.map(|p| matrix.transform_point3(Vec3::from_array(p.position)));
					if points.iter().any(|p| !p.is_finite()) {
						continue;
					}
					self.triangles.push(Triangle {
						points,
						uv: v.map(|p| Vec2::from_array(p.uv)),
						tint: Vec4::from_array(tint.unwrap_or([1.; 4])),
						material,
					});
				}
			}
		}
	}
	pub(super) fn finish(self, material: bool) -> Option<RgbaImage> {
		let size = self.size;
		let first = self.triangles.first()?;
		if material {
			return Some(self.materials[first.material].sphere(first.tint, size, self.rotation));
		}
		let mut min = Vec2::splat(f32::INFINITY);
		let mut max = -min;
		for p in self.triangles.iter().flat_map(|t| t.points) {
			min = min.min(p.truncate());
			max = max.max(p.truncate());
		}
		let scale = 0.88 * size as f32 / (max - min).max_element().max(f32::EPSILON);
		let mut image = RgbaImage::new(size, size);
		let mut depth = vec![f32::NEG_INFINITY; (size * size) as usize];
		let mut budget = MAX_PIXELS * if size == DETAIL_SIZE { 6 } else { 1 };
		for t in self.triangles {
			let [a, b, c] = t.points.map(|p| {
				((p.truncate() - (min + max) * 0.5) * scale + Vec2::splat(size as f32 * 0.5))
					.extend(p.z * scale)
			});
			let mut normal = (b - a).cross(c - a).normalize_or_zero();
			if normal.z < 0. {
				normal = -normal
			}
			let brightness = light(normal);
			let lo = a.min(b).min(c).floor().max(Vec3::ZERO);
			let hi = a.max(b).max(c).ceil().min(Vec3::splat(size as f32));
			let u = (b - a).truncate();
			let v = (c - a).truncate();
			let det = u.perp_dot(v);
			if det.abs() < 1e-6 {
				continue;
			}
			let area = (hi.x - lo.x) as usize * (hi.y - lo.y) as usize;
			if area > budget {
				break;
			}
			budget -= area;
			for y in lo.y as u32..hi.y as u32 {
				for x in lo.x as u32..hi.x as u32 {
					let q = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - a.truncate();
					let j = q.perp_dot(v) / det;
					let k = u.perp_dot(q) / det;
					let i = 1. - j - k;
					if i.min(j).min(k) < 0. {
						continue;
					}
					let z = a.z * i + b.z * j + c.z * k;
					let old = &mut depth[(y * size + x) as usize];
					if z <= *old {
						continue;
					}
					let uv = t.uv[0] * i + t.uv[1] * j + t.uv[2] * k;
					if let Some(color) = self.materials[t.material].sample(uv, t.tint, brightness) {
						*old = z;
						image.put_pixel(x, y, color);
					}
				}
			}
		}
		depth.iter().any(|z| z.is_finite()).then_some(image)
	}
}
