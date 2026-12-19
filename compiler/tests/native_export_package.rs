//! Neutral project-owned export fixtures, including CLI and relocated package validation.

use std::{
	fs,
	path::{Path, PathBuf},
	process::Command,
};

use engine_core::project::{ProjectData, ProjectExportConfig, RuntimeExportFile};

struct Fixture(PathBuf);

impl Fixture {
	fn new() -> Self {
		let root = std::env::var_os("GAME_ENGINE_FEATURE_DIR")
			.map(PathBuf::from)
			.unwrap_or_else(std::env::temp_dir)
			.join(format!(
				"native-export-{}-{}",
				std::process::id(),
				std::time::SystemTime::now()
					.duration_since(std::time::UNIX_EPOCH)
					.unwrap()
					.as_nanos()
			));
		fs::create_dir(&root).unwrap();
		Self(root)
	}
	fn source(&self) -> PathBuf {
		self.0.join("Neutral Source")
	}
	fn destination(&self) -> PathBuf {
		self.0.join("output")
	}
	fn project(&self) -> ProjectData {
		compiler::create_blank_project("Neutral Source", self.0.to_str().unwrap()).unwrap();
		fs::create_dir(self.destination()).unwrap();
		let mut project = ProjectData::load(self.source().join("project.json")).unwrap();
		project.name = "Neutral Export".into();
		project
	}
	fn config(&self) -> ProjectExportConfig {
		fs::create_dir(self.source().join("native")).unwrap();
		let host_source = self.0.join("fixture_host.rs");
		fs::write(&host_source, r#"
fn main() {
    assert_eq!(std::env::args().skip(1).collect::<Vec<_>>(), ["--player"]);
    assert_eq!(std::fs::read("assets/config/runtime.settings").unwrap(), b"neutral runtime setting");
    assert_eq!(std::fs::read("configuration/data.settings").unwrap(), b"neutral runtime setting");
    if std::env::var_os("ENGINE_FIXTURE_EXPECT_FRESH").is_some() {
        let path = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap());
        assert!(path.file_name().unwrap().to_string_lossy().starts_with("engine-playtest-"));
        for variable in ["APPDATA", "XDG_STATE_HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME"] {
            assert_eq!(std::path::PathBuf::from(std::env::var_os(variable).unwrap()), path);
        }
        std::fs::write(path.join("fixture-save.dat"), b"temporary save").unwrap();
        println!("PROFILE={}", path.display());
    }
    println!("native fixture ready");
}
"#).unwrap();
		let result = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
			.arg("--edition=2024")
			.arg(&host_source)
			.arg("-o")
			.arg(self.source().join("native/fixture-host.exe"))
			.output()
			.unwrap();
		assert!(
			result.status.success(),
			"{}",
			String::from_utf8_lossy(&result.stderr)
		);
		fs::write(
			self.source().join("payload.settings"),
			b"neutral runtime setting",
		)
		.unwrap();
		ProjectExportConfig {
			host: Some("native/fixture-host.exe".into()),
			runtime_files: vec![
				RuntimeExportFile {
					source: "payload.settings".into(),
					destination: "assets/config/runtime.settings".into(),
				},
				RuntimeExportFile {
					source: "payload.settings".into(),
					destination: "configuration/data.settings".into(),
				},
			],
		}
	}
}

impl Drop for Fixture {
	fn drop(&mut self) {
		let _ = fs::remove_dir_all(&self.0);
	}
}

fn cli(fixture: &Fixture, args: &[&Path], operation: &str) -> std::process::Output {
	Command::new(env!("CARGO_BIN_EXE_compiler"))
		.env("ENGINE_LOG_DIR", fixture.0.join("logs"))
		.arg(operation)
		.args(args)
		.output()
		.unwrap()
}

