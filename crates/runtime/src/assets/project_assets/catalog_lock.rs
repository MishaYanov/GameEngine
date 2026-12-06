//! Serialize built-in catalog writers that share the same asset directory.

use std::{
	fs::{self, File, OpenOptions},
	io::ErrorKind,
	path::Path,
};

use super::asset_path;

pub(super) const CATALOG_LOCK: &str = ".engine-asset-catalog.lock";

/// The file stays in place so a second process always locks the same object.
/// Dropping the handle releases its operating-system lock, including on exit.
pub(super) fn lock_catalog(root: &Path) -> Result<File, String> {
	let path = asset_path(root, CATALOG_LOCK, false)?;
	match fs::symlink_metadata(&path) {
		Ok(metadata) if !ordinary_file(&metadata) => {
			return Err("Asset catalog lock must be an ordinary file".into());
		}
		Ok(_) => (),
		Err(error) if error.kind() == ErrorKind::NotFound => (),
		Err(error) => return Err(error.to_string()),
	}
	let mut options = OpenOptions::new();
	options.read(true).write(true).create(true).truncate(false);
	#[cfg(windows)]
	{
		use std::os::windows::fs::OpenOptionsExt;
		const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
		options.custom_flags(OPEN_REPARSE_POINT);
	}
	let file = options.open(&path).map_err(|error| error.to_string())?;
	if !ordinary_file(&file.metadata().map_err(|error| error.to_string())?)
		|| !ordinary_file(&fs::symlink_metadata(&path).map_err(|error| error.to_string())?)
	{
		return Err("Asset catalog lock must be an ordinary file".into());
	}
	file.try_lock()
		.map_err(|error| format!("Could not lock the asset catalog for publication: {error}"))?;
	Ok(file)
}

fn ordinary_file(metadata: &fs::Metadata) -> bool {
	#[cfg(windows)]
	{
		use std::os::windows::fs::MetadataExt;
		const REPARSE_POINT: u32 = 0x0400;
		if metadata.file_attributes() & REPARSE_POINT != 0 {
			return false;
		}
	}
	metadata.is_file()
}
