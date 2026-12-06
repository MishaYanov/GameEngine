use super::*;
use crate::assets::gltf_loader::tests::{MODEL, geometry};

fn read_uri(root: &Path, uri: &str, budget: &mut usize) -> Result<Vec<u8>, GltfLoaderError> {
	read_uri_in_root(root, root, uri, budget)
}

#[test]
fn shared_images_are_converted_once_and_survive_other_primitives() {
	let mut value: serde_json::Value = serde_json::from_str(MODEL).unwrap();
	value["images"] = serde_json::json!([{"uri":"shared.png"}]);
	value["textures"] = serde_json::json!([{"source":0}]);
	value["buffers"][0]["byteLength"] = serde_json::json!(68);
	value["bufferViews"]
		.as_array_mut()
		.unwrap()
		.push(serde_json::json!({"buffer":0,"byteOffset":44,"byteLength":24}));
	value["accessors"]
		.as_array_mut()
		.unwrap()
		.push(serde_json::json!({"bufferView":2,"componentType":5126,"count":3,"type":"VEC2"}));
	for primitive in value["meshes"][0]["primitives"].as_array_mut().unwrap() {
		primitive["attributes"]["TEXCOORD_0"] = serde_json::json!(2);
	}
	for material in value["materials"].as_array_mut().unwrap() {
		material["pbrMetallicRoughness"]["baseColorTexture"] = serde_json::json!({"index":0});
	}
	let document = gltf::Gltf::from_slice(value.to_string().as_bytes())
		.unwrap()
		.document;
	let mut buffers = geometry();
	buffers[0].0.resize(68, 0);
	for (color, pixels) in [
		(image::ColorType::Rgb8, vec![1, 2, 3]),
		(image::ColorType::Rgba8, vec![1, 2, 3, 255]),
	] {
		let mut encoded = Vec::new();
		image::ImageEncoder::write_image(
			image::codecs::png::PngEncoder::new(&mut encoded),
			&pixels,
			1,
			1,
			color.into(),
		)
		.unwrap();
		let mut budget = IMPORT_LIMIT;
		let images = [ImageResource::Decoded(
			decode_image(&encoded, &mut budget).unwrap(),
		)];
		let mut parts = import_first_mesh(&document, &buffers, &images).unwrap();
		let first = parts[0].material.base_color_image.as_ref().unwrap();
		let second = parts[1].material.base_color_image.as_ref().unwrap();
		assert_eq!(first.pixels().as_ptr(), second.pixels().as_ptr());
		assert_ne!(
			parts[0].material.base_color_factor,
			parts[1].material.base_color_factor
		);
		parts.remove(0);
		assert_eq!(
			parts[0]
				.material
				.base_color_image
				.as_ref()
				.unwrap()
				.pixels(),
			&[1, 2, 3, 255]
		);
	}
}

#[test]
fn warming_reserves_embedded_image_decode_before_returning_pixels() {
	let pixels = [24, 48, 72];
	let mut png = Vec::new();
	image::ImageEncoder::write_image(
		image::codecs::png::PngEncoder::new(&mut png),
		&pixels,
		1,
		1,
		image::ExtendedColorType::Rgb8,
	)
	.unwrap();
	let mut jpeg = Vec::new();
	image::ImageEncoder::write_image(
		image::codecs::jpeg::JpegEncoder::new(&mut jpeg),
		&pixels,
		1,
		1,
		image::ExtendedColorType::Rgb8,
	)
	.unwrap();
	for encoded in [png, jpeg] {
		let mut narrow = ImportBudget::warming(WARM_IMAGE_DECODER_BYTES, &|| false);
		assert!(decode_warm_image(&encoded, &mut narrow).is_err());
		let mut budget = ImportBudget::warming(4 * WARM_IMAGE_DECODER_BYTES, &|| false);
		let decoded = decode_warm_image(&encoded, &mut budget).unwrap();
		assert_eq!(
			(decoded.width(), decoded.height(), decoded.pixels().len()),
			(1, 1, 4)
		);
		assert!(budget.charged_bytes() > WARM_IMAGE_DECODER_BYTES);
	}

	let mut encoded = Vec::new();
	image::ImageEncoder::write_image(
		image::codecs::png::PngEncoder::new(&mut encoded),
		&vec![0; 512 * 512 * 3],
		512,
		512,
		image::ExtendedColorType::Rgb8,
	)
	.unwrap();
	let mut budget = ImportBudget::warming(2 * WARM_IMAGE_DECODER_BYTES, &|| false);
	assert!(decode_warm_image(&encoded, &mut budget).is_err());
	assert_eq!(
		budget.charged_bytes(),
		WARM_IMAGE_DECODER_BYTES + 2 * encoded.len()
	);
}