#[test]
fn custom_host_export_relocates_and_verifies_via_cli() {
	let fixture = Fixture::new();
	let mut project = fixture.project();
	project.export = Some(fixture.config());
	let manifest = fixture.source().join("project.json");
	fs::write(&manifest, project.to_json().unwrap()).unwrap();
	let prepared = compiler::prepare_project(&project, &fixture.source().join("assets")).unwrap();
	assert!(prepared.uses_project_host());
	let fingerprint = prepared.playable_fingerprint().unwrap();
	let stage_parent = fixture.0.join("stage-output");
	fs::create_dir(&stage_parent).unwrap();
	assert!(
		cli(&fixture, &[&manifest, &stage_parent], "--stage")
			.status
			.success()
	);
	let stage = stage_parent.join(&project.name);
	assert!(
		stage
			.join(format!("game{}", std::env::consts::EXE_SUFFIX))
			.is_file()
	);
	assert!(!stage.join("export-receipt.json").exists());
	let result = cli(&fixture, &[&manifest, &fixture.destination()], "--export");
	assert!(
		result.status.success(),
		"{}",
		String::from_utf8_lossy(&result.stderr)
	);
	let relocated = fixture.0.join("Relocated");
	fs::rename(fixture.destination().join(&project.name), &relocated).unwrap();
	fs::rename(fixture.source(), fixture.0.join("Offline Source")).unwrap();
	assert_eq!(
		ProjectData::load(relocated.join("project.json")).unwrap(),
		project
	);
	assert_eq!(
		compiler::packaged_playable_fingerprint(&project, &relocated.join("assets")).unwrap(),
		fingerprint
	);
	assert_eq!(
		fs::read(relocated.join("assets/config/runtime.settings")).unwrap(),
		b"neutral runtime setting"
	);
	assert!(
		cli(&fixture, &[&relocated], "--verify-export")
			.status
			.success()
	);
	let result = cli(&fixture, &[&relocated], "--run-export");
	assert!(
		result.status.success(),
		"{}",
		String::from_utf8_lossy(&result.stderr)
	);
	assert!(String::from_utf8_lossy(&result.stdout).contains("native fixture ready"));
	let result = Command::new(env!("CARGO_BIN_EXE_compiler"))
		.env("ENGINE_LOG_DIR", fixture.0.join("logs"))
		.env("ENGINE_FIXTURE_EXPECT_FRESH", "1")
		.arg("--run-export")
		.arg(&relocated)
		.arg("--fresh-profile")
		.output()
		.unwrap();
	assert!(
		result.status.success(),
		"{}",
		String::from_utf8_lossy(&result.stderr)
	);
	let stdout = String::from_utf8_lossy(&result.stdout);
	let profile = stdout
		.lines()
		.find_map(|line| line.strip_prefix("PROFILE="))
		.unwrap();
	assert!(!Path::new(profile).exists());
	fs::write(relocated.join("configuration/data.settings"), b"changed").unwrap();
	assert!(
		!cli(&fixture, &[&relocated], "--verify-export")
			.status
			.success()
	);
	assert!(
		!cli(&fixture, &[&relocated], "--run-export")
			.status
			.success()
	);
}

