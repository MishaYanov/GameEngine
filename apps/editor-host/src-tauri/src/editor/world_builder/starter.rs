//! Small original flat-shaded meshes. Only referenced entries enter the asset transaction.
use glam::{vec3, Vec3};
use serde_json::json;

pub fn layer(name: &str) -> Result<Vec<u8>, String> {
	let rgb: [i32; 3] = match name {
		"meadow" => [100, 133, 67],
		"stone" => [129, 134, 136],
		"sand" => [210, 187, 139],
		"dirt" => [137, 102, 72],
		_ => return Err(format!("Choose a ground material instead of {name}")),
	};
	let pixels = image::RgbImage::from_fn(64, 64, |x, y| {
		let hash = (x + y * 64).wrapping_mul(2_654_435_761);
		let n = ((hash ^ (hash >> 15)) % 19) as i32 - 9
			+ (((x + y) as f32 * std::f32::consts::TAU / 32.).sin() * 5.) as i32;
		image::Rgb(rgb.map(|v| (v + n) as u8))
	});
	let mut png = std::io::Cursor::new(vec![]);
	pixels
		.write_to(&mut png, image::ImageFormat::Png)
		.map_err(|e| e.to_string())?;
	Ok(png.into_inner())
}

const BARK: [f32; 3] = [0.21, 0.095, 0.038];
const WOOD: [f32; 3] = [0.41, 0.21, 0.084];
const STONE: [f32; 3] = [0.28, 0.31, 0.32];
const LEAF: [f32; 3] = [0.12, 0.32, 0.057];

pub fn mesh(name: &str) -> Result<Vec<u8>, String> {
	let mut m = Model::default();
	match name {
		"oak" => {
			m.ring(BARK, Vec3::ZERO, vec3(0.23, 2.7, 0.23), 0.55, 8);
			for (i, (x, y, z, r)) in [
				(0., 3.7, 0., 1.45),
				(-0.88, 2.9, 0.3, 1.18),
				(0.86, 3., 0.38, 1.1),
				(0.1, 2.8, -0.72, 1.15),
			]
			.into_iter()
			.enumerate()
			{
				m.stone(
					if i % 2 == 0 {
						LEAF
					} else {
						[0.065, 0.22, 0.039]
					},
					vec3(x, y, z),
					vec3(r, 1.14, r),
				);
			}
		}
		"pine" => {
			m.ring(BARK, Vec3::ZERO, vec3(0.18, 2.6, 0.18), 0.52, 7);
			for (i, tint) in [
				[0.026, 0.13, 0.073],
				[0.032, 0.20, 0.092],
				[0.058, 0.26, 0.103],
			]
			.into_iter()
			.enumerate()
			{
				let r = 1.28 - 0.26 * i as f32;
				m.ring(
					tint,
					Vec3::Y * (0.92 + i as f32 * 1.2),
					vec3(r, 2.52, r),
					0.01,
					9,
				);
			}
		}
		"grass" | "flowers" => {
			for i in 0..21 {
				let a = i as f32 * 2.39996;
				let d = vec3(a.cos(), 0., a.sin());
				let p = d * 0.065 * (i as f32).sqrt() - Vec3::Y * 0.03;
				let side = d.cross(Vec3::Y) * 0.019;
				let tip = p + Vec3::Y * (0.17 + 0.031 * (i % 7) as f32) + d * 0.082;
				let tint = if i % 3 == 0 {
					[0.28, 0.43, 0.055]
				} else {
					LEAF
				};
				let knee = p.lerp(tip, 0.6) - d * 0.03;
				m.quad(
					tint,
					p - side,
					p + side,
					knee + side * 0.6,
					knee - side * 0.6,
				);
				m.tri(tint, knee - side * 0.6, knee + side * 0.6, tip);
				if name == "flowers" && i % 6 == 0 {
					m.stone([0.98, 0.67, 0.17], tip, vec3(0.058, 0.038, 0.058));
				}
			}
		}
		"rock" | "boulder" => {
			let s = if name == "rock" { 0.52 } else { 1.12 };
			m.stone(STONE, Vec3::Y * s * 0.32, vec3(s, 0.66 * s, 0.78 * s));
		}
		"wall" => {
			m.block(STONE, vec3(0., 0.92, 0.), vec3(2., 1.86, 0.34));
			for row in 0..5 {
				for col in 0..3 {
					let tint = if (row + col) % 3 == 0 {
						[0.36, 0.38, 0.38]
					} else {
						[0.32, 0.33, 0.32]
					};
					m.block(
						tint,
						vec3((col as f32 - 1.) * 2. / 3., row as f32 * 0.37 + 0.185, 0.),
						vec3(0.65, 0.355, 0.39),
					);
				}
			}
			m.block(STONE, vec3(0., 1.93, 0.), vec3(2., 0.16, 0.47));
		}
		"fence" => {
			for y in [0.42, 0.98] {
				m.block(WOOD, vec3(0., y, 0.), vec3(2., 0.16, 0.09));
			}
			m.block(BARK, vec3(-0.92, 0.63, 0.), vec3(0.16, 1.28, 0.17));
		}
		"gate" => {
			for x in [-1.36, 1.36] {
				m.block(BARK, vec3(x, 1.45, 0.), vec3(0.28, 2.92, 0.36));
				m.block(STONE, vec3(x, 0.28, 0.), vec3(0.36, 0.58, 0.44));
			}
			m.block(WOOD, vec3(0., 2.65, 0.), vec3(3., 0.29, 0.39));
		}
		"post" => m.block(STONE, vec3(0., 1.09, 0.), vec3(0.5, 2.2, 0.5)),
		"crate" => {
			m.block(WOOD, vec3(0., 0.5, 0.), Vec3::ONE);
			for y in [0.07, 0.93] {
				m.block(BARK, vec3(0., y, 0.), vec3(1.04, 0.13, 1.04));
			}
		}
		_ => return Err(format!("Unknown starter model {name}")),
	}
	m.glb(name)
}

