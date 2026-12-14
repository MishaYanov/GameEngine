//! Evidence supplied by a validated glTF model for persistent mesh identities.
use std::{
	collections::{HashMap, HashSet},
	path::Path,
};

use engine_core::asset_catalog::{MeshIdentity, MeshSignature, MeshSubassetId, PersistentAsset};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::{MAX_SOURCE, asset_path, fingerprint, read};
use crate::assets::gltf_loader::{self, ImportedPrimitive};

#[derive(Deserialize)]
struct MeshDocument {
	#[serde(default)]
	meshes: Vec<MeshExtras>,
}

#[derive(Deserialize)]
struct MeshExtras {
	#[serde(default)]
	extras: serde_json::Value,
}

/// A Character reimport must preserve the IDs exposed to saved animation settings.
pub(super) fn check_character_reimport(
	root: &Path,
	previous: &PersistentAsset,
	bytes: &[u8],
) -> Result<(), String> {
	let path = asset_path(root, &previous.path, true)?;
	let old_bytes = read(&path, MAX_SOURCE)?;
	if fingerprint(&old_bytes) != previous.fingerprint {
		return Err("The current model changed on disk before reimport".into());
	}
	if let Ok(old) = bridge::animation_asset::decode(&old_bytes)
		&& old.character.is_some()
	{
		let candidate = bridge::animation_asset::decode(bytes)
			.map_err(|error| format!("Invalid Character reimport: {error}"))?;
		candidate.require_compatible_character(&old)?;
	}
	Ok(())
}

pub(super) fn signatures(
	path: &Path,
	asset_root: &Path,
	self_contained: bool,
) -> Result<Vec<MeshSignature>, String> {
	let bytes = read(path, MAX_SOURCE)?;
	if self_contained {
		return embedded_glb_signatures(&bytes, false);
	}
	let (parsed, source_keys) = parse_model(&bytes, false)?;
	validate_skin(&parsed, &bytes)?;
	let resources =
		gltf_loader::load_resources_in_root(path, asset_root).map_err(|error| error.to_string())?;
	collect_signatures(resources, source_keys)
}

/// Derive mesh identities from the very bytes whose digest will be published.
pub(super) fn embedded_glb_signatures(
	bytes: &[u8],
	static_only: bool,
) -> Result<Vec<MeshSignature>, String> {
	let (parsed, source_keys) = parse_model(bytes, true)?;
	if static_only && (parsed.animations().next().is_some() || parsed.skins().next().is_some()) {
		return Err("Static GLB packs do not accept skins or animations".into());
	}
	validate_skin(&parsed, bytes)?;
	let resources =
		gltf_loader::load_embedded_resources(parsed, bytes).map_err(|error| error.to_string())?;
	collect_signatures(resources, source_keys)
}

fn parse_model(
	bytes: &[u8],
	self_contained: bool,
) -> Result<(gltf::Gltf, Vec<Option<String>>), String> {
	if self_contained && !bytes.starts_with(b"glTF") {
		return Err("External imports require a binary .glb file".into());
	}
	let mut budget = crate::assets::import_budget::ImportBudget::new(None);
	let binary = bytes
		.starts_with(b"glTF")
		.then(|| gltf::binary::Glb::from_slice(bytes))
		.transpose()
		.map_err(|error| error.to_string())?;
	let json = binary.as_ref().map_or(bytes, |binary| binary.json.as_ref());
	budget
		.preflight_json(json)
		.map_err(|error| error.to_string())?;
	let source_keys = source_keys(json)?;
	let parsed = bridge::gltf_document::parse(bytes).map_err(|error| error.to_string())?;
	if self_contained
		&& (parsed.buffers().any(
			|b| matches!(b.source(),gltf::buffer::Source::Uri(uri) if !uri.starts_with("data:")),
		) || parsed.images().any(
			|i| matches!(i.source(),gltf::image::Source::Uri{uri,..} if !uri.starts_with("data:")),
		)) {
		return Err("External GLB imports must embed their buffers and images".into());
	}
	let mesh_count = parsed.meshes().len();
	if mesh_count == 0 || mesh_count > 10_000 || source_keys.len() != mesh_count {
		return Err("Model requires 1–10000 meshes with matching metadata".into());
	}
	gltf_loader::preflight_meshes(&parsed.document, parsed.meshes().map(|mesh| mesh.index()))
		.map_err(|error| error.to_string())?;
	Ok((parsed, source_keys))
}

