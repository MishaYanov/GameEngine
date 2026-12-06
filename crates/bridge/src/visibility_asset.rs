//! A bounded CPU snapshot of an authored opaque renderer mesh.

use std::path::Path;

use engine_core::asset_catalog::{AssetKind, PersistentAsset};
use gltf::{Semantic, material::AlphaMode, mesh::Mode};

use crate::{
	asset_io::verified_bytes, gltf_document, pbr_material::validate_probe_geometry_ranges,
};

const MAX_SOURCE_BYTES: usize = 64 * 1024 * 1024;
const MAX_TRIANGLES: usize = 4096;
const MAX_VERTICES: usize = MAX_TRIANGLES * 3;
const MAX_PARTS: usize = 128;

#[derive(Debug)]
pub struct OpaqueMeshPart {
	pub positions: Box<[[f32; 3]]>,
	pub indices: Box<[u32]>,
	pub double_sided: bool,
}

pub fn read_opaque_mesh(
	root: &Path,
	asset: &PersistentAsset,
	mesh: usize,
) -> Result<Vec<OpaqueMeshPart>, String> {
	if asset.kind != AssetKind::Model {
		return Err("Occluder asset must be a Model".into());
	}
	let bytes = verified_bytes(root, asset, MAX_SOURCE_BYTES, "Occluder")?;
	decode_opaque_mesh(&bytes, mesh)
}

pub fn decode_opaque_mesh(bytes: &[u8], mesh_index: usize) -> Result<Vec<OpaqueMeshPart>, String> {
	if bytes.len() > MAX_SOURCE_BYTES || !bytes.starts_with(b"glTF") {
		return Err("Occluder geometry requires a binary GLB within 64 MiB".into());
	}
	let document = gltf_document::parse(bytes).map_err(|error| error.to_string())?;
	let binary = document
		.blob
		.as_deref()
		.ok_or("Occluder GLB is missing its binary buffer")?;
	if document.skins().len() != 0
		|| document.buffers().len() != 1
		|| document.buffers().any(|buffer| {
			!matches!(buffer.source(), gltf::buffer::Source::Bin) || buffer.length() > binary.len()
		}) || document
		.images()
		.any(|image| !matches!(image.source(), gltf::image::Source::View { .. }))
	{
		return Err("Occluder requires a self-contained static GLB".into());
	}
	let mesh = document
		.meshes()
		.nth(mesh_index)
		.ok_or("Occluder GLB mesh index is missing")?;
	if !(1..=MAX_PARTS).contains(&mesh.primitives().len()) {
		return Err("An occluder requires one to 128 opaque mesh parts".into());
	}
	let mut remaining_vertices = MAX_VERTICES;
	let mut remaining_indices = MAX_TRIANGLES * 3;
	let buffer = |index| (index == 0).then_some(binary);
	mesh.primitives()
		.map(|primitive| {
			let material = primitive.material();
			if primitive.mode() != Mode::Triangles
				|| material.alpha_mode() != AlphaMode::Opaque
				|| primitive.morph_targets().next().is_some()
			{
				return Err("Occluder parts must be opaque static triangles".into());
			}
			let vertex_count = primitive
				.get(&Semantic::Positions)
				.ok_or("Occluder mesh needs positions")?
				.count();
			let index_accessor = primitive.indices();
			let index_count = index_accessor
				.as_ref()
				.map_or(vertex_count, |accessor| accessor.count());
			if vertex_count == 0 || index_count == 0 || !index_count.is_multiple_of(3) {
				return Err("Occluder mesh requires complete triangles".into());
			}
			remaining_vertices = remaining_vertices
				.checked_sub(vertex_count)
				.ok_or("Occluder exceeds its vertex budget")?;
			remaining_indices = remaining_indices
				.checked_sub(index_count)
				.ok_or("Occluder exceeds 4096 triangles")?;
			validate_probe_geometry_ranges(&primitive, buffer)?;
			let reader = primitive.reader(|buffer_ref| buffer(buffer_ref.index()));
			let positions: Box<[_]> = reader
				.read_positions()
				.ok_or("Occluder positions are unreadable")?
				.collect();
			let indices: Box<[_]> = if index_accessor.is_some() {
				reader
					.read_indices()
					.ok_or("Occluder indices are unreadable")?
					.into_u32()
					.collect()
			} else {
				(0..vertex_count as u32).collect()
			};
			if positions.len() != vertex_count
				|| indices.len() != index_count
				|| positions
					.iter()
					.flatten()
					.any(|coordinate| !coordinate.is_finite())
				|| indices.iter().any(|index| *index as usize >= vertex_count)
			{
				return Err("Occluder mesh has invalid positions or indices".into());
			}
			Ok(OpaqueMeshPart {
				positions,
				indices,
				double_sided: material.double_sided(),
			})
		})
		.collect()
}
