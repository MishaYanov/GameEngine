use super::{
	AssetId, AssetKind, PreparedAssetChange, input_actions::prepare_typed_asset_with_dependencies,
};
use engine_core::ui_document::{MAX_BYTES, SUFFIX, UiDocument};
use std::path::Path;

pub fn prepare_ui_document(
	root: &Path,
	destination: &str,
	previous: Option<(&AssetId, &str)>,
	document: &UiDocument,
) -> Result<PreparedAssetChange, String> {
	if !destination.ends_with(SUFFIX) {
		return Err("UI documents use .ui.json".into());
	}
	let bytes = document.to_json()?.into_bytes();
	let catalog = super::load_catalog(root)?;
	bridge::ui_document::validate_assets(&catalog, document)?;
	prepare_typed_asset_with_dependencies(
		root,
		destination,
		previous,
		bytes,
		(AssetKind::UiDocument, MAX_BYTES),
		document.assets().into_iter().cloned().collect(),
	)
}
