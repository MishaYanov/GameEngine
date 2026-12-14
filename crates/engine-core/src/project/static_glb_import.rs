use crate::scene_data::validate_model_path;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const MAX_PRESETS: usize = 32;
const MAX_NAME_CHARS: usize = 64;
const MAX_PREFIX_BYTES: usize = 32;

/// Reusable destination and naming settings for the editor's static GLB pack importer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StaticGlbImportPreset {
	pub name: String,
	pub destination_folder: String,
	pub name_prefix: String,
}

pub(super) fn validate_presets(presets: &[StaticGlbImportPreset]) -> Result<(), String> {
	if presets.len() > MAX_PRESETS {
		return Err(format!(
			"A project can store up to {MAX_PRESETS} static GLB import presets"
		));
	}
	let mut names = HashSet::with_capacity(presets.len());
	for preset in presets {
		if preset.name.is_empty()
			|| preset.name != preset.name.trim()
			|| preset.name.chars().count() > MAX_NAME_CHARS
			|| preset.name.chars().any(char::is_control)
		{
			return Err(format!(
				"Static GLB import preset names require 1–{MAX_NAME_CHARS} characters without surrounding whitespace or control characters"
			));
		}
		if !names.insert(preset.name.to_lowercase()) {
			return Err(format!(
				"Duplicate static GLB import preset name {:?}",
				preset.name
			));
		}
		validate_static_glb_import_settings(&preset.destination_folder, &preset.name_prefix)
			.map_err(|error| format!("Static GLB import preset {:?}: {error}", preset.name))?;
	}
	Ok(())
}

/// The importer checks the actual destination directory during pack review.
pub fn validate_static_glb_import_settings(folder: &str, prefix: &str) -> Result<(), String> {
	if !folder.is_empty() {
		validate_model_path(folder)?;
	}
	if prefix.len() > MAX_PREFIX_BYTES
		|| !prefix
			.bytes()
			.all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
	{
		return Err(
			"Name prefix supports up to 32 letters, numbers, underscores or hyphens".into(),
		);
	}
	Ok(())
}
