use super::*;

#[test]
fn material_identity_matches_decoded_pixels_shape_and_color_space() {
	let image = ImageAsset::from_rgba8(2, 1, vec![7; 8]).unwrap();
	let copy = ImageAsset::from_rgba8(2, 1, vec![7; 8]).unwrap();
	let tall = ImageAsset::from_rgba8(1, 2, vec![7; 8]).unwrap();
	let mut changed = vec![7; 8];
	changed[7] = 0;
	let transparent = ImageAsset::from_rgba8(2, 1, changed).unwrap();
	let color =
		|image: &ImageAsset| TextureSampling::Base(TextureColorSpace::Srgb).material_key(image);
	assert_eq!(color(&image), color(&copy));
	assert_ne!(color(&image), color(&tall));
	assert_ne!(color(&image), color(&transparent));
	let normal = TextureSampling::normal(false).material_key(&image);
	let trilinear = TextureSampling::normal(true);
	assert_eq!(trilinear, TextureSampling::Mips(MipRecipe::TangentNormal));
	assert_ne!(color(&image), normal);
	assert_ne!(trilinear.material_key(&image), normal);
	assert_ne!(trilinear.material_key(&image), color(&image));
}

#[test]
fn normal_mip_budget_counts_the_complete_chain_once_per_sampler() {
	let image = ImageAsset::from_rgba8(9, 5, vec![128; 180]).unwrap();
	let part = |primitive_index, trilinear| ImportedPrimitive {
		mesh: MeshData::triangle(),
		material: crate::assets::MaterialData {
			base_color_image: None,
			base_color_factor: [1.; 4],
			double_sided: false,
		},
		surface: Default::default(),
		primitive_index,
		mesh_index: 0,
		base_color_image_index: None,
		normal_map: Some(ImportedNormalMap {
			image_index: 0,
			image: image.clone(),
			scale: 1.0,
			trilinear,
		}),
	};
	let parts = [part(0, true), part(1, true), part(2, false)];
	// Three meshes, shared white, one full chain (9x5, 4x2, 2x1, 1x1), one base-only map.
	let bytes = 3 * mesh_bytes(&parts[0].mesh).unwrap() + 4 + 224 + 180;
	let mut manager = AssetManager::new(".").unwrap();
	let path = Path::new("model.glb");
	manager.set_gpu_budget(bytes - 1, 6).unwrap();
	assert!(manager.preflight_model_upload(path, &parts).is_err());
	manager.set_gpu_budget(bytes, 6).unwrap();
	manager.preflight_model_upload(path, &parts).unwrap();
	assert_eq!(manager.gpu_logical_bytes(), 0);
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
