//! Parse glTF while validating raw position references before typed metadata.

use std::fmt::{self, Display, Formatter};

use gltf::json::{Root, mesh::Semantic, validation::Checked};

#[derive(Debug)]
pub enum GltfDocumentError {
	Import(gltf::Error),
	Rejected(String),
}

impl Display for GltfDocumentError {
	fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
		match self {
			Self::Import(error) => Display::fmt(error, formatter),
			Self::Rejected(error) => formatter.write_str(error),
		}
	}
}

impl std::error::Error for GltfDocumentError {
	fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
		match self {
			Self::Import(error) => Some(error),
			Self::Rejected(_) => None,
		}
	}
}

/// Parse ordinary JSON glTF and binary GLB using the dependency's full schema
/// validation after establishing the position accessor invariant it needs.
pub fn parse(bytes: &[u8]) -> Result<gltf::Gltf, GltfDocumentError> {
	parse_checked(bytes, || Ok(()))
}

pub fn parse_checked(
	bytes: &[u8],
	mut checkpoint: impl FnMut() -> Result<(), String>,
) -> Result<gltf::Gltf, GltfDocumentError> {
	let gltf::Gltf { document, blob } =
		gltf::Gltf::from_slice_without_validation(bytes).map_err(GltfDocumentError::Import)?;
	let raw = document.into_json();
	check_positions(&raw, &mut checkpoint).map_err(GltfDocumentError::Rejected)?;
	let document = gltf::Document::from_json(raw).map_err(GltfDocumentError::Import)?;
	Ok(gltf::Gltf { document, blob })
}

fn check_positions(
	raw: &Root,
	checkpoint: &mut impl FnMut() -> Result<(), String>,
) -> Result<(), String> {
	let position = Checked::Valid(Semantic::Positions);
	for (mesh_index, mesh) in raw.meshes.iter().enumerate() {
		for (primitive_index, primitive) in mesh.primitives.iter().enumerate() {
			checkpoint()?;
			let Some(index) = primitive.attributes.get(&position) else {
				// The ordinary schema validator reports POSITION when required.
				continue;
			};
			// The dependency's validation hook reads POSITION by raw index.
			let accessor = raw.accessors.get(index.value()).ok_or_else(|| {
				format!("mesh {mesh_index}, primitive {primitive_index}: missing POSITION accessor")
			})?;
			for bounds in [&accessor.min, &accessor.max].into_iter().flatten() {
				if !bounds.as_array().is_some_and(|values| {
					values.len() == 3 && values.iter().all(|value| value.is_number())
				}) {
					return Err(format!(
						"mesh {mesh_index}, primitive {primitive_index}: POSITION bounds need three numbers"
					));
				}
			}
		}
	}
	Ok(())
}

#[cfg(test)]
mod tests {
	use super::*;

	const TRIANGLE: &[u8] = br#"{
		"asset": {"version":"2.0"},
		"buffers": [{"byteLength":36,"uri":"model.bin"}],
		"bufferViews": [{"buffer":0,"byteLength":36}],
		"accessors": [{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3",
			"min":[0,0,0],"max":[1,1,0]}],
		"meshes": [{"primitives":[{"attributes":{"POSITION":0}}]}]
	}"#;

	#[test]
	fn normal_geometry_preserves_the_schema_and_checks_for_cancellation() {
		let model = parse(TRIANGLE).unwrap();
		assert_eq!(model.document.accessors().len(), 1);
		assert!(model.blob.is_none());
		assert!(
			matches!(parse_checked(TRIANGLE, || Err("interrupted".into())),
			Err(GltfDocumentError::Rejected(reason)) if reason == "interrupted")
		);
	}

	#[test]
	fn incomplete_position_bounds_report_the_primitive() {
		let text = std::str::from_utf8(TRIANGLE)
			.unwrap()
			.replace("[1,1,0]", "[1,1]");
		let error = parse(text.as_bytes()).err().unwrap();
		assert!(
			error
				.to_string()
				.contains("mesh 0, primitive 0: POSITION bounds")
		);
	}
}
