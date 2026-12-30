//! Disposable compiler process for authoring and export. The Player loads packaged Wasm.
use std::{
	collections::BTreeMap,
	fs::{self, File},
	io::{self, Read},
	path::{Path, PathBuf},
	process::{Command, Stdio},
	thread,
	time::{Duration, Instant},
};

use bridge::script_assets;
pub use bridge::script_assets::gameplay_sources;
use engine_core::{asset_catalog::AssetId, components::MAX_RUST_SCRIPT_BYTES};

const DIAGNOSTIC_LIMIT: u64 = 16 * 1024;
const COMPILER_TIMEOUT: Duration = Duration::from_secs(30);

struct Scratch(PathBuf);

impl Scratch {
	fn new() -> Result<Self, String> {
		let folder = std::env::temp_dir().join(format!(
			"game-engine-script-{}",
			AssetId::generate().as_str()
		));
		fs::create_dir(&folder).map_err(|error| error.to_string())?;
		Ok(Self(folder))
	}
}

impl Drop for Scratch {
	fn drop(&mut self) {
		let _ = fs::remove_dir_all(&self.0);
	}
}

/// Compile a single Rust asset for the engine Wasm ABI in a fresh directory.
pub fn compile(path: &str, text: &str) -> Result<Vec<u8>, String> {
	let scratch = Scratch::new()?;
	fs::write(scratch.0.join("script.rs"), text).map_err(|error| error.to_string())?;
	compile_in(&scratch, "script.rs", path)
}

/// Compile the authored gameplay module for a Play run.
pub fn compile_gameplay(root: &Path) -> Result<Vec<u8>, String> {
	compile_gameplay_inputs(root, |_, _| Ok(()))
}

/// Snapshot each input once. Export receipts must hash the bytes actually passed to rustc.
pub fn compile_gameplay_inputs(
	root: &Path,
	mut capture: impl FnMut(&Path, &[u8]) -> Result<(), String>,
) -> Result<Vec<u8>, String> {
	let sources = GameplaySources::read(root)?;
	for (relative, bytes) in &sources.0 {
		capture(relative, bytes)?;
	}
	sources.compile()
}

/// An immutable, bounded snapshot for the compiler and live change detector.
#[derive(PartialEq, Eq)]
pub(crate) struct GameplaySources(BTreeMap<PathBuf, Vec<u8>>);

impl GameplaySources {
	pub(crate) fn read(root: &Path) -> Result<Self, String> {
		let mut files = BTreeMap::new();
		for relative in gameplay_sources(root)? {
			let name = relative
				.to_str()
				.ok_or("Gameplay source names must be Unicode")?;
			let source = script_assets::read_gameplay_file(root, name, MAX_RUST_SCRIPT_BYTES)?;
			std::str::from_utf8(&source).map_err(|error| format!("{name}: {error}"))?;
			files.insert(relative, source);
		}
		Ok(Self(files))
	}

	pub(crate) fn compile(&self) -> Result<Vec<u8>, String> {
		let scratch = Scratch::new()?;
		for (relative, source) in &self.0 {
			let target = scratch.0.join(relative);
			let parent = target.parent().ok_or("Missing gameplay source directory")?;
			fs::create_dir_all(parent)
				.and_then(|_| fs::write(&target, source))
				.map_err(|error| format!("{}: {error}", relative.display()))?;
		}
		compile_in(&scratch, "gameplay/main.rs", "gameplay/main.rs")
	}
}

