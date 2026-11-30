//! Checked publication of new region files and one catalog history entry.

use super::{
	documents::{fingerprint, scene_json, verify_disk_baseline, verify_saved_parent},
	EditorSnapshotDto, EditorWorkspace, Path, PathBuf,
};
use runtime::{
	project::{WorldGridDraft, WorldGridPreview},
	scene_data::MAX_SCENE_BYTES,
};
use serde::Deserialize;
use std::{fs, io::ErrorKind};

#[derive(Debug, Deserialize)]
pub struct WorldGridRequest {
	#[serde(flatten)]
	pub draft: WorldGridDraft,
	pub expected_revision: u64,
	pub expected_generation: u64,
}

impl EditorWorkspace {
	pub(crate) fn preview_world_grid(
		&self,
		request: &WorldGridRequest,
	) -> Result<WorldGridPreview, String> {
		if self.generation != request.expected_generation {
			return Err("The project changed before preparing the world grid".into());
		}
		self.check_revision(request.expected_revision)?;
		let session = self.backend.session();
		if session.is_playing() || session.has_transaction() {
			return Err(
				"Stop Play and finish the current edit before creating a world grid".into(),
			);
		}
		let preview = session.project().preview_world_grid(&request.draft)?;
		for cell in &preview.cells {
			let path = self.scene_output(&cell.asset_path, None)?;
			match fs::symlink_metadata(&path) {
				Err(error) if error.kind() == ErrorKind::NotFound => {}
				Ok(_) => return Err(format!("Grid scene '{}' already exists", cell.asset_path)),
				Err(error) => return Err(error.to_string()),
			}
		}
		Ok(preview)
	}

	pub(crate) fn create_world_grid(
		&mut self,
		request: &WorldGridRequest,
	) -> Result<EditorSnapshotDto, String> {
		let preview = self.preview_world_grid(request)?;
		let files = preview
			.cells
			.iter()
			.map(|cell| {
				let path = self.scene_output(&cell.asset_path, None)?;
				let bytes = scene_json(&cell.blank_scene()?)?.into_bytes();
				Ok((path, bytes))
			})
			.collect::<Result<Vec<_>, String>>()?;

		publish_new_scenes(&files, runtime::scene_io::save_new_bytes, || {
			self.backend
				.apply_world_grid(request.expected_revision, &request.draft)
				.map_err(|error| error.to_string())?;
			for (cell, (_, bytes)) in preview.cells.iter().zip(&files) {
				self.saved_files
					.record_scene(&cell.asset_path, fingerprint(bytes));
			}
			Ok(())
		})?;
		self.backend.snapshot().map_err(|error| error.to_string())
	}
}

fn publish_new_scenes(
	files: &[(PathBuf, Vec<u8>)],
	mut write_new: impl FnMut(&Path, &[u8]) -> Result<(), String>,
	commit: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
	let mut published = Vec::with_capacity(files.len());
	let result = (|| {
		for (path, bytes) in files {
			verify_saved_parent(path)?;
			write_new(path, bytes)?;
			published.push((path, fingerprint(bytes)));
		}
		commit()
	})();
	if let Err(mut message) = result {
		for (path, hash) in published.into_iter().rev() {
			let removed = verify_saved_parent(path)
				.and_then(|()| verify_disk_baseline(path, Some(hash), MAX_SCENE_BYTES))
				.and_then(|()| fs::remove_file(path).map_err(|error| error.to_string()));
			if let Err(error) = removed {
				message.push_str(&format!(
					". Could not roll back '{}': {error}",
					path.display()
				));
			}
		}
		return Err(message);
	}
	Ok(())
}

#[cfg(test)]
mod tests {
	use super::*;
	use std::sync::atomic::{AtomicU64, Ordering};

	#[test]
	fn failed_publication_removes_only_new_files_and_does_not_commit() {
		static NEXT: AtomicU64 = AtomicU64::new(0);
		let dir = std::env::temp_dir().join(format!(
			"engine-grid-{}-{}",
			std::process::id(),
			NEXT.fetch_add(1, Ordering::Relaxed)
		));
		fs::create_dir(&dir).unwrap();
		let dir = dir.canonicalize().unwrap();
		let first = dir.join("first.json");
		let second = dir.join("second.json");
		fs::write(&second, b"preserve").unwrap();
		let attempts = std::cell::Cell::new(0);
		let result = publish_new_scenes(
			&[
				(first.clone(), b"first".to_vec()),
				(second.clone(), b"second".to_vec()),
			],
			|path, bytes| {
				attempts.set(attempts.get() + 1);
				runtime::scene_io::save_new_bytes(path, bytes)
			},
			|| panic!("the grid must not commit after a file write failure"),
		);
		assert!(result.is_err());
		assert_eq!(attempts.get(), 2);
		assert!(!first.exists());
		assert_eq!(fs::read(&second).unwrap(), b"preserve");
		fs::remove_file(second).unwrap();
		fs::remove_dir(dir).unwrap();
	}
}
