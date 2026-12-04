use super::*;

#[test]
fn material_identity_matches_decoded_pixels_shape_and_color_space() {
	let image = ImageAsset::from_rgba8(2, 1, vec![7; 8]).unwrap();
	let copy = ImageAsset::from_rgba8(2, 1, vec![7; 8]).unwrap();
	let tall = ImageAsset::from_rgba8(1, 2, vec![7; 8]).unwrap();
	let mut changed = vec![7; 8];
	changed[7] = 0;
	let transparent = ImageAsset::from_rgba8(2, 1, changed).unwrap();
	let color = |image: &ImageAsset| material_key(image, TextureColorSpace::Srgb);
	assert_eq!(color(&image), color(&copy));
	assert_ne!(color(&image), color(&tall));
	assert_ne!(color(&image), color(&transparent));
	assert_ne!(color(&image), normal_image_key(&image));
}

#[test]
fn upload_chunks_bound_staging_and_resource_counts_and_isolate_large_assets() {
	let limit = renderer::MAX_UPLOAD_BATCH_BYTES;
	assert_eq!(
		next_upload_batch_len([limit / 2, limit / 2, 4].into_iter()),
		2
	);
	assert_eq!(next_upload_batch_len([4, limit + 1].into_iter()), 1);
	assert_eq!(next_upload_batch_len([limit + 1, 4].into_iter()), 1);
	assert_eq!(
		next_upload_batch_len(std::iter::repeat(4)),
		renderer::MAX_UPLOAD_BATCH_RESOURCES
	);
	assert_eq!(next_upload_batch_len([].into_iter()), 0);
}