fn compile_in(scratch: &Scratch, entry: &str, path: &str) -> Result<Vec<u8>, String> {
	for &(name, source) in engine_script_runtime::SDK_FILES {
		fs::write(scratch.0.join(name), source).map_err(|error| format!("{name}: {error}"))?;
	}
	let rustc = |arguments: &[&str]| {
		let mut command = compiler_command();
		command
			.current_dir(&scratch.0)
			.args([
				"--edition=2024",
				"--target=wasm32-unknown-unknown",
				"--error-format=short",
				"-C",
				"panic=abort",
			])
			.args(arguments);
		#[cfg(windows)]
		{
			use std::os::windows::process::CommandExt;
			command.creation_flags(0x08000000);
		}
		run_rustc(command, entry, path)
	};
	rustc(&[
		"--crate-name",
		"engine_script_sdk",
		"--crate-type=rlib",
		"-O",
		"sdk.rs",
		"-o",
		"libengine_script_sdk.rlib",
	])?;
	rustc(&[
		"--crate-name",
		"project_script",
		"--crate-type=cdylib",
		"-O",
		"--extern",
		"engine_script_sdk=libengine_script_sdk.rlib",
		entry,
		"-o",
		"script.wasm",
	])?;
	let mut bytes = Vec::new();
	File::open(scratch.0.join("script.wasm"))
		.and_then(|file| {
			file.take(script_assets::MAX_SCRIPT_ARTIFACT_BYTES as u64 + 1)
				.read_to_end(&mut bytes)
		})
		.map_err(|error| error.to_string())?;
	if bytes.len() > script_assets::MAX_SCRIPT_ARTIFACT_BYTES {
		return Err(format!(
			"{path}: Compiled script exceeds the 8 MiB artifact limit"
		));
	}
	Ok(bytes)
}

fn compiler_command() -> Command {
	// Project code may use env! at compile time. Provide only toolchain and
	// OS paths. This limits environment inheritance, not filesystem access.
	let mut command = Command::new("rustc");
	command.env_clear();
	for name in [
		"PATH",
		"HOME",
		"RUSTUP_HOME",
		"RUSTUP_TOOLCHAIN",
		"CARGO_HOME",
		"TMPDIR",
		"TEMP",
		"TMP",
		"LD_LIBRARY_PATH",
		"DYLD_LIBRARY_PATH",
		"USERPROFILE",
		"LOCALAPPDATA",
		"APPDATA",
		"SYSTEMROOT",
		"WINDIR",
		"PATHEXT",
	] {
		if let Some(value) = std::env::var_os(name) {
			command.env(name, value);
		}
	}
	command
}

fn read_diagnostics(mut stderr: impl Read) -> io::Result<Vec<u8>> {
	let mut prefix = Vec::new();
	stderr
		.by_ref()
		.take(DIAGNOSTIC_LIMIT)
		.read_to_end(&mut prefix)?;
	// Keep the pipe draining even after the display limit so rustc can exit.
	io::copy(&mut stderr, &mut io::sink())?;
	Ok(prefix)
}

