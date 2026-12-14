use super::*;
use collector::{Collector, LogFilter};
use engine_logger::{Level, LogEntry};
use health::{HealthState, Registry};
use processes::{ProcessState, Processes};
use std::{
	io::Write,
	process::Command,
	time::{Duration, Instant},
};

pub(crate) struct TestDirectory(PathBuf);

impl std::ops::Deref for TestDirectory {
	type Target = Path;

	fn deref(&self) -> &Path {
		&self.0
	}
}

impl Drop for TestDirectory {
	fn drop(&mut self) {
		if let Err(error) = fs::remove_dir_all(&self.0)
			&& !std::thread::panicking()
		{
			panic!("Cannot remove test directory {}: {error}", self.0.display());
		}
	}
}

pub(crate) fn test_directory(label: &str) -> TestDirectory {
	static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
	// Windows sandbox Temp may disallow atomic file replacement. Keep each
	// fixture under the configured Cargo target or the workspace target.
	let root = std::env::var_os("CARGO_TARGET_DIR")
		.map(PathBuf::from)
		.filter(|path| path.is_absolute() && path.is_dir())
		.unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../target"))
		.canonicalize()
		.unwrap();
	loop {
		let path = root.join(format!(
			"qa-admin-{label}-{}-{}",
			std::process::id(),
			NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
		));
		match fs::create_dir(&path) {
			Ok(()) => return TestDirectory(path),
			Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
			Err(error) => panic!("Cannot create test directory {}: {error}", path.display()),
		}
	}
}

struct Fixture(TestDirectory);

impl Fixture {
	fn new() -> Self {
		Self(test_directory("service"))
	}
	fn logs(&self) -> PathBuf {
		let path = self.0.join("logs");
		fs::create_dir_all(&path).unwrap();
		path
	}
	fn data(&self) -> PathBuf {
		self.0.join("data")
	}
	fn write(&self, entry: &LogEntry) -> PathBuf {
		let path = self.logs().join(&entry.session_id);
		fs::create_dir_all(&path).unwrap();
		let path = path.join("000000.jsonl");
		let mut file = fs::OpenOptions::new()
			.create(true)
			.append(true)
			.open(&path)
			.unwrap();
		serde_json::to_writer(&mut file, entry).unwrap();
		file.write_all(b"\n").unwrap();
		path
	}
}
pub(super) fn record(session: &str, sequence: u64) -> LogEntry {
	LogEntry {
		schema_version: 1,
		session_id: session.into(),
		sequence,
		timestamp_ms: 100 + sequence,
		application: session.split('-').next().unwrap().into(),
		component: "game".into(),
		process_id: 123,
		thread: "main".into(),
		level: Level::Info,
		message: format!("record {sequence}"),
		file: None,
		line: None,
		module: None,
		error: None,
		stack_trace: None,
		correlation: Default::default(),
		attributes: Default::default(),
	}
}

mod health_registry;
mod log_collection;
mod managed_processes;
mod source_navigation;
mod workspace_trust;
