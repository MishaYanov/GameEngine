use super::{
	AssetId, AssetKind, PreparedAssetChange, input_actions::prepare_typed_asset_with_dependencies,
};
use engine_core::material::definition::{MAX_BYTES, MaterialDefinition, SUFFIX};
use std::path::Path;

pub fn prepare_material(
	root: &Path,
	destination: &str,
	previous: Option<(&AssetId, &str)>,
	definition: &MaterialDefinition,
) -> Result<PreparedAssetChange, String> {
	if !destination.to_ascii_lowercase().ends_with(SUFFIX) {
		return Err("Material assets use .material.json".into());
	}
	let prepared = prepare_typed_asset_with_dependencies(
		root,
		destination,
		previous,
		definition.to_json()?.into_bytes(),
		(AssetKind::Material, MAX_BYTES),
		definition.texture_dependencies(),
	)?;
	bridge::material_asset::verify_textures(root, &prepared.catalog, &prepared.asset.dependencies)?;
	Ok(prepared)
}

/// The catalog is already pinned at publication. Recheck each image's bytes
/// under the same lock, without decoding the reviewed PNG again.
pub(super) fn check_texture_revisions(prepared: &PreparedAssetChange) -> Result<(), String> {
	for id in &prepared.asset.dependencies {
		let texture = bridge::material_asset::texture_entry(&prepared.catalog, id)?;
		let path = super::asset_path(&prepared.root, &texture.path, true)?;
		let bytes = super::read(&path, texture.bytes as usize)?;
		if bytes.len() as u64 != texture.bytes || super::fingerprint(&bytes) != texture.fingerprint
		{
			return Err(format!(
				"Material texture {:?} changed before publication",
				texture.path
			));
		}
	}
	Ok(())
}
