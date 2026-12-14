//! Draw committed particles as diamonds or PNG billboards with scene depth testing.

pub use engine_core::particles::{ParticlePreview, ParticleSample, ParticleSpriteFrame};
use engine_core::{
	asset_catalog::AssetId, components::ParticleSpriteBlend, particles::MAX_PARTICLES,
};
use glam::{Mat4, Vec3};
use renderer::{
	WindowRenderer,
	vulkan::{CameraUniform, ModelPushConstants, RenderObject, Vertex, VulkanMaterial, VulkanMesh},
};
use std::{ops::Range, sync::Arc};

use crate::assets::{AssetManager, ImageAsset};

const VERTICES_PER_PARTICLE: usize = 4;
const INDICES_PER_PARTICLE: usize = 6;
// The world shader uses the normal attribute as RGB when this flag is set.
const VERTEX_COLOR: u32 = 4;
const SPRITE_CUTOUT: u32 = 256;
// Bound the number of blend runs when many sprites interleave in depth.
const ALPHA_DEPTH_BANDS: u8 = 8;

pub struct ParticleDraw {
	mesh: VulkanMesh,
	white: VulkanMaterial,
	vertices: Vec<Vertex>,
	indices: Vec<u32>,
	order: Vec<DrawParticle>,
	batches: Vec<SpriteBatch>,
}

struct SpriteBatch {
	indices: Range<u32>,
	material: Option<VulkanMaterial>,
	blended: bool,
	cutout: bool,
}

#[derive(Clone, Copy)]
struct DrawParticle {
	index: usize,
	depth: f32,
	band: u8,
	cutout: bool,
}

#[derive(Clone, Copy)]
struct SpriteTile {
	min: [f32; 2],
	max: [f32; 2],
	dimensions: [u32; 2],
}

impl SpriteTile {
	const FULL: Self = Self {
		min: [0.0; 2],
		max: [1.0; 2],
		dimensions: [1; 2],
	};

	fn from_texture(
		dimensions: [u32; 2],
		frame: Option<&ParticleSpriteFrame>,
	) -> Result<Self, String> {
		let [width, height] = dimensions;
		let (columns, rows, index) = frame.map_or((1, 1, 0), |frame| {
			(
				u32::from(frame.columns),
				u32::from(frame.rows),
				u32::from(frame.index),
			)
		});
		if columns == 0 || rows == 0 || columns > width || rows > height || index >= columns * rows
		{
			return Err("Particle sprite frame is outside its PNG grid".into());
		}
		let uv = |extent, tiles, tile| {
			let first = u64::from(extent) * u64::from(tile) / u64::from(tiles);
			let end = u64::from(extent) * u64::from(tile + 1) / u64::from(tiles);
			// Keep both samples in the tile even on textures using a linear sampler.
			(
				(first as f32 + 0.5) / extent as f32,
				(end as f32 - 0.5) / extent as f32,
				(end - first) as u32,
			)
		};
		let (left, right, width) = uv(width, columns, index % columns);
		let (top, bottom, height) = uv(height, rows, index / columns);
		Ok(Self {
			min: [left, top],
			max: [right, bottom],
			dimensions: [width, height],
		})
	}
}

impl ParticleDraw {
	fn new(renderer: &WindowRenderer) -> Result<Self, String> {
		let white = renderer
			.upload_rgba8(1, 1, &[255; 4])
			.map_err(|error| error.to_string())?;
		Ok(Self {
			mesh: renderer.create_dynamic_mesh(
				VERTICES_PER_PARTICLE * MAX_PARTICLES,
				INDICES_PER_PARTICLE * MAX_PARTICLES,
			)?,
			white: VulkanMaterial::new(Arc::new(white), true, [1.0; 4]),
			vertices: Vec::new(),
			indices: Vec::new(),
			order: Vec::new(),
			batches: Vec::new(),
		})
	}

