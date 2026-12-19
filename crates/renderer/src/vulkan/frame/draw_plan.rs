use ash::vk::Handle;
use glam::{Mat4, Vec3, Vec4};

use crate::vulkan::{CameraUniform, ModelPushConstants, RenderObject, instancing::InstanceData};

#[derive(Clone, Copy)]
pub(super) struct DrawBatch {
	pub(super) object: usize,
	pub(super) first_instance: u32,
	pub(super) count: u32,
	pub(super) instanced: bool,
}

#[derive(PartialEq, Eq)]
enum DrawLayer {
	Opaque,
	WetFilm,
	Transparent,
	ParticleAlpha,
	Overlay,
}

#[derive(Clone, Copy)]
pub(super) struct TransparentOrder {
	object: usize,
	depth: f32,
}

pub(super) fn build(
	objects: &[RenderObject<'_>],
	camera: &CameraUniform,
	order: &mut Vec<usize>,
	transparent_order: &mut Vec<TransparentOrder>,
	data: &mut Vec<InstanceData>,
	batches: &mut Vec<DrawBatch>,
) {
	order.clear();
	transparent_order.clear();
	let mut wet_film = false;
	let mut particle_alpha = false;
	let mut clip_depth_plane = None;
	for (index, object) in objects.iter().enumerate() {
		let material = object.material();
		wet_film |= material.surface().wet_surface;
		particle_alpha |= object.transform().flags[0] & ModelPushConstants::PARTICLE_OPACITY != 0;
		if let Some(center) = material.water_sort_center()
			.filter(|_| object.transform().flags[0] & (2 | 8) == 0)
			.or_else(|| object.transparent_surface().then(|| object.mesh().sort_center()))
		{
			let plane = *clip_depth_plane
				.get_or_insert_with(|| Mat4::from_cols_array(&camera.view_projection).row(2));
			transparent_order.push(TransparentOrder {
				object: index,
				depth: sort_depth(
					plane,
					object.transform().model,
					center,
					object.surface_controls().displacement,
				),
			});
		}
	}
	if wet_film || particle_alpha || !transparent_order.is_empty() {
		for layer in [DrawLayer::Opaque, DrawLayer::WetFilm] {
			append_layer(objects, order, layer);
		}
		order_transparent(transparent_order);
		order.extend(transparent_order.iter().map(|entry| entry.object));
		append_layer(objects, order, DrawLayer::ParticleAlpha);
		append_layer(objects, order, DrawLayer::Overlay);
	} else {
		order.extend(0..objects.len());
	}
	// Reorder only opaque runs. Every overlay/unlit/alpha object is an
	// ordering barrier, so editor UI and debug draws retain submission order.
	let mut start = 0;
	while start < objects.len() {
		if !batchable(&objects[order[start]]) {
			start += 1;
			continue;
		}
		let end = (start..objects.len())
			.find(|&i| !batchable(&objects[order[i]]))
			.unwrap_or(objects.len());
		order[start..end].sort_unstable_by_key(|&i| (batch_key(&objects[i]), i));
		start = end;
	}
	data.clear();
	batches.clear();
	for &index in order.iter() {
		let object = &objects[index];
		let instanced = batchable(object);
		let first_instance = data.len() as u32;
		data.push(InstanceData::from_object(object));
		if let Some(batch) = batches.last_mut()
			&& instanced
			&& batch.instanced
			&& batch_key(&objects[batch.object]) == batch_key(object)
		{
			batch.count += 1;
		} else {
			batches.push(DrawBatch {
				object: index,
				first_instance,
				count: 1,
				instanced,
			});
		}
	}
}

fn layer(object: &RenderObject<'_>) -> DrawLayer {
	if object.transform().flags[0] & (2 | 8) != 0 {
		DrawLayer::Overlay
	} else if object.material().water_sort_center().is_some() || object.transparent_surface() {
		DrawLayer::Transparent
	} else if object.material().surface().wet_surface {
		DrawLayer::WetFilm
	} else if object.transform().flags[0] & ModelPushConstants::PARTICLE_OPACITY != 0 {
		DrawLayer::ParticleAlpha
	} else {
		DrawLayer::Opaque
	}
}

fn append_layer(objects: &[RenderObject<'_>], order: &mut Vec<usize>, target: DrawLayer) {
	order.extend(
		objects
			.iter()
			.enumerate()
			.filter_map(|(index, object)| (layer(object) == target).then_some(index)),
	);
}

fn sort_depth(clip_depth_plane: Vec4, model: [f32; 16], center: [f32; 3], displacement: f32) -> f32 {
	// Clip Z before perspective division is monotonic in camera-space depth
	// for both supported projections, independent of the surface's lateral offset.
	let mut world = Mat4::from_cols_array(&model) * Vec3::from_array(center).extend(1.0);
	if displacement > 0.0 {
		// Keep the transparent mesh's representative point on the displaced surface.
		world.y += displacement * world.x.sin() * world.z.cos();
	}
	let depth = clip_depth_plane.dot(world);
	if !depth.is_finite() {
		f32::NEG_INFINITY
	} else if depth == 0.0 {
		0.0
	} else {
		depth
	}
}

fn order_transparent(order: &mut [TransparentOrder]) {
	order.sort_unstable_by(|a, b| {
		b.depth
			.total_cmp(&a.depth)
			.then_with(|| a.object.cmp(&b.object))
	});
}

fn batchable(object: &RenderObject<'_>) -> bool {
	object.uses_full_mesh()
		&& !object.transparent_surface()
		&& !object.material().surface().wet_surface
		&& object.material().water_sort_center().is_none()
		&& object.skin_palette().is_none()
		&& object.transform().flags[0] == 0
		&& object.transform().base_color_factor[3] >= 1.0
		&& object.material().base_color_factor()[3] >= 1.0
}

fn batch_key(object: &RenderObject<'_>) -> [u64; 16] {
	let color = object.material().base_color_factor();
	let surface = object.material().surface();
	let normal_map = object.material().normal_map();
	[
		object.mesh().vertex_buffer().raw().as_raw(),
		object.mesh().index_buffer().raw().as_raw(),
		object.material().descriptor_set().as_raw(),
		object.material().double_sided() as u64,
		color[0].to_bits() as u64,
		color[1].to_bits() as u64,
		color[2].to_bits() as u64,
		color[3].to_bits() as u64,
		surface
			.alpha_cutoff
			.map_or(u64::MAX, |cutoff| u64::from(cutoff.to_bits())),
		surface.emissive_factor[0].to_bits() as u64,
		surface.emissive_factor[1].to_bits() as u64,
		surface.emissive_factor[2].to_bits() as u64,
		u64::from(object.visible())
			| u64::from(object.directional_shadow_mask()) << 1
			| u64::from(object.reflected()) << 3
			| u64::from(object.local_shadow_faces()) << 4
			| u64::from(object.reflection_visible()) << 10,
		normal_map.map_or(0, |(set, _)| set.as_raw()),
		normal_map.map_or(0, |(_, scale)| u64::from(scale.to_bits())),
		object
			.material()
			.pbr_binding()
			.map_or(0, |binding| binding.set().as_raw()),
	]
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::vulkan::ModelPushConstants;

	#[test]
	fn displacement_uses_world_coordinates_after_scaling_and_stays_within_amplitude() {
		let model = ModelPushConstants::from_3d(
			[std::f32::consts::FRAC_PI_2, 2.0, 0.0],
			[0.0; 3],
			[3.0, 4.0, 2.0],
		);
		let height = |x, z, amplitude| sort_depth(Vec4::Y, model.model, [x, 0.5, z], amplitude);
		assert_eq!(height(0.0, 0.0, 0.0), 4.0);
		assert_eq!(height(0.0, 0.0, 2.0), 6.0);
		assert_eq!(height(0.0, std::f32::consts::FRAC_PI_2, 2.0), 2.0);
		for x in -10..=10 {
			for z in -10..=10 {
				assert!((3.25..=4.75).contains(&height(x as f32, z as f32, 0.75)));
			}
		}
	}

	#[test]
	fn water_draws_far_to_near_in_both_projections_with_source_order_ties() {
		let eye = [0.0; 3];
		let toward = [0.0, 0.0, -1.0];
		let up = [0.0, 1.0, 0.0];
		let perspective = CameraUniform::perspective(eye, toward, up, 0.9, 1.5, 0.1, 150.0);
		let ortho = CameraUniform::orthographic(eye, toward, up, 7.0, 1.5, 0.1, 150.0);
		for camera in [perspective, ortho] {
			let clip_plane = Mat4::from_cols_array(&camera.view_projection).row(2);
			let mut entries = [[5.0, 0.0, -2.0], [0.0, 0.0, -8.0], [-5.0, 0.0, -2.0]]
				.map(|position| {
					let model = ModelPushConstants::from_3d(position, [0.0; 3], [1.0; 3]);
					let center = [0.0, 0.0, -0.5];
					sort_depth(clip_plane, model.model, center, 0.0)
				})
				.into_iter()
				.enumerate()
				.map(|(object, depth)| TransparentOrder { object, depth })
				.collect::<Vec<_>>();
			order_transparent(&mut entries);
			assert_eq!(
				entries.iter().map(|entry| entry.object).collect::<Vec<_>>(),
				[1, 0, 2]
			);
		}
	}
}