#[test]
fn external_references_cannot_escape_or_use_schemes() {
	let root = Path::new(env!("CARGO_MANIFEST_DIR"))
		.canonicalize()
		.unwrap();
	for uri in [
		"../Cargo.toml",
		"%2e%2e/Cargo.toml",
		"file:///etc/passwd",
		"https://example.com/model.bin",
		"C:/secret.bin",
		"\\\\server/share",
		"/etc/passwd",
		"%FF",
		"a%00b",
	] {
		let mut budget = IMPORT_LIMIT;
		assert!(read_uri(&root, uri, &mut budget).is_err(), "accepted {uri}");
	}
	let mut budget = IMPORT_LIMIT;
	let bytes = read_uri(&root, "Cargo.toml", &mut budget).unwrap();
	assert_eq!(bytes, std::fs::read(root.join("Cargo.toml")).unwrap());
	let mut budget = IMPORT_LIMIT;
	assert_eq!(
		read_uri_in_root(&root.join("src"), &root, "../Cargo.toml", &mut budget).unwrap(),
		bytes
	);
}

#[test]
fn resources_enforce_remaining_budget() {
	let root = Path::new(env!("CARGO_MANIFEST_DIR"))
		.canonicalize()
		.unwrap();
	assert!(read_uri(&root, "Cargo.toml", &mut 1).is_err());
	assert!(
		read_uri(
			&root,
			"data:application/octet-stream;base64,AQIDBA==",
			&mut 3
		)
		.is_err()
	);
	assert_eq!(
		read_uri(
			&root,
			"data:application/octet-stream;base64,AQIDBA==",
			&mut 4
		)
		.unwrap(),
		[1, 2, 3, 4]
	);
}

#[test]
fn bundled_glb_still_loads() {
	let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/game/assets/props/robot.glb");
	assert!(!load_first_mesh(path).unwrap().is_empty());
}

#[test]
fn rejects_escaping_buffer_and_image_before_import() {
	let root = std::env::temp_dir().join(format!("gltf-security-{}", std::process::id()));
	std::fs::create_dir(&root).unwrap();
	{
		let model = root.join("model.gltf");
		for json in [
			MODEL.replace("\"byteLength\":42", "\"byteLength\":42,\"uri\":\"../outside.bin\""),
			MODEL.replace("\"byteLength\":42", "\"byteLength\":42,\"uri\":\"data:application/octet-stream;base64,AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA\"")
				.replace("\"materials\":[", "\"images\":[{\"uri\":\"file:///outside.png\"}],\"materials\":["),
		] {
			std::fs::write(&model, json).unwrap();
			assert!(matches!(load_resources(&model), Err(GltfLoaderError::Resource(_))));
		}
		let large = root.join("large.bin");
		std::fs::File::create(&large)
			.unwrap()
			.set_len(RESOURCE_LIMIT as u64 + 1)
			.unwrap();
		let mut budget = IMPORT_LIMIT;
		assert!(read_bounded(&large, &mut budget).is_err());
	}
	std::fs::remove_dir_all(root).unwrap();
}

struct ImageFixture {
	root: std::path::PathBuf,
	path: std::path::PathBuf,
}