type Color = [f32; 3];

pub(super) fn road(section: &super::generator::RoadSection) -> Result<Vec<u8>, String> {
	let mut m = Model::default();
	let span = section.length;
	let width = section.width;
	if !section.sidewalks.is_empty() {
		let down = Vec3::Y * 0.33;
		for edge in section.sidewalks.windows(2) {
			for i in [0, 2] {
				let [a, b, c, d] =
					[edge[0][i], edge[0][i + 1], edge[1][i + 1], edge[1][i]].map(Vec3::from);
				let slabs = a.distance(d).max(b.distance(c)).ceil() as usize;
				for k in 0..slabs {
					let t = k as f32 / slabs as f32;
					let u = (k + 1) as f32 / slabs as f32;
					let tint = if k % 2 == 0 {
						[0.48, 0.46, 0.42]
					} else {
						[0.44, 0.425, 0.39]
					};
					m.quad(tint, a.lerp(d, t), b.lerp(c, t), b.lerp(c, u), a.lerp(d, u));
				}
				for (p, q) in [(a, b), (b, c), (c, d), (d, a)] {
					m.quad(STONE, p, p - down, q - down, q);
				}
			}
		}
	} else if section.bridge {
		m.block(WOOD, vec3(0., -0.11, 0.), vec3(span, 0.22, width + 0.44));
		for side in [-1., 1.] {
			let z = side * (width * 0.5 + 0.1);
			let n = (span / 1.8).ceil() as usize;
			for i in 0..=n {
				let x = (i as f32 / n as f32 - 0.5) * (span - 0.16);
				m.block(BARK, vec3(x, 0.4, z), vec3(0.16, 1.35, 0.16));
			}
			for y in [0.46, 1.] {
				m.block(WOOD, vec3(0., y, z), vec3(span, 0.1, 0.13));
			}
			m.block(
				BARK,
				vec3(0., -0.32, side * width * 0.39),
				vec3(span, 0.28, 0.22),
			);
		}
	} else {
		for side in [-1., 1.] {
			let z = side * (width * 0.5 + 0.6);
			let n = span.ceil() as usize;
			let slab = span / n as f32;
			m.block(STONE, vec3(0., -0.18, z), vec3(span, 0.30, 1.2));
			for i in 0..n {
				let x = (i as f32 + 0.5) * slab - span * 0.5;
				m.block(
					[0.48, 0.46, 0.42],
					vec3(x, -0.02, z),
					vec3(slab - 0.017, 0.04, 1.2),
				);
			}
		}
	}
	m.glb(if section.bridge {
		"Bridge"
	} else {
		"Sidewalks"
	})
}
#[path = "house.rs"]
mod buildings;
pub(super) use buildings::{house, stair_ramp};
#[derive(Default)]
struct Model(Vec<(Color, Vec<[Vec3; 3]>)>);
impl Model {
	fn tri(&mut self, t: Color, a: Vec3, b: Vec3, c: Vec3) {
		if let Some((_, faces)) = self.0.iter_mut().find(|(color, _)| *color == t) {
			faces.push([a, b, c]);
		} else {
			self.0.push((t, vec![[a, b, c]]));
		}
	}
	fn quad(&mut self, t: Color, a: Vec3, b: Vec3, c: Vec3, d: Vec3) {
		self.tri(t, a, b, c);
		self.tri(t, a, c, d);
	}
	fn block(&mut self, t: Color, center: Vec3, size: Vec3) {
		for [x, y, z] in [
			[Vec3::X, Vec3::Y, Vec3::Z],
			[Vec3::Y, Vec3::Z, Vec3::X],
			[Vec3::Z, Vec3::X, Vec3::Y],
		] {
			for sign in [-1., 1.] {
				let c = center + z * size * 0.5 * sign;
				let u = x * size * 0.5 * sign;
				let v = y * size * 0.5;
				self.quad(t, c - u - v, c + u - v, c + u + v, c - u + v);
			}
		}
	}
	fn ring(&mut self, t: Color, p: Vec3, sz: Vec3, top: f32, n: usize) {
		let h = Vec3::Y * sz.y;
		let offset = |i: usize| {
			let a = std::f32::consts::TAU * i as f32 / n as f32;
			vec3(a.cos(), 0., a.sin()) * sz
		};
		for i in 0..n {
			let (a, b) = (offset(i), offset(i + 1));
			self.quad(t, p + a, p + h + a * top, p + h + b * top, p + b);
			self.tri(t, p, p + a, p + b);
			self.tri(t, p + h, p + h + b * top, p + h + a * top);
		}
	}
	fn stone(&mut self, t: Color, c: Vec3, r: Vec3) {
		let point = |i: usize, h: f32| {
			let a = (i % 7) as f32 * std::f32::consts::TAU / 7. + h * 0.43;
			let s = 0.88 + 0.14 * (a * 3.).sin();
			c + r * vec3(a.cos() * s, h, a.sin() * s)
		};
		for i in 0..7 {
			let [a, b, d, e] = [
				point(i, -0.52),
				point(i + 1, -0.52),
				point(i, 0.46),
				point(i + 1, 0.46),
			];
			self.quad(t, a, d, e, b);
			self.tri(t, c + Vec3::Y * r.y, e, d);
			self.tri(t, c - Vec3::Y * r.y, a, b);
		}
	}
	fn glb(self, name: &str) -> Result<Vec<u8>, String> {
		let (mut data, mut views, mut accessors, mut materials, mut primitives) =
			(vec![], vec![], vec![], vec![], vec![]);
		for (index, ([r, g, b], faces)) in self.0.into_iter().enumerate() {
			let start = data.len();
			let count = faces.len() * 3;
			let mut min = Vec3::splat(f32::INFINITY);
			let mut max = -min;
			for [a, b, c] in faces {
				let n = (b - a).cross(c - a).normalize_or_zero();
				for (p, u, v) in [(a, 0f32, 0f32), (b, 1., 0.), (c, 0., 1.)] {
					min = min.min(p);
					max = max.max(p);
					for val in p.to_array().into_iter().chain(n.to_array()).chain([u, v]) {
						data.extend_from_slice(&val.to_le_bytes());
					}
				}
			}
			views.push(json!({"buffer":0,"byteOffset":start,"byteLength":data.len()-start,"byteStride":32,"target":34962}));
			accessors.push(json!({"bufferView":index,"componentType":5126,"count":count,"type":"VEC3","min":min.to_array(),"max":max.to_array()}));
			accessors.push(
				json!({"bufferView":index,"byteOffset":12,"componentType":5126,"count":count,"type":"VEC3"}),
			);
			accessors.push(
				json!({"bufferView":index,"byteOffset":24,"componentType":5126,"count":count,"type":"VEC2"}),
			);
			materials.push(json!({"doubleSided":true,"pbrMetallicRoughness":{"baseColorFactor":[r,g,b,1.0],"metallicFactor":0.0,"roughnessFactor":0.9}}));
			primitives.push(json!({"material":index,"attributes":{"POSITION":3*index,"NORMAL":3*index+1,"TEXCOORD_0":3*index+2}}));
		}
		let mut header=serde_json::to_vec(&json!({"asset":{"version":"2.0","generator":"World Builder"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0}],
            "buffers":[{"byteLength":data.len()}],"bufferViews":views,"accessors":accessors,"materials":materials,
            "meshes":[{"name":name,"primitives":primitives}]})).map_err(|e|e.to_string())?;
		header.resize(header.len().next_multiple_of(4), b' ');
		let mut out = b"glTF".to_vec();
		for v in [
			2,
			(28 + header.len() + data.len()) as u32,
			header.len() as u32,
			0x4e4f534a,
		] {
			out.extend_from_slice(&v.to_le_bytes());
		}
		out.extend(header);
		out.extend_from_slice(&(data.len() as u32).to_le_bytes());
		out.extend_from_slice(b"BIN\0");
		out.extend(data);
		Ok(out)
	}
}
