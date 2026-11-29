//! Resolve game UI assets within the project and verify their catalog revision.

use crate::{
	asset_io::{contained_file, read_bounded},
	input_actions::{canonical_root, read_catalog},
};
pub use engine_core::ui_document::{UiDocument, UiRect};
use engine_core::{
	asset_catalog::{AssetCatalog, AssetId, AssetKind, PersistentAsset},
	ui_document::MAX_BYTES,
};
use sha2::{Digest, Sha256};
use std::path::Path;

pub fn load_project(root: &Path, id: &AssetId) -> Result<(PersistentAsset, UiDocument), String> {
	let root = canonical_root(root)?;
	let catalog = read_catalog(&root)?;
	let asset = catalog
		.by_id(id)
		.filter(|asset| asset.kind == AssetKind::UiDocument)
		.ok_or_else(|| format!("Missing UI document {}", id.as_str()))?;
	asset.validate()?;
	let bytes = read_bounded(&contained_file(&root, &asset.path)?, MAX_BYTES)?;
	if bytes.len() as u64 != asset.bytes
		|| format!("{:x}", Sha256::digest(&bytes)) != asset.fingerprint
	{
		return Err(format!(
			"UI document {:?} changed outside the catalog",
			asset.path
		));
	}
	let document = UiDocument::from_json(&bytes)?;
	validate_assets(&catalog, &document)?;
	Ok((asset.clone(), document))
}

pub fn validate_assets(catalog: &AssetCatalog, document: &UiDocument) -> Result<(), String> {
	for widget in &document.widgets {
		for (id, kind) in widget
			.image
			.iter()
			.map(|id| (id, AssetKind::Texture))
			.chain(widget.script.iter().map(|id| (id, AssetKind::RustScript)))
		{
			if catalog.by_id(id).is_none_or(|asset| asset.kind != kind) {
				return Err(format!(
					"Widget {:?} refers to a missing {kind:?} asset {}",
					widget.id,
					id.as_str()
				));
			}
		}
	}
	Ok(())
}