impl ImageFixture {
	fn new() -> Self {
		let root = std::env::temp_dir().join(format!("gltf-images-{}", uuid::Uuid::new_v4()));
		std::fs::create_dir(&root).unwrap();
		let path = root.join("model.gltf");
		let mut value: serde_json::Value = serde_json::from_str(MODEL).unwrap();
		let mut bytes = geometry().remove(0).0;
		bytes.resize(68, 0);
		value["buffers"][0] = serde_json::json!({
			"byteLength": bytes.len(),
			"uri": format!("data:application/octet-stream;base64,{}", base64::encode(bytes)),
		});
		value["bufferViews"]
			.as_array_mut()
			.unwrap()
			.push(serde_json::json!({"buffer":0,"byteOffset":44,"byteLength":24}));
		value["accessors"]
			.as_array_mut()
			.unwrap()
			.push(serde_json::json!({"bufferView":2,"componentType":5126,"count":3,"type":"VEC2"}));
		value["images"] = serde_json::json!([
			{"uri":"unused.bin"}, {"uri":"shared.png"}, {"uri":"later.png"},
		]);
		value["textures"] = serde_json::json!([{"source":1}, {"source":2}]);
		for material in value["materials"].as_array_mut().unwrap() {
			material["pbrMetallicRoughness"]["baseColorTexture"] = serde_json::json!({"index":0});
		}
		for primitive in value["meshes"][0]["primitives"].as_array_mut().unwrap() {
			primitive["attributes"]["TEXCOORD_0"] = serde_json::json!(2);
		}
		let mesh = value["meshes"][0].clone();
		value["meshes"].as_array_mut().unwrap().push(mesh.clone());
		value["meshes"].as_array_mut().unwrap().push(mesh);
		value["materials"][1]["pbrMetallicRoughness"]["baseColorTexture"] =
			serde_json::json!({"index":1});
		// Meshes 0 and 1 share image 1; mesh 2 needs images 1 and 2.
		for mesh in 0..2 {
			value["meshes"][mesh]["primitives"][1]["material"] = serde_json::json!(0);
		}
		std::fs::write(&path, value.to_string()).unwrap();
		std::fs::write(root.join("unused.bin"), b"not an image").unwrap();
		image::RgbaImage::from_raw(1, 1, vec![1, 2, 3, 255])
			.unwrap()
			.save(root.join("shared.png"))
			.unwrap();
		image::RgbaImage::from_raw(1, 1, vec![4, 5, 6, 255])
			.unwrap()
			.save(root.join("later.png"))
			.unwrap();
		Self { root, path }
	}
}

impl Drop for ImageFixture {
	fn drop(&mut self) {
		let _ = std::fs::remove_dir_all(&self.root);
	}
}

#[test]
fn pbr_import_adopts_the_full_image_union_without_changing_legacy_decode() {
	let fixture = ImageFixture::new();
	let mut document: serde_json::Value =
		serde_json::from_slice(&std::fs::read(&fixture.path).unwrap()).unwrap();
	let set = serde_json::json!({"index": 1});
	let material = &mut document["materials"][0];
	material["pbrMetallicRoughness"]["metallicRoughnessTexture"] = set.clone();
	material["occlusionTexture"] = set.clone();
	material["emissiveTexture"] = set;
	material["emissiveFactor"] = serde_json::json!([0.2, 0.4, 0.6]);
	std::fs::write(&fixture.path, document.to_string()).unwrap();
	let mut resources = load_resources(&fixture.path).unwrap();
	resources.prepare_mesh_images(0).unwrap();
	let previous_budget = resources.budget;
	let legacy = resources.import_mesh(0).unwrap();
	assert_eq!(legacy[0].surface.emissive_factor, [0.; 3]);
	assert!(matches!(resources.images[2], ImageResource::Encoded(_)));

	let parts = resources.import_mesh_pbr(0, true).unwrap();
	assert_eq!(parts.len(), 2);
	assert_eq!(resources.budget, previous_budget - 4);
	assert!(matches!(resources.images[0], ImageResource::Encoded(_)));
	for (part, material) in parts {
		assert_eq!(part.mesh.indices(), legacy[0].mesh.indices());
		assert_eq!(material.source.emissive_factor, [0.2, 0.4, 0.6]);
		let color = material.images.base_color_srgb.unwrap();
		assert!(std::ptr::eq(
			color.pixels(),
			legacy[0]
				.material
				.base_color_image
				.as_ref()
				.unwrap()
				.pixels()
		));
		let packed = material.images.metallic_roughness_linear.unwrap();
		assert_eq!(packed.pixels(), &[4, 5, 6, 255]);
		assert!(std::ptr::eq(
			packed.pixels(),
			material.images.occlusion_linear.unwrap().pixels()
		));
		assert!(std::ptr::eq(
			packed.pixels(),
			material.images.emissive_srgb.unwrap().pixels()
		));
	}
}

