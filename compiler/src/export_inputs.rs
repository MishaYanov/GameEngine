//! Capture native host and explicitly declared runtime files without executing them.

use std::{
	collections::BTreeSet,
	io::{Read, Seek, SeekFrom},
};

use super::{
	PackageAsset, Path, PathBuf, ProjectData, checked_asset_path, copy_and_hash,
	copy_verified_asset, fs, io,
};

const MAX_HOST_BYTES: u64 = 512 * 1024 * 1024;
const MAX_RUNTIME_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Clone)]
pub(super) struct ExportInput {
	pub source: PathBuf,
	pub output: PackageAsset,
}

#[derive(Clone, Default)]
pub(super) struct ExportInputs {
	pub host: Option<ExportInput>,
	pub runtime: Vec<ExportInput>,
}

impl ExportInputs {
	pub fn prepare(
		project: &ProjectData,
		assets: &Path,
		packaged: bool,
		files: &[PackageAsset],
	) -> Result<Self, String> {
		let Some(config) = &project.export else {
			return Ok(Self::default());
		};
		let root = assets.parent().ok_or("Missing project root")?;
		let player = format!("game{}", std::env::consts::EXE_SUFFIX);
		let host = config
			.host
			.as_ref()
			.map(|source| {
				let source = if packaged { player.as_str() } else { source };
				let input = capture(root, source, &player, MAX_HOST_BYTES)?;
				validate_native_host(
					&checked_asset_path(root, &input.source).map_err(|error| error.to_string())?,
				)?;
				Ok::<_, String>(input)
			})
			.transpose()?;
		let mut runtime = Vec::with_capacity(config.runtime_files.len());
		let mut total = 0;
		let engine_paths: Vec<_> = files
			.iter()
			.map(|asset| format!("assets/{}", path_string(&asset.relative)))
			.collect();
		for declaration in &config.runtime_files {
			if engine_paths
				.iter()
				.any(|expected| paths_conflict(expected, &declaration.destination))
			{
				return Err(format!(
					"Additional runtime file {} collides with an engine asset",
					declaration.destination
				));
			}
			let source = if packaged {
				&declaration.destination
			} else {
				&declaration.source
			};
			let input = capture(
				root,
				source,
				&declaration.destination,
				MAX_RUNTIME_BYTES - total,
			)?;
			total += input.output.bytes;
			runtime.push(input);
		}
		runtime.sort_by(|left, right| left.output.relative.cmp(&right.output.relative));
		Ok(Self { host, runtime })
	}
	pub fn files(&self) -> impl Iterator<Item = &ExportInput> {
		self.host.iter().chain(&self.runtime)
	}
	pub fn verify(&self, asset_root: &Path) -> Result<(), String> {
		let root = asset_root.parent().ok_or("Missing project root")?;
		for input in self.files() {
			let path =
				checked_asset_path(root, &input.source).map_err(|error| error.to_string())?;
			copy_verified_asset(&path, &input.output, &mut io::sink()).map_err(|error| {
				format!(
					"Export input {} changed after preflight: {error}",
					input.source.display()
				)
			})?;
		}
		Ok(())
	}
	pub fn copy(&self, asset_root: &Path, destination: &Path) -> io::Result<()> {
		let root = asset_root
			.parent()
			.ok_or_else(|| io::Error::other("Missing project root"))?;
		for input in self.files() {
			let source = checked_asset_path(root, &input.source)?;
			let output = destination.join(&input.output.relative);
			let relative_parent = input
				.output
				.relative
				.parent()
				.ok_or_else(|| io::Error::other("Missing output parent"))?;
			create_export_directories(destination, relative_parent)?;
			let mut writer = fs::OpenOptions::new()
				.create_new(true)
				.write(true)
				.open(output)?;
			copy_verified_asset(&source, &input.output, &mut writer)?;
			if self
				.host
				.as_ref()
				.is_some_and(|host| host.output.relative == input.output.relative)
			{
				writer.set_permissions(fs::metadata(source)?.permissions())?;
			}
		}
		Ok(())
	}
}

fn create_export_directories(root: &Path, relative: &Path) -> io::Result<()> {
	let mut path = root.to_path_buf();
	for component in relative.components() {
		path.push(component);
		match fs::create_dir(&path) {
			Ok(()) => {}
			Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
			Err(error) => return Err(error),
		}
		let metadata = fs::symlink_metadata(&path)?;
		if !metadata.is_dir() || is_link(&metadata) || path.canonicalize()? != path {
			return Err(io::Error::other(
				"Export directory changed or contains a link",
			));
		}
	}
	Ok(())
}

