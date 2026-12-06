use serde_json::{Value, json};

use super::*;

fn document(material: Option<Value>) -> gltf::json::Root {
	let mut data = json!({
		"asset": {"version": "2.0"},
		"buffers": [{"byteLength": 84}],
		"bufferViews": [
			{"buffer": 0, "byteOffset": 0, "byteLength": 36},
			{"buffer": 0, "byteOffset": 36, "byteLength": 24},
			{"buffer": 0, "byteOffset": 60, "byteLength": 24}
		],
		"accessors": [
			{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3",
				"min": [0, 0, 0], "max": [1, 1, 0]},
			{"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC2"},
			{"bufferView": 2, "componentType": 5126, "count": 3, "type": "VEC2"}
		],
		"images": [{"uri": "color.png"}, {"uri": "surface.png"}, {"uri": "normal.png"}],
		"textures": [{"source": 0}, {"source": 1}, {"source": 2}],
		"meshes": [{"primitives": [{"attributes": {"POSITION": 0, "TEXCOORD_0": 1, "TEXCOORD_1": 2}}]}]
	});
	if let Some(material) = material {
		data["materials"] = json!([material]);
		data["meshes"][0]["primitives"][0]["material"] = json!(0);
	}
	serde_json::from_value(data).unwrap()
}

fn textured_material() -> Value {
	json!({
		"alphaMode": "MASK", "doubleSided": true,
		"pbrMetallicRoughness": {
			"baseColorFactor": [0.5, 0.4, 0.3, 0.9], "baseColorTexture": {"index": 0, "texCoord": 1},
			"metallicFactor": 0.7, "roughnessFactor": 0.0,
			"metallicRoughnessTexture": {"index": 1, "texCoord": 1}
		},
		"occlusionTexture": {"index": 1, "texCoord": 1, "strength": 0.4},
		"emissiveTexture": {"index": 0, "texCoord": 1}, "emissiveFactor": [0.02, 0.2, 1.0],
		"normalTexture": {"index": 2, "texCoord": 0, "scale": 0.65}
	})
}

fn primitive(document: &gltf::Document) -> gltf::Primitive<'_> {
	document
		.meshes()
		.next()
		.unwrap()
		.primitives()
		.next()
		.unwrap()
}

#[test]
fn packed_data_declares_independent_normal_uv_and_primary_material_uv() {
	let document = gltf::Document::from_json(document(Some(textured_material()))).unwrap();
	let primitive = primitive(&document);
	let source = inspect_primitive(&primitive, 0, true).unwrap();
	assert_eq!(source.primary_uv_set, 1);
	assert_eq!(source.normal_uv_set, Some(0));
	assert_eq!(source.image_indices().collect::<Vec<_>>(), [0, 2, 1, 1, 0]);
	let buffer = [0; 84];
	validate_uv_ranges(&primitive, &source, |index| {
		(index == 0).then_some(buffer.as_slice())
	})
	.unwrap();
	assert_eq!(source.alpha_cutoff, Some(0.5));
	assert!(source.double_sided);
	assert_eq!(source.base_color_factor, [0.5, 0.4, 0.3, 0.9]);
	assert_eq!(source.metallic_factor, 0.7);
	assert_eq!(source.roughness_factor, 0.0);
	assert_eq!(source.occlusion_strength, 0.4);
	assert_eq!(source.emissive_factor, [0.02, 0.2, 1.0]);
	assert_eq!(source.normal_scale, 0.65);
}

#[test]
fn mesh_preflight_charges_logical_accessors_for_each_primitive() {
	let mut raw = document(Some(textured_material()));
	let repeated = raw.meshes[0].primitives[0].clone();
	raw.meshes[0].primitives.push(repeated);
	let model = gltf::Document::from_json(raw).unwrap();
	let mesh = model.meshes().next().unwrap();
	// Each primitive has three positions, three generated indices and two
	// distinct UV sets with three entries each.
	assert_eq!(preflight_mesh(&mesh).unwrap(), 24);
	assert_eq!(preflight_mesh_with_limit(&mesh, 24).unwrap(), 24);
	assert!(
		preflight_mesh_with_limit(&mesh, 23)
			.unwrap_err()
			.contains("validation budget")
	);
}

#[test]
fn texture_wrap_modes_must_match_the_repeat_pbr_sampler() {
	let mut raw = document(Some(textured_material()));
	raw.samplers
		.push(serde_json::from_value(json!({"wrapT": 33071})).unwrap());
	raw.textures[1].sampler = Some(gltf::json::Index::new(0));
	let model = gltf::Document::from_json(raw).unwrap();
	let diagnostic = inspect_primitive(&primitive(&model), 0, false)
		.err()
		.unwrap();
	assert!(diagnostic.contains("metallic-roughness texture requires REPEAT"));
}

