//! Prepare the next immutable water recipe and its typed surface dependency.

use bridge::water_asset::{read_pattern_revision, validate_pattern_asset};
use engine_core::water::WaterRecipe;

use super::{AssetKind, Path, PreparedAssetRevisions};

/// Validate the geometry and pattern before making the recipe eligible for publication.
pub fn prepare_water_revision(
	asset_root: &Path,
	recipe: &WaterRecipe,
) -> Result<PreparedAssetRevisions, String> {
	recipe.geometry()?;
	let bytes = serde_json::to_vec(recipe).map_err(|error| error.to_string())?;
	let mut prepared = PreparedAssetRevisions::new(asset_root)?;
	let dependencies = recipe.surface_pattern.as_slice().to_vec();
	let entry = prepared.record(AssetKind::WaterRecipe, dependencies, &bytes)?;
	if let Some(pattern) = validate_pattern_asset(prepared.catalog(), &entry, recipe)? {
		read_pattern_revision(prepared.root(), pattern)?;
	}
	prepared.push_validated(entry, bytes)?;
	Ok(prepared)
}