fn validate_skin(parsed: &gltf::Gltf, bytes: &[u8]) -> Result<(), String> {
	if parsed.skins().len() > 0 {
		// The shared CPU decoder owns skin and clip validation.
		bridge::animation_asset::decode(bytes)?;
	}
	Ok(())
}

fn collect_signatures(
	mut resources: gltf_loader::Resources,
	source_keys: Vec<Option<String>>,
) -> Result<Vec<MeshSignature>, String> {
	if resources.geometry().0.meshes().len() != source_keys.len() {
		return Err("Model mesh list changed while preparing the import".into());
	}
	// Validate all images and geometry before the candidate enters the catalog.
	resources
		.prepare_all_images()
		.map_err(|error| error.to_string())?;
	let mut meshes = Vec::with_capacity(source_keys.len());
	for (mesh, source_key) in resources.geometry().0.meshes().zip(source_keys) {
		let parts = resources
			.import_mesh(mesh.index())
			.map_err(|error| error.to_string())?;
		meshes.push(MeshSignature {
			index: mesh.index(),
			name: mesh.name().unwrap_or("Mesh").to_owned(),
			primitives: mesh.primitives().len(),
			identity: Some(MeshIdentity {
				id: MeshSubassetId::generate(),
				geometry_sha256: geometry_digest(&parts),
				source_key,
			}),
		});
	}
	Ok(meshes)
}

/// Populate missing evidence from the existing, still-fingerprinted source
/// without writing it or altering legacy path/index references.
pub(super) fn hydrate_legacy_meshes(
	asset_root: &Path,
	asset: &mut PersistentAsset,
) -> Result<(), String> {
	if asset.meshes.is_empty() || asset.meshes.iter().all(|mesh| mesh.identity.is_some()) {
		return Ok(());
	}
	let path = asset_path(asset_root, &asset.path, true)?;
	let bytes = read(&path, MAX_SOURCE)?;
	if fingerprint(&bytes) != asset.fingerprint {
		return Err(format!(
			"Cannot establish mesh identities for {} because its source changed outside the catalog",
			asset.path
		));
	}
	let inspected = signatures(&path, asset_root, false)?
		.into_iter()
		.map(|mesh| (mesh.index, mesh))
		.collect::<HashMap<_, _>>();
	if read(&path, MAX_SOURCE)? != bytes {
		return Err(format!(
			"Model {} changed while its mesh identities were inspected",
			asset.path
		));
	}
	for mesh in &mut asset.meshes {
		if mesh.identity.is_some() {
			continue;
		}
		let original = inspected
			.get(&mesh.index)
			.filter(|original| original.name == mesh.name && original.primitives == mesh.primitives)
			.ok_or_else(|| {
				format!(
					"Catalog mesh {} in {} no longer matches its source",
					mesh.index, asset.path
				)
			})?;
		mesh.identity.clone_from(&original.identity);
	}
	asset.validate()
}

fn source_keys(json: &[u8]) -> Result<Vec<Option<String>>, String> {
	let document: MeshDocument = serde_json::from_slice(json).map_err(|error| error.to_string())?;
	let mut keys = HashSet::new();
	document
		.meshes
		.into_iter()
		.enumerate()
		.map(|(index, mesh)| {
			let Some(key) = mesh.extras.get("game_engine_mesh_id") else {
				return Ok(None);
			};
			let key = key
				.as_str()
				.filter(|key| {
					!key.is_empty()
						&& key.len() <= 128
						&& key
							.bytes()
							.all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
				})
				.ok_or_else(|| format!("Mesh {index} has an invalid extras.game_engine_mesh_id"))?;
			if !keys.insert(key.to_owned()) {
				return Err(format!(
					"Mesh {index} duplicates extras.game_engine_mesh_id={key}"
				));
			}
			Ok(Some(key.to_owned()))
		})
		.collect()
}

fn geometry_digest(parts: &[ImportedPrimitive]) -> String {
	let mut hash = Sha256::new();
	hash.update(b"engine-mesh-geometry-v1");
	hash.update((parts.len() as u64).to_le_bytes());
	for part in parts {
		let vertices = part.mesh.vertices();
		let indices = part.mesh.indices();
		hash.update((vertices.len() as u64).to_le_bytes());
		for vertex in vertices {
			for value in vertex
				.position
				.into_iter()
				.chain(vertex.uv)
				.chain(vertex.normal)
			{
				hash.update(value.to_le_bytes());
			}
		}
		hash.update((indices.len() as u64).to_le_bytes());
		for &index in indices {
			hash.update(index.to_le_bytes());
		}
	}
	format!("{:x}", hash.finalize())
}
