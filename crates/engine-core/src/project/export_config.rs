//! Portable standalone packaging settings. Paths are relative to project.json.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectExportConfig {
	/// A prebuilt native executable for the exporting platform. Omit for stock Player.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub host: Option<String>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub runtime_files: Vec<RuntimeExportFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeExportFile {
	pub source: String,
	pub destination: String,
}

impl ProjectExportConfig {
	pub fn validate(&self) -> Result<(), String> {
		if let Some(host) = &self.host {
			validate_path(host)?;
		}
		if self.runtime_files.len() > 256 {
			return Err("Export supports at most 256 additional runtime files".into());
		}
		let mut destinations = vec![
			"project.json",
			"project-name.txt",
			"README.txt",
			"export-receipt.json",
			"game.exe",
			"game",
		];
		for file in &self.runtime_files {
			validate_path(&file.source)?;
			validate_path(&file.destination)?;
			let destination = &file.destination;
			let top = destination.split('/').next().unwrap();
			if (top.eq_ignore_ascii_case("assets") && (top != "assets" || destination == "assets"))
				|| destinations
					.iter()
					.any(|prior| paths_overlap(prior, destination))
			{
				return Err(format!(
					"Export destination {} collides with a package path",
					file.destination
				));
			}
			destinations.push(destination);
		}
		Ok(())
	}
}

fn paths_overlap(left: &str, right: &str) -> bool {
	let mut left = left.split('/');
	let mut right = right.split('/');
	loop {
		match (left.next(), right.next()) {
			(Some(a), Some(b)) if a == b => continue,
			(Some(a), Some(b)) => return a.eq_ignore_ascii_case(b),
			_ => return true,
		}
	}
}

fn validate_path(path: &str) -> Result<(), String> {
	let valid = !path.is_empty()
		&& path.len() <= 1024
		&& path.split('/').count() <= 32
		&& path.split('/').all(|part| {
			!part.is_empty()
				&& part.len() <= 255
				&& !part.ends_with(['.', ' '])
				&& part
					.bytes()
					.all(|byte| (32..127).contains(&byte) && !b"<>:\"\\|?*".contains(&byte))
				&& !reserved(part)
		});
	if !valid {
		return Err(format!("Invalid portable project export path: {path:?}"));
	}
	Ok(())
}

fn reserved(part: &str) -> bool {
	let stem = part
		.split('.')
		.next()
		.unwrap_or("")
		.trim_end()
		.to_ascii_uppercase();
	matches!(
		stem.as_str(),
		"CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
	) || ["COM", "LPT"].iter().any(|prefix| {
		stem.strip_prefix(prefix)
			.is_some_and(|suffix| suffix.len() == 1 && suffix.as_bytes()[0].is_ascii_digit())
	})
}