#[test]
fn omitted_material_uses_gltf_defaults_and_needs_no_primary_uv() {
	let mut raw = document(None);
	raw.meshes[0].primitives[0]
		.attributes
		.retain(|semantic, _| {
			matches!(
				semantic,
				gltf::json::validation::Checked::Valid(gltf::json::mesh::Semantic::Positions)
			)
		});
	let document = gltf::Document::from_json(raw).unwrap();
	let primitive = primitive(&document);
	let source = inspect_primitive(&primitive, 0, false).unwrap();
	assert_eq!(source.base_color_factor, [1.0; 4]);
	assert_eq!(source.metallic_factor, 1.0);
	assert_eq!(source.roughness_factor, 1.0);
	assert_eq!(source.emissive_factor, [0.0; 3]);
	assert_eq!(source.normal_scale, 1.0);
	assert_eq!(source.occlusion_strength, 1.0);
	assert_eq!(source.alpha_cutoff, None);
	assert!(!source.double_sided);
	assert_eq!(source.primary_uv_set, 0);
	assert_eq!(source.normal_uv_set, None);
	assert_eq!(source.image_indices().count(), 0);
	let error = inspect_primitive(&primitive, 0, true)
		.err()
		.unwrap()
		.to_string();
	assert!(error.contains("requires TEXCOORD_0"));
}

#[test]
fn incompatible_materials_report_the_specific_opt_in_requirement() {
	for (material, diagnostic) in [
		(json!({"alphaMode": "BLEND"}), "BLEND is unsupported"),
		(
			json!({"alphaMode": "MASK", "alphaCutoff": -0.1}),
			"alpha cutoff",
		),
		(
			json!({"occlusionTexture": {"index": 0, "texCoord": 1}}),
			"occlusion texture uses TEXCOORD_1",
		),
		(
			json!({"normalTexture": {"index": 0, "texCoord": 2}}),
			"requires TEXCOORD_2",
		),
		(
			json!({"pbrMetallicRoughness": {"roughnessFactor": 1.3}}),
			"roughness",
		),
	] {
		let document = gltf::Document::from_json(document(Some(material))).unwrap();
		let error = inspect_primitive(&primitive(&document), 0, false)
			.err()
			.unwrap()
			.to_string();
		assert!(error.contains(diagnostic), "{error}");
	}
}

#[test]
fn texture_coordinate_ranges_are_checked_for_primary_and_independent_normal() {
	let mut raw = document(Some(textured_material()));
	raw.buffer_views[1].byte_length.0 = 23;
	let document = gltf::Document::from_json(raw).unwrap();
	let primitive = primitive(&document);
	let source = inspect_primitive(&primitive, 0, true).unwrap();
	let buffer = [0; 84];
	let error = validate_uv_ranges(&primitive, &source, |index| {
		(index == 0).then_some(buffer.as_slice())
	})
	.err()
	.unwrap()
	.to_string();
	assert!(error.contains("TEXCOORD_0: accessor exceeds its buffer view"));
	let buffer = [0; 83];
	let error = validate_uv_ranges(&primitive, &source, |index| {
		(index == 0).then_some(buffer.as_slice())
	})
	.err()
	.unwrap()
	.to_string();
	assert!(error.contains("TEXCOORD_1: buffer view exceeds"));
}

#[test]
fn valid_uv_byte_ranges_do_not_admit_nonfinite_samples() {
	let document = gltf::Document::from_json(document(Some(textured_material()))).unwrap();
	let primitive = primitive(&document);
	let source = inspect_primitive(&primitive, 0, true).unwrap();
	let mut buffer = [0; 84];
	buffer[76..80].copy_from_slice(&f32::NAN.to_le_bytes());
	let error = validate_uv_ranges(&primitive, &source, |index| {
		(index == 0).then_some(buffer.as_slice())
	})
	.unwrap_err();
	assert!(error.contains("TEXCOORD_1 must contain finite coordinates"));
}

#[test]
fn geometry_range_is_checked_before_the_position_reader() {
	let mut raw = document(None);
	raw.buffer_views[0].byte_length.0 = 35;
	let document = gltf::Document::from_json(raw).unwrap();
	let primitive = primitive(&document);
	let source = inspect_primitive(&primitive, 0, false).unwrap();
	let buffer = [0; 84];
	let error = validate_geometry_ranges(&primitive, &source, |index| {
		(index == 0).then_some(buffer.as_slice())
	})
	.unwrap_err();
	assert!(error.contains("POSITION: accessor exceeds its buffer view"));
}

#[test]
fn sparse_uvs_check_values_and_reject_out_of_range_or_repeated_indices() {
	let mut raw = document(Some(textured_material()));
	raw.buffer_views.push(
		serde_json::from_value(json!({"buffer": 0, "byteOffset": 84, "byteLength": 2})).unwrap(),
	);
	raw.buffer_views.push(
		serde_json::from_value(json!({"buffer": 0, "byteOffset": 88, "byteLength": 16})).unwrap(),
	);
	raw.buffers[0].byte_length.0 = 104;
	raw.accessors[2].buffer_view = None;
	raw.accessors[2].sparse = Some(
		serde_json::from_value(json!({"count": 2,
		"indices": {"bufferView": 3, "componentType": 5121}, "values": {"bufferView": 4}}))
		.unwrap(),
	);
	let document = gltf::Document::from_json(raw).unwrap();
	let primitive = primitive(&document);
	let source = inspect_primitive(&primitive, 0, true).unwrap();
	let mut buffers = [0; 104];
	buffers[85] = 2;
	assert!(
		validate_uv_ranges(&primitive, &source, |index| (index == 0)
			.then_some(buffers.as_slice()))
		.is_ok()
	);
	for bad in [0, 3] {
		buffers[85] = bad;
		assert!(
			validate_uv_ranges(&primitive, &source, |index| (index == 0)
				.then_some(buffers.as_slice()))
			.err()
			.unwrap()
			.to_string()
			.contains("sparse indices")
		);
	}
}