	/// Allocate GPU resources only when a drawable particle frame first arrives.
	pub fn prepare(
		draw: &mut Option<Self>,
		renderer: &WindowRenderer,
		camera: &CameraUniform,
		samples: &[ParticleSample],
		mut assets: Option<&mut AssetManager>,
	) -> Result<(), String> {
		if samples.is_empty() {
			if let Some(draw) = draw {
				draw.vertices.clear();
				draw.indices.clear();
				draw.batches.clear();
			}
			return Ok(());
		}
		if samples.len() > MAX_PARTICLES {
			return Err("Particle frame exceeds its sample limit".into());
		}
		if samples.iter().any(|sample| {
			!(0.0..=1.0).contains(&sample.opacity) || !sample.rotation_radians.is_finite()
		}) {
			return Err(
				"Particle opacity must be between zero and one and rotation must be finite".into(),
			);
		}
		if draw.is_none() {
			*draw = Some(Self::new(renderer)?);
		}
		let draw = draw.as_mut().expect("particle GPU resources prepared");
		draw.vertices.clear();
		draw.vertices.reserve(samples.len() * VERTICES_PER_PARTICLE);
		draw.indices.clear();
		draw.indices.reserve(samples.len() * INDICES_PER_PARTICLE);
		draw.batches.clear();
		let view = Mat4::from_cols_array(&camera.view_projection).transpose();
		order_particles(&mut draw.order, samples, view.z_axis);
		let right = view.x_axis.truncate().normalize_or_zero();
		let up = view.y_axis.truncate().normalize_or_zero();
		for group in draw.order.chunk_by(|a, b| {
			a.band == b.band
				&& a.cutout == b.cutout
				&& samples[a.index].sprite_asset_id == samples[b.index].sprite_asset_id
		}) {
			let material = if let Some(id) = &samples[group[0].index].sprite_asset_id {
				let manager = assets
					.as_deref_mut()
					.ok_or("Particle sprites require project assets")?;
				Some(load_sprite_material(manager, renderer, id)?)
			} else {
				None
			};
			let start = draw.indices.len() as u32;
			for particle in group {
				let sample = &samples[particle.index];
				let tile = match &material {
					Some(material) if !particle.cutout || sample.sprite_frame.is_some() => {
						SpriteTile::from_texture(
							material.texture().dimensions(),
							sample.sprite_frame.as_ref(),
						)?
					}
					_ => SpriteTile::FULL,
				};
				push_billboard(
					right,
					up,
					sample,
					tile,
					&mut draw.vertices,
					&mut draw.indices,
				);
			}
			draw.batches.push(SpriteBatch {
				indices: start..draw.indices.len() as u32,
				material,
				blended: group[0].band > 0,
				cutout: group[0].cutout,
			});
		}
		renderer.write_dynamic_mesh(&mut draw.mesh, &draw.vertices, &draw.indices)
	}

	pub fn objects(&self) -> impl Iterator<Item = RenderObject<'_>> {
		self.batches.iter().filter_map(|batch| {
			let mut constants = ModelPushConstants::identity();
			constants.flags[0] = VERTEX_COLOR;
			if batch.cutout {
				constants.flags[0] |= SPRITE_CUTOUT;
			}
			let material = batch.material.as_ref().unwrap_or(&self.white);
			let object = RenderObject::new(&self.mesh, material, constants);
			let object = if batch.blended {
				object.with_particle_opacity()
			} else {
				object.with_atmosphere_translucency()
			};
			object.with_index_range(batch.indices.clone())
		})
	}
}

fn order_particles(
	order: &mut Vec<DrawParticle>,
	samples: &[ParticleSample],
	clip_depth: glam::Vec4,
) {
	order.clear();
	let (mut near, mut far) = (f32::INFINITY, f32::NEG_INFINITY);
	for (index, sample) in samples.iter().enumerate() {
		if sample.opacity <= 0.0 || sample.size <= 0.0 {
			continue;
		}
		let cutout =
			sample.sprite_asset_id.is_some() && sample.sprite_blend == ParticleSpriteBlend::Cutout;
		let blended = sample.opacity < 1.0 || (sample.sprite_asset_id.is_some() && !cutout);
		let mut depth = 0.0;
		if blended {
			depth = clip_depth.dot(Vec3::from_array(sample.position).extend(1.0));
			if !depth.is_finite() {
				depth = 0.0;
			}
			near = near.min(depth);
			far = far.max(depth);
		}
		order.push(DrawParticle {
			index,
			depth,
			band: u8::from(blended),
			cutout,
		});
	}
	if near < far {
		let span = f64::from(far) - f64::from(near);
		for particle in order.iter_mut().filter(|particle| particle.band > 0) {
			let fraction = (f64::from(far) - f64::from(particle.depth)) / span;
			particle.band += (fraction * f64::from(ALPHA_DEPTH_BANDS - 1)) as u8;
		}
	}
	order.sort_unstable_by(|a, b| {
		a.band
			.cmp(&b.band)
			.then_with(|| {
				samples[a.index]
					.sprite_asset_id
					.cmp(&samples[b.index].sprite_asset_id)
			})
			.then_with(|| a.cutout.cmp(&b.cutout))
			.then_with(|| b.depth.total_cmp(&a.depth))
			.then_with(|| a.index.cmp(&b.index))
	});
}

fn load_sprite_material(
	assets: &mut AssetManager,
	renderer: &WindowRenderer,
	id: &AssetId,
) -> Result<VulkanMaterial, String> {
	let key = format!("particle-sprite:{}", id.as_str());
	let texture = match assets.cached_image_texture(&key) {
		Some(texture) => texture,
		None => {
			let (_, sprite) = bridge::particle_sprite::read_project(assets.root(), id)?;
			let image = ImageAsset::from_rgba8(sprite.width, sprite.height, sprite.rgba8)
				.map_err(|error| error.to_string())?;
			assets
				.load_image_texture(renderer, key, &image)
				.map_err(|error| error.to_string())?
		}
	};
	Ok(VulkanMaterial::new(texture, true, [1.0; 4]))
}

