use super::*;

fn source() -> PbrPrimitiveSource {
	PbrPrimitiveSource {
		base_color_factor: [1.0; 4],
		metallic_factor: 1.0,
		roughness_factor: 1.0,
		emissive_factor: [0.0; 3],
		normal_scale: 1.0,
		occlusion_strength: 1.0,
		alpha_cutoff: None,
		double_sided: false,
		primary_uv_set: 0,
		normal_uv_set: Some(1),
		image_indices: PbrTextures {
			base_color_srgb: Some(0),
			normal_linear: Some(2),
			metallic_roughness_linear: Some(1),
			occlusion_linear: Some(1),
			emissive_srgb: Some(0),
		},
	}
}

#[test]
fn packed_data_preserves_channels_and_reuses_images_across_roles() {
	let source = source();

	let color = [0x80, 0xd0, 0xf0, 0x10];
	let surface = [0x12, 0x34, 0x56, 255];
	let normal = [128, 128, 255, 255];
	let images = [color, surface, normal].map(|pixels| {
		ImageResource::Decoded(ImageAsset::from_rgba8(1, 1, pixels.to_vec()).unwrap())
	});
	let mut charged = HashSet::new();
	let mut budget = 12;
	let result = prepare_images(source, &images, &mut charged, &mut budget).unwrap();
	assert_eq!(budget, 0);
	assert_eq!(charged.len(), 3);
	assert_eq!(result.source.normal_uv_set, Some(1));
	let color_pixels = result.images.base_color_srgb.as_ref().unwrap().pixels();
	let emissive_pixels = result.images.emissive_srgb.as_ref().unwrap().pixels();
	let surface_pixels = result
		.images
		.metallic_roughness_linear
		.as_ref()
		.unwrap()
		.pixels();
	let occlusion_pixels = result.images.occlusion_linear.as_ref().unwrap().pixels();
	assert_eq!(color_pixels, &color);
	assert_eq!(surface_pixels, &surface);
	assert_eq!(result.images.normal_linear.unwrap().pixels(), &normal);
	assert!(std::ptr::eq(color_pixels, emissive_pixels));
	assert!(std::ptr::eq(surface_pixels, occlusion_pixels));
	assert!(prepare_images(source, &images, &mut charged, &mut budget).is_ok());
}

#[test]
fn missing_or_over_budget_images_do_not_commit_any_charges() {
	let source = source();
	let mut images = [0, 1, 2].map(|channel| {
		ImageResource::Decoded(ImageAsset::from_rgba8(1, 1, vec![channel; 4]).unwrap())
	});
	let mut charged = HashSet::from([0]);
	let mut budget = 7;
	assert!(prepare_images(source, &images, &mut charged, &mut budget).is_err());
	assert_eq!(budget, 7);
	assert_eq!(charged, HashSet::from([0]));
	images[1] = ImageResource::Encoded(Vec::new());
	let error = prepare_images(source, &images, &mut charged, &mut budget)
		.err()
		.unwrap();
	assert!(matches!(error, GltfLoaderError::InvalidImageReference(1)));
	assert_eq!(budget, 7);
	assert_eq!(charged, HashSet::from([0]));
}
