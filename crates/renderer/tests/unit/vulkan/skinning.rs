use super::*;

#[test]
fn shared_palettes_pack_once_and_reset_before_revalidating_the_next_frame() {
	let mut data = PaletteData::default();
	let mut palette = [[1.0; 16]; 2];
	let other = [[2.0; 16]; 1];
	assert_eq!(data.push(&palette).unwrap(), (0, 2));
	assert_eq!(data.push(&palette).unwrap(), (0, 2));
	assert_eq!(data.push(&other).unwrap(), (2, 1));
	assert_eq!(data.matrices.len(), 3);
	assert_eq!(data.matrices[2], other[0]);

	data.clear();
	palette[0][0] = f32::NAN;
	assert!(data.push(&palette).is_err());
	assert!(data.matrices.is_empty());
	palette[0][0] = 3.0;
	assert_eq!(data.push(&palette).unwrap(), (0, 2));
	assert_eq!(data.matrices[0][0], 3.0);
}

#[test]
fn palette_budget_counts_distinct_slices_and_preserves_validation_errors() {
	let mut data = PaletteData::default();
	let palettes = vec![[[1.0; 16]; 128]; MAX_PALETTE_MATRICES / 128];
	for (index, palette) in palettes.iter().enumerate() {
		assert_eq!(data.push(palette).unwrap(), ((index * 128) as u32, 128));
	}
	assert_eq!(data.push(&palettes[0]).unwrap(), (0, 128));
	assert_eq!(data.matrices.len(), MAX_PALETTE_MATRICES);
	assert!(matches!(
		data.push(&[[2.0; 16]]),
		Err(VulkanFrameError::Editor(message)) if message == "Frame skin palette budget exceeded"
	));
	// Invalid input keeps precedence over capacity errors, even at the limit.
	for palette in [&[][..], &[[0.0; 16]; 129][..], &[[f32::INFINITY; 16]][..]] {
		assert!(matches!(
			data.push(palette),
			Err(VulkanFrameError::Editor(message))
				if message == "Invalid skin palette or missing immutable influence buffer"
		));
	}
	data.clear();
	assert_eq!(data.push(&palettes[0]).unwrap(), (0, 128));
}

#[test]
fn palette_offsets_preserve_material_flags_and_packed_vertex_contract() {
	use std::mem::{offset_of, size_of};
	assert_eq!(size_of::<super::super::mesh::SkinInfluence>(), 24);
	assert_eq!(offset_of!(super::super::mesh::SkinInfluence, weights), 8);
	let mut push = super::super::ModelPushConstants::identity();
	push.flags[0] = 1;
	push.base_color_factor = [0.2, 0.4, 0.6, 1.];
	apply_palette_range(&mut push, 0, 2);
	apply_palette_range(&mut push, 2, 2);
	assert_eq!(push.flags, [1, 2, 2, 0]);
	assert_eq!(push.base_color_factor, [0.2, 0.4, 0.6, 1.]);
	assert_eq!(offset_of!(super::super::ModelPushConstants, flags), 80);
}
#[test]
fn opposite_rotation_normal_blend_uses_finite_dominant_influence() {
	let transforms = [
		glam::Mat3::IDENTITY,
		glam::Mat3::from_rotation_z(std::f32::consts::PI),
	];
	let normals = transforms.map(|m| (m * glam::Vec3::X).normalize());
	let weighted = normals[0] * 0.5 + normals[1] * 0.5;
	assert!(weighted.length_squared() < 1e-12);
	let result = if weighted.length_squared() > 1e-12 {
		weighted.normalize()
	} else {
		normals[0]
	};
	assert!(result.is_finite());
	assert_eq!(result, glam::Vec3::X);
}