#[test]
fn pbr_geometry_rejection_restores_new_image_cache_entries_and_budget() {
	let fixture = ImageFixture::new();
	let mut document: serde_json::Value =
		serde_json::from_slice(&std::fs::read(&fixture.path).unwrap()).unwrap();
	let mut bytes = geometry().remove(0).0;
	bytes[36..38].copy_from_slice(&3_u16.to_le_bytes());
	bytes.resize(68, 0);
	document["buffers"][0]["uri"] = serde_json::json!(format!(
		"data:application/octet-stream;base64,{}",
		base64::encode(bytes)
	));
	std::fs::write(&fixture.path, document.to_string()).unwrap();
	let mut resources = load_resources(&fixture.path).unwrap();
	let retained = resources.retained_bytes();
	let budget = resources.budget;
	let error = resources.import_mesh_pbr(0, false).err().unwrap();
	assert!(matches!(
		error,
		GltfLoaderError::IndexOutOfBounds {
			index: 3,
			vertex_count: 3
		}
	));
	assert!(
		resources
			.images
			.iter()
			.all(|image| matches!(image, ImageResource::Encoded(_)))
	);
	assert_eq!(resources.retained_bytes(), retained);
	assert_eq!(resources.budget, budget);
}

#[test]
fn selected_mesh_images_keep_indices_share_pixels_and_preserve_the_source_snapshot() {
	let fixture = ImageFixture::new();
	let mut resources = load_resources(&fixture.path).unwrap();
	assert!(
		resources
			.images
			.iter()
			.all(|image| matches!(image, ImageResource::Encoded(_)))
	);
	// Later mesh requests must still use the same bounded source snapshot.
	std::fs::remove_file(fixture.root.join("shared.png")).unwrap();
	std::fs::remove_file(fixture.root.join("later.png")).unwrap();
	resources.prepare_mesh_images(0).unwrap();
	assert!(matches!(resources.images[0], ImageResource::Encoded(_)));
	assert!(matches!(resources.images[1], ImageResource::Decoded(_)));
	assert!(matches!(resources.images[2], ImageResource::Encoded(_)));
	let first = resources.import_mesh(0).unwrap();
	let address = first[0]
		.material
		.base_color_image
		.as_ref()
		.unwrap()
		.pixels()
		.as_ptr();
	let budget = resources.budget;
	resources.prepare_mesh_images(1).unwrap();
	assert_eq!(
		resources.budget, budget,
		"shared images must not be charged again"
	);
	let second = resources.import_mesh(1).unwrap();
	assert_eq!(second[0].base_color_image_index, Some(1));
	assert_eq!(
		second[0]
			.material
			.base_color_image
			.as_ref()
			.unwrap()
			.pixels()
			.as_ptr(),
		address
	);
	resources.prepare_mesh_images(2).unwrap();
	let third = resources.import_mesh(2).unwrap();
	assert_eq!(third[1].base_color_image_index, Some(2));
	assert_eq!(
		third[1]
			.material
			.base_color_image
			.as_ref()
			.unwrap()
			.pixels(),
		&[4, 5, 6, 255]
	);
	drop(resources);
	drop(first);
	assert_eq!(
		second[0]
			.material
			.base_color_image
			.as_ref()
			.unwrap()
			.pixels()
			.as_ptr(),
		address
	);
}

#[test]
fn external_receipt_uses_captured_bytes_and_survives_decoding() {
	let fixture = ImageFixture::new();
	let mut original = load_resources(&fixture.path).unwrap();
	let receipt = original.pbr_external_fingerprint().unwrap();
	assert_eq!(receipt.len(), 64);
	image::RgbaImage::from_raw(1, 1, vec![8, 16, 32, 255])
		.unwrap()
		.save(fixture.root.join("shared.png"))
		.unwrap();
	let altered = load_resources(&fixture.path).unwrap();
	assert_eq!(original.source_fingerprint, altered.source_fingerprint);
	assert_ne!(
		altered.pbr_external_fingerprint().as_deref(),
		Some(receipt.as_str())
	);

	// References already captured by the old snapshot remain immutable.
	let result = original.import_mesh_pbr(0, false).unwrap();
	assert_eq!(
		result[0]
			.1
			.images
			.base_color_srgb
			.as_ref()
			.unwrap()
			.pixels(),
		&[1, 2, 3, 255]
	);
	assert_eq!(
		original.pbr_external_fingerprint().as_deref(),
		Some(receipt.as_str())
	);
}

#[test]
fn embedded_model_needs_no_sidecar_receipt() {
	let document = gltf::Gltf::from_slice(MODEL.as_bytes()).unwrap().document;
	let bytes = geometry().remove(0).0;
	let resources = build_resources(
		document,
		Some(bytes),
		"primary".into(),
		IMPORT_LIMIT,
		|_, _| panic!("embedded geometry must not read another resource"),
		&|| Ok(()),
	)
	.unwrap();
	assert_eq!(resources.pbr_external_fingerprint(), None);
}

