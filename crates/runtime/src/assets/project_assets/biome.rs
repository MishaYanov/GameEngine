//! Stage the next immutable revision of an authored biome rule.

use bridge::biome_asset::{palette_dependencies, validate_palette_assets, verify_palette_files};
use engine_core::biome::BiomeRule;

use super::{AssetKind, Path, PreparedAssetRevisions};

/// Freeze the recipe and its exact typed model dependencies before publication.
pub fn prepare_biome_revision(
	asset_root: &Path,
	rule: &BiomeRule,
) -> Result<PreparedAssetRevisions, String> {
	rule.validate()?;
	let bytes = serde_json::to_vec(rule).map_err(|error| error.to_string())?;
	let mut prepared = PreparedAssetRevisions::new(asset_root)?;
	let entry = prepared.record(AssetKind::BiomeRule, palette_dependencies(rule), &bytes)?;
	let palette = validate_palette_assets(prepared.catalog(), &entry, rule)?;
	verify_palette_files(prepared.root(), &palette)?;
	prepared.push_validated(entry, bytes)?;
	Ok(prepared)
}

#[cfg(test)]
#[path = "../../../tests/unit/assets/biome_revisions.rs"]
mod tests;
