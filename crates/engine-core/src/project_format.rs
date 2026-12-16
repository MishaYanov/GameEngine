use crate::project::{MAX_PROJECT_BYTES, PROJECT_SCHEMA_VERSION, ProjectData};
use serde::Deserialize;
use std::{
	fs::File,
	io::{Read, Write},
	path::Path,
};

pub(crate) fn read_project_version<'de, D: serde::Deserializer<'de>>(
	source: D,
) -> Result<u32, D::Error> {
	let version = u32::deserialize(source)?;
	if version != PROJECT_SCHEMA_VERSION {
		return Err(serde::de::Error::custom(format!(
			"Unsupported project schema version: {version}"
		)));
	}
	Ok(version)
}

impl ProjectData {
	pub fn from_json(source: &str) -> Result<Self, String> {
		if source.len() > MAX_PROJECT_BYTES {
			return Err("Project JSON exceeds 1 MiB".into());
		}
		let value: Self = serde_json::from_str(source)
			.map_err(|error| format!("Invalid project JSON: {error}"))?;
		value.validate()?;
		Ok(value)
	}

	pub fn to_json(&self) -> Result<String, String> {
		self.validate()?;
		let source = serde_json::to_string_pretty(self).map_err(|error| error.to_string())?;
		if source.len() > MAX_PROJECT_BYTES {
			return Err("Formatted project JSON exceeds 1 MiB".into());
		}
		Ok(source)
	}

	pub fn load(path: impl AsRef<Path>) -> Result<Self, String> {
		let file =
			File::open(path.as_ref()).map_err(|error| format!("Cannot read project: {error}"))?;
		let metadata = file.metadata().map_err(|error| error.to_string())?;
		if !metadata.is_file() {
			return Err("Project manifest must be a regular file".into());
		}
		if metadata.len() > MAX_PROJECT_BYTES as u64 {
			return Err("Project JSON exceeds 1 MiB".into());
		}
		let mut source = String::new();
		file.take(MAX_PROJECT_BYTES as u64 + 1)
			.read_to_string(&mut source)
			.map_err(|error| error.to_string())?;
		Self::from_json(&source)
	}
}

pub(crate) struct SizeBudget(pub(crate) usize);
impl Write for SizeBudget {
	fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
		self.0 = self
			.0
			.checked_add(bytes.len())
			.ok_or_else(|| std::io::Error::other("Project size overflow"))?;
		if self.0 > MAX_PROJECT_BYTES {
			return Err(std::io::Error::other("Project JSON exceeds 1 MiB"));
		}
		Ok(bytes.len())
	}
	fn flush(&mut self) -> std::io::Result<()> {
		Ok(())
	}
}