#[test]
fn image_preparation_failure_preserves_cached_pixels_budget_and_retained_accounting() {
	let fixture = ImageFixture::new();
	std::fs::write(fixture.root.join("later.png"), b"invalid image").unwrap();
	let mut resources = load_resources(&fixture.path).unwrap();
	let bytes = resources.retained_bytes();
	let budget = resources.budget;
	assert!(resources.prepare_mesh_images(2).is_err());
	assert!(
		resources
			.images
			.iter()
			.all(|image| matches!(image, ImageResource::Encoded(_)))
	);
	assert_eq!(resources.budget, budget);
	assert_eq!(resources.retained_bytes(), bytes);
	resources.prepare_mesh_images(0).unwrap();
	let ImageResource::Decoded(image) = &resources.images[1] else {
		panic!("image was not decoded")
	};
	let address = image.pixels().as_ptr();
	let budget = resources.budget;
	let bytes = resources.retained_bytes();
	assert!(resources.prepare_mesh_images(2).is_err());
	assert_eq!(resources.budget, budget);
	assert_eq!(resources.retained_bytes(), bytes);
	let ImageResource::Decoded(image) = &resources.images[1] else {
		panic!("cached image was lost")
	};
	assert_eq!(image.pixels().as_ptr(), address);
}

#[test]
fn deferred_image_decode_enforces_remaining_budget_before_publishing() {
	let fixture = ImageFixture::new();
	let mut resources = load_resources(&fixture.path).unwrap();
	resources.budget = 3;
	let bytes = resources.retained_bytes();
	assert!(resources.prepare_mesh_images(0).is_err());
	assert_eq!(resources.budget, 3);
	assert_eq!(resources.retained_bytes(), bytes);
	assert!(matches!(resources.images[1], ImageResource::Encoded(_)));
}

#[test]
fn repeated_selected_image_is_decoded_and_charged_once() {
	let fixture = ImageFixture::new();
	let mut resources = load_resources(&fixture.path).unwrap();
	// Both primitives reference the same four-byte image.
	let budget = resources.budget;
	resources.prepare_mesh_images(0).unwrap();
	assert_eq!(resources.budget, budget - 4);
	assert!(matches!(resources.images[0], ImageResource::Encoded(_)));
	assert!(matches!(resources.images[1], ImageResource::Decoded(_)));
	assert!(matches!(resources.images[2], ImageResource::Encoded(_)));
	resources.prepare_mesh_images(0).unwrap();
	assert_eq!(resources.budget, budget - 4);
}

#[test]
fn selected_image_errors_follow_source_order_when_primitives_are_reversed() {
	let fixture = ImageFixture::new();
	let mut value: serde_json::Value =
		serde_json::from_slice(&std::fs::read(&fixture.path).unwrap()).unwrap();
	value["meshes"][2]["primitives"]
		.as_array_mut()
		.unwrap()
		.reverse();
	std::fs::write(&fixture.path, value.to_string()).unwrap();
	std::fs::write(fixture.root.join("shared.png"), b"unrecognized image").unwrap();
	std::fs::write(fixture.root.join("later.png"), b"\x89PNG\r\n\x1a\n").unwrap();
	let mut resources = load_resources(&fixture.path).unwrap();
	let first_error = resources.prepare_mesh_images(0).unwrap_err().to_string();
	let ImageResource::Encoded(later) = &resources.images[2] else {
		panic!("image should still be encoded")
	};
	let mut decode_budget = IMPORT_LIMIT;
	let later_error = decode_image(later, &mut decode_budget)
		.err()
		.unwrap()
		.to_string();
	assert_ne!(first_error, later_error);
	let budget = resources.budget;
	let bytes = resources.retained_bytes();
	assert_eq!(
		resources.prepare_mesh_images(2).unwrap_err().to_string(),
		first_error
	);
	assert_eq!(resources.budget, budget);
	assert_eq!(resources.retained_bytes(), bytes);
}

#[test]
fn public_first_mesh_ignores_unused_image_pixels_but_validates_their_references() {
	let fixture = ImageFixture::new();
	assert_eq!(load_first_mesh(&fixture.path).unwrap().len(), 2);
	let mut value: serde_json::Value =
		serde_json::from_slice(&std::fs::read(&fixture.path).unwrap()).unwrap();
	value["images"][0]["uri"] = serde_json::json!("file:///outside.png");
	std::fs::write(&fixture.path, value.to_string()).unwrap();
	assert!(matches!(
		load_first_mesh(&fixture.path),
		Err(GltfLoaderError::Resource(_))
	));
}
