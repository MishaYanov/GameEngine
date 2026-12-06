//! Resolve the linear red-channel mask used by authored material weathering.

use std::path::Path;

use engine_core::asset_catalog::{AssetCatalog, AssetId, PersistentAsset};

use crate::{
	asset_io::{is_bounded_png_texture, verified_bytes},
	input_actions::canonical_root,
	particle_sprite::{self, MAX_SPRITE_BYTES, SpriteImage},
};

pub fn entry<'a>(catalog: &'a AssetCatalog, id: &AssetId) -> Result<&'a PersistentAsset, String> {
	catalog
		.by_id(id)
		.filter(|asset| is_bounded_png_texture(asset, MAX_SPRITE_BYTES))
		.ok_or_else(|| {
			format!(
				"Weathering mask {} must be a catalogued PNG Texture within 4 MiB",
				id.as_str()
			)
		})
}

/// Capture the checked PNG and its decoded pixels in the same read.
pub fn read(root: &Path, asset: &PersistentAsset) -> Result<(Vec<u8>, SpriteImage), String> {
	asset.validate()?;
	if !is_bounded_png_texture(asset, MAX_SPRITE_BYTES) {
		return Err("Weathering requires a self-contained PNG Texture within 4 MiB".into());
	}
	let bytes = verified_bytes(
		&canonical_root(root)?,
		asset,
		MAX_SPRITE_BYTES,
		"Weathering mask",
	)?;
	let image = particle_sprite::decode(&bytes)
		.map_err(|error| format!("Invalid weathering mask {:?}: {error}", asset.path))?;
	Ok((bytes, image))
}