fn run_rustc(mut command: Command, entry: &str, asset: &str) -> Result<(), String> {
	let mut child = command
		.stdin(Stdio::null())
		.stdout(Stdio::null())
		.stderr(Stdio::piped())
		.spawn()
		.map_err(|error| format!("{asset}: Could not start rustc: {error}"))?;
	let stop = |child: &mut std::process::Child| {
		let _ = child.kill();
		let _ = child.wait();
	};
	let stderr = child.stderr.take().expect("piped rustc stderr");
	let reader = thread::Builder::new()
		.spawn(move || read_diagnostics(stderr))
		.map_err(|error| {
			stop(&mut child);
			format!("{asset}: Could not read rustc output: {error}")
		})?;
	let deadline = Instant::now() + COMPILER_TIMEOUT;
	let status = loop {
		match child.try_wait() {
			Ok(Some(status)) if reader.is_finished() => break status,
			Ok(_) => {}
			Err(error) => {
				stop(&mut child);
				return Err(format!("{asset}: Could not monitor rustc: {error}"));
			}
		}
		if Instant::now() >= deadline {
			stop(&mut child);
			return Err(format!(
				"{asset}: Script compilation took longer than 30 seconds"
			));
		}
		thread::sleep(Duration::from_millis(20));
	};
	let message = reader
		.join()
		.map_err(|_| format!("{asset}: Compiler diagnostic reader stopped"))?
		.map_err(|error| format!("{asset}: Could not read rustc output: {error}"))?;
	if status.success() {
		return Ok(());
	}
	let diagnostics = String::from_utf8_lossy(&message);
	// Only standalone script assets use the synthetic script.rs filename.
	let diagnostics = if entry == "script.rs" {
		diagnostics.replace("script.rs:", &format!("{asset}:"))
	} else {
		diagnostics.into_owned()
	};
	Err(format!(
		"{asset}: Rust script compilation failed\n{diagnostics}"
	))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn diagnostic_prefix_drains_the_entire_stream() {
		let mut input = io::Cursor::new(vec![b'x'; 1024 * 1024]);
		let result = read_diagnostics(&mut input).unwrap();
		assert_eq!(result.len() as u64, DIAGNOSTIC_LIMIT);
		assert_eq!(input.position(), 1024 * 1024);
		assert_eq!(read_diagnostics(&b"short"[..]).unwrap(), b"short");
	}

	#[test]
	#[ignore = "requires the wasm32-unknown-unknown Rust standard library"]
	fn embedded_behavior_blueprint_runs_in_a_gameplay_module() {
		use engine_script_runtime::{GameReader, GameWriter, GameplayModule};

		let root = Scratch::new().unwrap();
		let dir = root.0.join("gameplay");
		fs::create_dir(&dir).unwrap();
		fs::write(
			dir.join("sensor.rs"),
			r#"
			use engine_script_sdk::behavior::{Awareness, Blueprint, Intent, route};
			pub fn pursue(step: f32) -> bool {
				let rules = Blueprint { awareness: 3., chase: 6., near: 1., view_cos: 0.5, memory: 5 };
				let visible = rules.visible([0.; 3], step, [0., 0., 2.], false, true);
				let mut actor = Awareness::default();
				let intent = rules.decide(&mut actor, visible, false, false, true);
				let hop = route([0., 0.], [2., 0.], &[[1., 1.]], |a, b| b[0] - a[0] <= 1.);
				intent == Intent::Pursue && hop == Some([1., 1.])
			}
		"#,
		)
		.unwrap();
		fs::write(
			dir.join("main.rs"),
			r#"
			mod sensor;
			use engine_script_sdk::{Game, Gameplay};
			struct Rules;
			impl Gameplay for Rules {
				fn update(game: &mut Game<'_>) -> Result<(), String> {
					game.set("pursue", sensor::pursue(game.step_seconds()) as i32);
					Ok(())
				}
			}
			engine_script_sdk::export_gameplay!(Rules);
		"#,
		)
		.unwrap();
		let wasm = compile_gameplay(&root.0).unwrap();
		let module = GameplayModule::load(&wasm).unwrap();
		let mut input = GameWriter::default();
		input.byte(0);
		input.text("yard");
		input.float(1. / 60.);
		// Empty state, actions, triggers, objects, variables, runtime values, events, axes and characters.
		for _ in 0..9 {
			input.integer(0);
		}
		input.byte(0); // No pointer sample.
		input.byte(0); // No aim ray.
		let response = module.invoke(input).unwrap();
		let mut output = GameReader(&response);
		assert_eq!(output.byte().unwrap(), 0);
		assert_eq!(output.integer().unwrap(), 1);
		assert_eq!(output.byte().unwrap(), 0);
		assert_eq!(output.text(64).unwrap(), "pursue");
		assert_eq!(output.integer().unwrap(), 1);
		assert!(output.0.is_empty());
	}

	#[test]
	#[ignore = "requires the wasm32-unknown-unknown Rust standard library"]
	fn project_compiler_does_not_inherit_parent_build_variables() {
		// Cargo supplies a harmless marker to the test process.
		assert!(std::env::var_os("CARGO_MANIFEST_DIR").is_some());
		let source = r#"
            const _: () = assert!(option_env!("CARGO_MANIFEST_DIR").is_none());
            use engine_script_sdk::Script;
            #[derive(Default)]
            struct Behavior;
            impl Script for Behavior {}
            engine_script_sdk::export_script!(Behavior);
        "#;
		let bytes = compile("scripts/isolated.rs", source).unwrap();
		engine_script_runtime::ScriptModule::load(&bytes).unwrap();
	}
}