#[test]
fn custom_host_and_extra_sources_are_frozen_and_validated() {
	let fixture = Fixture::new();
	let mut project = fixture.project();
	project.export = Some(fixture.config());
	let assets = fixture.source().join("assets");
	let prepared = compiler::prepare_project(&project, &assets).unwrap();
	fs::write(fixture.source().join("payload.settings"), b"changed").unwrap();
	assert!(
		compiler::stage_prepared_project(&prepared, fixture.destination().to_str().unwrap())
			.is_err()
	);
	let prepared = compiler::prepare_project(&project, &assets).unwrap();
	let staged =
		compiler::stage_prepared_project(&prepared, fixture.destination().to_str().unwrap())
			.unwrap();
	assert!(staged.uses_project_host());
	let installed = compiler::complete_staged_project(staged).unwrap();
	assert!(installed.verified_executable().is_ok());
	fs::write(
		installed.path().join("configuration/data.settings"),
		b"invalid",
	)
	.unwrap();
	assert!(installed.verified_executable().is_err());
	let host = fixture.source().join("native/fixture-host.exe");
	let host_bytes = fs::read(&host).unwrap();
	fs::remove_file(&host).unwrap();
	assert!(compiler::prepare_project(&project, &assets).is_err());
	#[cfg(windows)]
	{
		let mut incompatible = host_bytes.clone();
		let pe = u32::from_le_bytes(incompatible[60..64].try_into().unwrap()) as usize;
		incompatible[pe + 4..pe + 6].copy_from_slice(&0xAAFFu16.to_le_bytes());
		fs::write(&host, incompatible).unwrap();
		assert!(compiler::prepare_project(&project, &assets).is_err());
		let mut dll = host_bytes.clone();
		let flags = u16::from_le_bytes(dll[pe + 22..pe + 24].try_into().unwrap()) | 0x2000;
		dll[pe + 22..pe + 24].copy_from_slice(&flags.to_le_bytes());
		fs::write(&host, dll).unwrap();
		assert!(compiler::prepare_project(&project, &assets).is_err());
	}
	fs::write(
		fixture.source().join("native/fixture-host.exe"),
		b"invalid host",
	)
	.unwrap();
	assert!(compiler::prepare_project(&project, &assets).is_err());
	fs::write(&host, host_bytes).unwrap();
	fs::remove_file(fixture.source().join("payload.settings")).unwrap();
	assert!(compiler::prepare_project(&project, &assets).is_err());
}

#[test]
fn unsafe_paths_and_engine_collisions_are_rejected_and_stock_host_is_preserved() {
	let fixture = Fixture::new();
	let mut project = fixture.project();
	let mut config = ProjectExportConfig {
		host: None,
		runtime_files: vec![RuntimeExportFile {
			source: "payload.settings".into(),
			destination: "runtime/data.settings".into(),
		}],
	};
	for invalid in [
		"../escape",
		"/absolute",
		"C:/escape",
		"runtime/CON.txt",
		"runtime\\file",
		"GAME.EXE",
		"project.json/file",
		"Assets/config.json",
	] {
		config.runtime_files[0].destination = invalid.into();
		assert!(config.validate().is_err(), "{invalid}");
	}
	config.runtime_files[0].destination = "assets/scenes/main.json".into();
	project.export = Some(config.clone());
	fs::write(fixture.source().join("payload.settings"), b"stock extra").unwrap();
	assert!(compiler::prepare_project(&project, &fixture.source().join("assets")).is_err());
	config.runtime_files[0].destination = "runtime/data.settings".into();
	let external = fixture.0.join("outside.settings");
	fs::write(&external, b"external input").unwrap();
	let linked = fixture.source().join("linked.settings");
	#[cfg(windows)]
	let link = std::os::windows::fs::symlink_file(&external, &linked);
	#[cfg(unix)]
	let link = std::os::unix::fs::symlink(&external, &linked);
	if link.is_ok() {
		let mut linked_config = config.clone();
		linked_config.runtime_files[0].source = "linked.settings".into();
		project.export = Some(linked_config);
		assert!(compiler::prepare_project(&project, &fixture.source().join("assets")).is_err());
		fs::remove_file(linked).unwrap();
	} else {
		eprintln!("Symbolic link creation unavailable: {}", link.unwrap_err());
	}
	project.export = Some(config);
	let prepared = compiler::prepare_project(&project, &fixture.source().join("assets")).unwrap();
	assert!(!prepared.uses_project_host());
	let staged =
		compiler::stage_prepared_project(&prepared, fixture.destination().to_str().unwrap())
			.unwrap();
	let host = fixture.0.join("stock-fixture");
	fs::write(&host, b"trusted stock fixture").unwrap();
	let installed = compiler::complete_staged_project_with_player(staged, &host).unwrap();
	assert_eq!(
		fs::read(installed.verified_executable().unwrap()).unwrap(),
		b"trusted stock fixture"
	);
	compiler::verify_exported_project(installed.path()).unwrap();
}
