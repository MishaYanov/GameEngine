//! CLI-facing file publication for the shared animation retarget baker.

use bridge::animation_asset::retarget_glb;
use engine_core::{
	animation::{MAX_ANIMATION_BYTES, MAX_RETARGET_MAP_BYTES, RetargetMap},
	asset_catalog::AssetId,
};
use std::{
	fs::{self, File, OpenOptions},
	io::{Read, Write},
	path::Path,
};

pub fn retarget_animation(
	source: &Path,
	target: &Path,
	mapping: &Path,
	output: &Path,
) -> Result<(), String> {
	let glb = |path: &Path| {
		path.extension()
			.is_some_and(|extension| extension.eq_ignore_ascii_case("glb"))
	};
	if ![source, target, output].into_iter().all(glb) {
		return Err("Retarget source, target, and output paths must end in .glb".into());
	}
	let map = RetargetMap::from_json(&read_input(mapping, MAX_RETARGET_MAP_BYTES)?)?;
	let source_bytes = read_input(source, MAX_ANIMATION_BYTES)?;
	let target_bytes = read_input(target, MAX_ANIMATION_BYTES)?;
	let bytes = retarget_glb(&source_bytes, &target_bytes, &map)?;
	let parent = output
		.parent()
		.ok_or("Retarget output path has no parent")?;
	let temporary = parent.join(format!(".retarget-{}.tmp", AssetId::generate().as_str()));
	let mut writer = OpenOptions::new()
		.write(true)
		.create_new(true)
		.open(&temporary)
		.map_err(|error| format!("Cannot stage retarget output: {error}"))?;
	let staged = writer.write_all(&bytes).and_then(|_| writer.sync_all());
	drop(writer);
	let published = staged.and_then(|_| super::export::publish_new_file(&temporary, output));
	let _ = fs::remove_file(&temporary);
	published.map_err(|error| {
		format!(
			"Cannot publish a new retargeted GLB at {}: {error}",
			output.display()
		)
	})
}

fn read_input(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
	let read = || -> std::io::Result<Vec<u8>> {
		let metadata = fs::symlink_metadata(path)?;
		if !metadata.is_file() || metadata.len() > limit as u64 {
			return Err(std::io::Error::other(
				"Expected a regular file within the size limit",
			));
		}
		let source = File::open(path)?;
		if !source.metadata()?.is_file() {
			return Err(std::io::Error::other(
				"Input no longer names a regular file",
			));
		}
		let mut bytes = Vec::new();
		source.take(limit as u64 + 1).read_to_end(&mut bytes)?;
		if bytes.is_empty() || bytes.len() > limit {
			return Err(std::io::Error::other(
				"Input file is empty or exceeds its size limit",
			));
		}
		Ok(bytes)
	};
	read().map_err(|error| format!("{}: {error}", path.display()))
}