fn push_billboard(
	right: Vec3,
	up: Vec3,
	sample: &ParticleSample,
	tile: SpriteTile,
	vertices: &mut Vec<Vertex>,
	indices: &mut Vec<u32>,
) {
	let base = vertices.len() as u32;
	let center = Vec3::from_array(sample.position);
	let radius = sample.size * 0.5;
	let roll = |right, up| {
		if sample.rotation_radians == 0.0 {
			return (right, up);
		}
		let (sin, cos) = sample.rotation_radians.sin_cos();
		(right * cos + up * sin, up * cos - right * sin)
	};
	let corners = if sample.sprite_asset_id.is_some() {
		let (right, up) = sample.sprite_down.map_or((right, up), |axis| {
			sprite_axes(right, up, Vec3::from_array(axis))
		});
		let (right, up) = roll(right, up);
		let [width, height] = tile.dimensions;
		let longest = width.max(height) as f32;
		let (right, up) = (
			right * (width as f32 / longest),
			up * (height as f32 / longest),
		);
		let [left, top] = tile.min;
		let [right_uv, bottom] = tile.max;
		// Vulkan's positive viewport height maps the smaller clip Y to the top row.
		[
			(-right - up, [left, top]),
			(-right + up, [left, bottom]),
			(right + up, [right_uv, bottom]),
			(right - up, [right_uv, top]),
		]
	} else {
		let (right, up) = roll(right, up);
		[
			(-right, [0.5; 2]),
			(-up, [0.5; 2]),
			(right, [0.5; 2]),
			(up, [0.5; 2]),
		]
	};
	for (axis, uv) in corners {
		let mut vertex =
			Vertex::new((center + radius * axis).to_array(), uv).with_normal(sample.color);
		vertex.normal_uv[0] = sample.opacity;
		vertices.push(vertex);
	}
	indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
}

