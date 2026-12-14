//! Project-local authoring files are never added to the runtime asset catalog.
use super::super::documents::{read_bounded, replace_project_bytes};
use sha2::{Digest, Sha256};
use std::{
	fs,
	io::{ErrorKind, Write},
	path::{Path, PathBuf},
};

pub(crate) const BLUEPRINT_LIMIT: u64 = 2 * 1024 * 1024;
pub(crate) const MARKDOWN_LIMIT: u64 = 64 * 1024;

pub(crate) fn hash(text: &str) -> String {
	format!("{:x}", Sha256::digest(text.as_bytes()))
}

fn format_for(kind: &str) -> Result<(&'static str, u64), String> {
	match kind {
		"blueprints" => Ok((".gameblueprint.json", BLUEPRINT_LIMIT)),
		"worlds" => Ok((".worldblueprint.json", BLUEPRINT_LIMIT)),
		"buckets" => Ok((".bucket.json", 64 * 1024)),
		"world-revisions" => Ok((".json", 8 * 1024 * 1024)),
		"design" => Ok((".md", MARKDOWN_LIMIT)),
		"tasks" => Ok((".json", 512 * 1024)),
		_ => Err("Unknown authoring library".into()),
	}
}

pub(crate) fn valid_id(id: &str) -> bool {
	let lower = id.to_ascii_lowercase();
	!id.is_empty()
		&& id.len() <= 64
		&& id
			.bytes()
			.all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
		&& !matches!(lower.as_str(), "con" | "prn" | "aux" | "nul")
		&& !(lower.len() == 4
			&& (lower.starts_with("com") || lower.starts_with("lpt"))
			&& lower.as_bytes()[3].is_ascii_digit())
}

fn folder(root: &Path, kind: &str, create: bool) -> Result<Option<PathBuf>, String> {
	format_for(kind)?;
	let mut path = root
		.parent()
		.ok_or("No project folder")?
		.canonicalize()
		.map_err(|e| e.to_string())?;
	for segment in ["authoring", kind] {
		path.push(segment);
		if create {
			match fs::create_dir(&path) {
				Ok(()) => {}
				Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
				Err(e) => return Err(e.to_string()),
			}
		}
		match fs::symlink_metadata(&path) {
			Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
			Err(e) => return Err(e.to_string()),
			Ok(meta)
				if !meta.is_dir()
					|| meta.is_symlink()
					|| path.canonicalize().map_err(|e| e.to_string())? != path =>
			{
				return Err(
					"Authoring directories must be inside the project and cannot be links".into(),
				)
			}
			_ => {}
		}
	}
	Ok(Some(path))
}

fn path_for(root: &Path, kind: &str, id: &str, create: bool) -> Result<PathBuf, String> {
	if !valid_id(id) {
		return Err("Invalid authoring file ID".into());
	}
	let dir = folder(root, kind, create)?.ok_or("Authoring library does not exist")?;
	Ok(dir.join(format!("{id}{}", format_for(kind)?.0)))
}

pub(crate) fn list(root: &Path, kind: &str) -> Result<Vec<String>, String> {
	let mut ids = Vec::new();
	let Some(dir) = folder(root, kind, false)? else {
		return Ok(ids);
	};
	let suffix = format_for(kind)?.0;
	for item in fs::read_dir(dir).map_err(|e| e.to_string())? {
		let item = item.map_err(|e| e.to_string())?;
		if !item.file_type().map_err(|e| e.to_string())?.is_file() {
			continue;
		}
		if let Some(id) = item
			.file_name()
			.to_str()
			.and_then(|s| s.strip_suffix(suffix))
			.filter(|s| valid_id(s))
		{
			if ids.len() >= 512 {
				return Err("Authoring library exceeds 512 entries".into());
			}
			ids.push(id.to_owned());
		}
	}
	ids.sort();
	Ok(ids)
}

pub(crate) fn read(root: &Path, kind: &str, id: &str) -> Result<String, String> {
	let path = path_for(root, kind, id, false)?;
	let meta = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
	if !meta.is_file()
		|| meta.is_symlink()
		|| path.canonicalize().map_err(|e| e.to_string())? != path
	{
		return Err("Choose a regular project authoring file".into());
	}
	String::from_utf8(read_bounded(&path, format_for(kind)?.1)?)
		.map_err(|_| "Authoring files must be UTF-8".into())
}

pub(crate) fn write(
	root: &Path,
	kind: &str,
	id: &str,
	text: &str,
	expected_hash: Option<&str>,
) -> Result<String, String> {
	if text.len() as u64 > format_for(kind)?.1 {
		return Err("Authoring file exceeds its size limit".into());
	}
	let path = path_for(root, kind, id, true)?;
	if let Some(expected) = expected_hash {
		if hash(&read(root, kind, id)?) != expected {
			return Err("The file has changed. Reload before saving.".into());
		}
		replace_project_bytes(&path, text.as_bytes())?;
	} else {
		// Immutable scene history is content-addressed, separate from the browsable libraries.
		if kind != "world-revisions" && list(root, kind)?.len() >= 512 {
			return Err("Authoring library is full".into());
		}
		write_new(&path, text)?;
	}
	Ok(hash(text))
}

pub(crate) fn write_new(path: &Path, text: &str) -> Result<(), String> {
	let mut file = fs::OpenOptions::new()
		.create_new(true)
		.write(true)
		.open(path)
		.map_err(|e| {
			if e.kind() == ErrorKind::AlreadyExists {
				"Choose a new filename to preserve the existing file".into()
			} else {
				e.to_string()
			}
		})?;
	if let Err(error) = file
		.write_all(text.as_bytes())
		.and_then(|_| file.sync_all())
	{
		drop(file);
		let _ = fs::remove_file(path);
		return Err(error.to_string());
	}
	Ok(())
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn scoped_files_reject_escape_and_outdated_writes() {
		let dir = std::env::temp_dir().join(format!(
			"game-builder-store-{}-{}",
			std::process::id(),
			std::time::SystemTime::now()
				.duration_since(std::time::UNIX_EPOCH)
				.unwrap()
				.as_nanos()
		));
		let assets = dir.join("assets");
		fs::create_dir_all(&assets).unwrap();
		for invalid in ["../escape", "con", "a.md", "COM1", "a/b", ""] {
			assert!(write(&assets, "design", invalid, "hello", None).is_err());
		}
		let initial = write(&assets, "design", "story", "draft", None).unwrap();
		assert_eq!(list(&assets, "design").unwrap(), ["story"]);
		assert!(write(&assets, "design", "story", "other", None).is_err());
		write(&assets, "design", "story", "revision", Some(&initial)).unwrap();
		assert!(write(&assets, "design", "story", "stale", Some(&initial)).is_err());
		assert_eq!(read(&assets, "design", "story").unwrap(), "revision");
		assert!(fs::read_dir(assets).unwrap().next().is_none());
		fs::remove_dir_all(dir).unwrap();
	}
}
