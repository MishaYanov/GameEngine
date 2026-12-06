use std::{
	fs,
	io::Read,
	path::{Path, PathBuf},
};

use engine_core::playtest_trace::{MAX_PLAYTEST_BYTES, PlaytestTrace};

use crate::scene_io::{paths::open_confined_scene, save_new_bytes};

pub fn read_trace(path: &Path) -> Result<PlaytestTrace, String> {
	let path = selected_path(path)?;
	let parent = path
		.parent()
		.ok_or("Playtest input needs a parent directory")?;
	let name = path.file_name().ok_or("Playtest input needs a file name")?;
	let (_, file) = open_confined_scene(parent, Path::new(name))?;
	if file.metadata().map_err(|error| error.to_string())?.len() > MAX_PLAYTEST_BYTES as u64 {
		return Err("Playtest trace exceeds 1 MiB".into());
	}
	let mut source = String::new();
	file.take(MAX_PLAYTEST_BYTES as u64 + 1)
		.read_to_string(&mut source)
		.map_err(|error| format!("Cannot read playtest trace: {error}"))?;
	PlaytestTrace::from_json(&source)
}

pub fn validate_trace_output(path: &Path) -> Result<PathBuf, String> {
	let path = selected_path(path)?;
	match fs::symlink_metadata(&path) {
		Ok(_) => Err("Playtest output already exists. Select a new file.".into()),
		Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(path),
		Err(error) => Err(format!("Cannot inspect playtest output: {error}")),
	}
}

pub fn write_trace(path: &Path, trace: &PlaytestTrace) -> Result<(), String> {
	let output = validate_trace_output(path)?;
	let source = trace.to_json()?;
	save_new_bytes(&output, source.as_bytes())
		.map_err(|error| format!("Cannot publish playtest trace: {error}"))
}

fn selected_path(path: &Path) -> Result<PathBuf, String> {
	if !path.is_absolute() {
		return Err("Playtest paths must be absolute".into());
	}
	let leaf = path
		.file_name()
		.and_then(|name| name.to_str())
		.filter(|name| !name.contains([':', '\0']) && !name.ends_with([' ', '.']))
		.ok_or("Playtest needs an ordinary file name")?;
	let parent = path
		.parent()
		.ok_or("Playtest needs an existing parent directory")?
		.canonicalize()
		.map_err(|error| format!("Cannot open playtest parent directory: {error}"))?;
	if !parent.is_dir() {
		return Err("Playtest needs an existing parent directory".into());
	}
	Ok(parent.join(leaf))
}