/// Face the camera while aligning the sprite's long axis with its projected scene axis.
fn sprite_axes(right: Vec3, screen_down: Vec3, axis_down: Vec3) -> (Vec3, Vec3) {
	let along_right = axis_down.dot(right);
	let along_down = axis_down.dot(screen_down);
	let length = along_right.hypot(along_down);
	if length < 0.0001 {
		return (right, screen_down * 0.08);
	}
	let across_axis = (right * along_down - screen_down * along_right) / length;
	let along_axis = right * along_right + screen_down * along_down;
	(across_axis, along_axis * (length.max(0.08) / length))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn aligned_sprite_stays_world_down_when_the_camera_rolls() {
		let (across, along) = sprite_axes(Vec3::Y, Vec3::X, Vec3::NEG_Y);
		assert_eq!(across, Vec3::X);
		assert_eq!(along, Vec3::NEG_Y);
		let (across, along) = sprite_axes(Vec3::X, Vec3::Z, Vec3::NEG_Y);
		assert_eq!(across, Vec3::X);
		assert_eq!(along, Vec3::Z * 0.08);
	}

	#[test]
	fn particles_use_camera_facing_geometry_and_rgb() {
		let camera =
			CameraUniform::perspective([1., 0., 0.], [0.; 3], [0., 1., 0.], 1.0, 2.0, 0.1, 50.0);
		let camera = Mat4::from_cols_array(&camera.view_projection);
		let clip_space = camera.transpose();
		let right = clip_space.x_axis.truncate().normalize_or_zero();
		let up = clip_space.y_axis.truncate().normalize_or_zero();
		let particle = ParticleSample {
			position: [2., 3., 4.],
			size: 2.,
			color: [0.9, 0.2, 0.1],
			opacity: 1.0,
			sprite_asset_id: None,
			sprite_blend: ParticleSpriteBlend::Cutout,
			sprite_frame: None,
			rotation_radians: 0.0,
			sprite_down: None,
		};
		let mut vertices = Vec::new();
		let mut indices = Vec::new();
		push_billboard(
			right,
			up,
			&particle,
			SpriteTile::FULL,
			&mut vertices,
			&mut indices,
		);
		push_billboard(
			right,
			up,
			&particle,
			SpriteTile::FULL,
			&mut vertices,
			&mut indices,
		);
		let expected = [[2., 3., 5.], [2., 4., 4.], [2., 3., 3.], [2., 2., 4.]];
		for (vertex, position) in vertices.iter().zip(expected) {
			assert!(
				Vec3::from_array(vertex.position).abs_diff_eq(Vec3::from_array(position), 0.000_01)
			);
		}
		assert!(
			vertices
				.iter()
				.all(|vertex| vertex.normal == particle.color)
		);
		assert_eq!(indices, [0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7]);

		vertices.clear();
		indices.clear();
		let sprite = ParticleSample {
			sprite_asset_id: Some(Arc::new(AssetId::generate())),
			opacity: 0.25,
			..particle
		};
		push_billboard(
			right,
			up,
			&sprite,
			SpriteTile::FULL,
			&mut vertices,
			&mut indices,
		);
		assert_eq!(
			vertices.iter().map(|vertex| vertex.uv).collect::<Vec<_>>(),
			vec![[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]]
		);
		let clip_y =
			|index: usize| (camera * Vec3::from_array(vertices[index].position).extend(1.0)).y;
		assert!(clip_y(0) < clip_y(1) && clip_y(3) < clip_y(2));
		assert!(vertices.iter().all(|vertex| vertex.normal_uv[0] == 0.25));
	}

	#[test]
	fn alpha_samples_draw_after_opaque_and_back_to_front_by_depth_band() {
		let sample = |depth, opacity| ParticleSample {
			position: [0.0, 0.0, depth],
			size: 0.2,
			color: [1.0; 3],
			opacity,
			sprite_asset_id: None,
			sprite_blend: ParticleSpriteBlend::Cutout,
			sprite_frame: None,
			rotation_radians: 0.0,
			sprite_down: None,
		};
		let mut order = Vec::new();
		order_particles(
			&mut order,
			&[
				sample(2.0, 0.5),
				sample(3.0, 0.0),
				sample(4.0, 0.5),
				sample(3.0, 1.0),
			],
			glam::Vec4::Z,
		);
		assert_eq!(
			order
				.iter()
				.map(|particle| particle.index)
				.collect::<Vec<_>>(),
			[3, 2, 0]
		);
		assert_eq!(
			order
				.iter()
				.map(|particle| particle.band)
				.collect::<Vec<_>>(),
			[0, 1, ALPHA_DEPTH_BANDS]
		);
	}

	#[test]
	fn full_vertex_opacity_still_blends_a_soft_sprite() {
		let sprite = ParticleSample {
			position: [0.0, 0.0, 2.0],
			size: 1.0,
			color: [1.0; 3],
			opacity: 1.0,
			sprite_asset_id: Some(Arc::new(AssetId::generate())),
			sprite_blend: ParticleSpriteBlend::Alpha,
			sprite_frame: None,
			rotation_radians: 0.0,
			sprite_down: None,
		};
		let hard = ParticleSample {
			sprite_blend: ParticleSpriteBlend::Cutout,
			..sprite.clone()
		};
		let faded_hard = ParticleSample {
			opacity: 0.5,
			..hard.clone()
		};
		let mut order = Vec::new();
		order_particles(&mut order, &[sprite, faded_hard, hard], glam::Vec4::Z);
		let methods: Vec<_> = order.iter().map(|p| (p.index, p.band, p.cutout)).collect();
		assert_eq!(methods, [(2, 0, true), (0, 1, false), (1, 1, true)]);
	}

	#[test]
	fn atlas_tiles_avoid_neighbor_texels_and_roll_their_aspect_ratio() {
		let frame = ParticleSpriteFrame {
			columns: 2,
			rows: 2,
			index: 3,
		};
		let tile = SpriteTile::from_texture([8, 4], Some(&frame)).unwrap();
		assert_eq!(tile.min, [4.5 / 8.0, 2.5 / 4.0]);
		assert_eq!(tile.max, [7.5 / 8.0, 3.5 / 4.0]);
		assert!(SpriteTile::from_texture([1, 1], Some(&frame)).is_err());
		let sprite = ParticleSample {
			position: [0.0; 3],
			size: 2.0,
			color: [1.0; 3],
			opacity: 1.0,
			sprite_asset_id: Some(Arc::new(AssetId::generate())),
			sprite_blend: ParticleSpriteBlend::Alpha,
			sprite_frame: Some(frame),
			rotation_radians: std::f32::consts::FRAC_PI_2,
			sprite_down: None,
		};
		let mut vertices = Vec::new();
		push_billboard(
			Vec3::X,
			Vec3::Y,
			&sprite,
			tile,
			&mut vertices,
			&mut Vec::new(),
		);
		for (vertex, expected) in vertices.iter().zip([
			Vec3::new(0.5, -1.0, 0.0),
			Vec3::new(-0.5, -1.0, 0.0),
			Vec3::new(-0.5, 1.0, 0.0),
			Vec3::new(0.5, 1.0, 0.0),
		]) {
			assert!(Vec3::from_array(vertex.position).abs_diff_eq(expected, 0.000_01));
		}
		assert_eq!(vertices[0].uv, tile.min);
		assert_eq!(vertices[2].uv, tile.max);
	}
}