fn capture(
	root: &Path,
	source: &str,
	destination: &str,
	limit: u64,
) -> Result<ExportInput, String> {
	let relative = PathBuf::from(source);
	let path = checked_asset_path(root, &relative)
		.map_err(|error| format!("Export input {source}: {error}"))?;
	let size = fs::symlink_metadata(&path)
		.map_err(|error| error.to_string())?
		.len();
	if size > limit {
		return Err(format!("Export input {source} exceeds its byte budget"));
	}
	let fingerprint = copy_and_hash(&path, size, &mut io::sink())
		.map_err(|error| format!("Export input {source}: {error}"))?;
	Ok(ExportInput {
		source: relative,
		output: PackageAsset {
			relative: destination.into(),
			bytes: size,
			fingerprint,
		},
	})
}

pub(super) fn path_string(path: &Path) -> String {
	path.to_string_lossy().replace('\\', "/")
}

fn paths_conflict(left: &str, right: &str) -> bool {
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

/// Check the executable format and native architecture without loading project code.
pub(super) fn validate_native_host(path: &Path) -> Result<(), String> {
	let validate = || -> io::Result<bool> {
		let mut file = fs::File::open(path)?;
		let mut header = [0; 64];
		file.read_exact(&mut header)?;
		if cfg!(windows) {
			if &header[..2] != b"MZ" {
				return Ok(false);
			}
			let offset = u32::from_le_bytes(header[60..64].try_into().unwrap());
			file.seek(SeekFrom::Start(u64::from(offset)))?;
			let mut pe = [0; 26];
			file.read_exact(&mut pe)?;
			let machine = u16::from_le_bytes([pe[4], pe[5]]);
			let flags = u16::from_le_bytes([pe[22], pe[23]]);
			let magic = u16::from_le_bytes([pe[24], pe[25]]);
			let native_machine = match std::env::consts::ARCH {
				"x86_64" => 0x8664,
				"aarch64" => 0xaa64,
				"x86" => 0x14c,
				_ => return Ok(false),
			};
			return Ok(&pe[..4] == b"PE\0\0"
				&& machine == native_machine
				&& flags & 2 != 0
				&& flags & 0x2000 == 0
				&& magic
					== if native_machine == 0x14c {
						0x10b
					} else {
						0x20b
					});
		}
		#[cfg(unix)]
		{
			use std::os::unix::fs::PermissionsExt;
			if file.metadata()?.permissions().mode() & 0o111 == 0 {
				return Ok(false);
			}
		}
		if cfg!(target_os = "linux") {
			let machine = match std::env::consts::ARCH {
				"x86_64" => 62,
				"aarch64" => 183,
				"x86" => 3,
				_ => return Ok(false),
			};
			return Ok(&header[..4] == b"\x7fELF"
				&& header[5] == 1
				&& matches!(header[16], 2 | 3)
				&& header[17] == 0
				&& u16::from_le_bytes([header[18], header[19]]) == machine);
		}
		Ok(false)
	};
	match validate() {
		Ok(true) => Ok(()),
		Ok(false) => Err(format!(
			"Export host {} is not a compatible native executable for {} {}",
			path.display(),
			std::env::consts::OS,
			std::env::consts::ARCH
		)),
		Err(error) => Err(format!(
			"Cannot validate export host {}: {error}",
			path.display()
		)),
	}
}

/// Validate the entire staged tree, including files outside the assets directory.
pub(super) fn verify_inventory(
	root: &Path,
	expected: &[PackageAsset],
	fixed: &[&Path],
) -> io::Result<()> {
	let mut remaining: BTreeSet<PathBuf> = expected
		.iter()
		.map(|asset| asset.relative.clone())
		.chain(fixed.iter().map(|path| path.to_path_buf()))
		.collect();
	let mut pending = vec![root.to_path_buf()];
	while let Some(directory) = pending.pop() {
		for entry in fs::read_dir(directory)? {
			let entry = entry?;
			let path = entry.path();
			let relative = path.strip_prefix(root).map_err(io::Error::other)?;
			let metadata = fs::symlink_metadata(&path)?;
			if is_link(&metadata) {
				return Err(io::Error::other("Export contains a link"));
			}
			if metadata.is_dir() {
				if relative != Path::new("assets")
					&& !remaining.iter().any(|item| item.starts_with(relative))
				{
					return Err(io::Error::other("Unexpected directory in export folder"));
				}
				pending.push(path);
			} else if !metadata.is_file() || !remaining.remove(relative) {
				return Err(io::Error::other("Unexpected file in export folder"));
			}
		}
	}
	if !remaining.is_empty() {
		return Err(io::Error::other("Export is missing files"));
	}
	for asset in expected {
		let path = checked_asset_path(root, &asset.relative)?;
		copy_verified_asset(&path, asset, &mut io::sink())?;
	}
	Ok(())
}

pub(super) fn is_link(metadata: &fs::Metadata) -> bool {
	if metadata.file_type().is_symlink() {
		return true;
	}
	#[cfg(windows)]
	{
		use std::os::windows::fs::MetadataExt;
		// Junctions and other reparse points are not necessarily reported as symlinks.
		if metadata.file_attributes() & 0x400 != 0 {
			return true;
		}
	}
	false
}
