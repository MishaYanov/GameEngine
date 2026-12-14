use super::*;
use crate::processes::Processes;

const REQUIRED_PACKAGES: [(&str, &str); 5] = [
	("compiler", "compiler"),
	("crates/script-runtime", "engine-script-runtime"),
	("crates/script-sdk", "engine-script-sdk"),
	("examples/native-game-examples", "native-game-examples"),
	(
		"examples/native-game-examples/cinder-oath-gameplay",
		"cinder-oath-gameplay",
	),
];

fn fixture(label: &str) -> (crate::tests::TestDirectory, PathBuf) {
	let root = crate::tests::test_directory(&format!("builder-{label}"));
	let source = root.join("source");
	fs::create_dir_all(&source).unwrap();
	for (folder, name) in [
		("apps/game", "game"),
		("crates/logger", "engine-logger"),
		("crates/renderer", "renderer"),
		("crates/runtime", "runtime"),
		("crates/bridge", "bridge"),
		("crates/engine-core", "engine-core"),
		("crates/gameplay-catalog", "gameplay-catalog"),
		("crates/courtyard-gameplay", "courtyard-gameplay"),
	]
	.into_iter()
	.chain(REQUIRED_PACKAGES)
	{
		fs::create_dir_all(source.join(folder).join("src")).unwrap();
		fs::write(
			source.join(folder).join("Cargo.toml"),
			format!("[package]\nname='{name}'\nversion='0.1.0'\nedition='2021'\n"),
		)
		.unwrap();
		fs::write(
			source
				.join(folder)
				.join("src")
				.join(if name == "game" { "main.rs" } else { "lib.rs" }),
			if name == "game" {
				"fn main() {}"
			} else {
				"pub fn ready() {}"
			},
		)
		.unwrap();
	}
	let assets = source.join("projects/cinder-oath/assets");
	fs::create_dir_all(&assets).unwrap();
	fs::write(assets.join("sample.png"), b"fixture").unwrap();
	fs::write(assets.join(".env"), b"excluded").unwrap();
	fs::create_dir_all(source.join("crates/renderer/shaders")).unwrap();
	fs::write(source.join("apps/game/build.rs"), "fn main() {}").unwrap();
	for path in [
		"crates/renderer/shaders/atmosphere.comp",
		"crates/renderer/shaders/normal-map.glsl",
		"examples/starter-projects/first-playable/project.json",
		"examples/starter-projects/first-playable/scene.json",
		"examples/starter-projects/first-playable/play-prompt.ui.json",
		"apps/editor-host/src-tauri/assets/primitives/cube.glb",
	] {
		let path = source.join(path);
		fs::create_dir_all(path.parent().unwrap()).unwrap();
		fs::write(path, b"{}").unwrap();
	}
	fs::write(source.join("crates/renderer/build.rs"), "fn main() {}").unwrap();
	(root, source)
}
fn input(source: &Path, destination: &Path) -> Input {
	Input {
		name: "fixture-game".into(),
		source: source.to_string_lossy().into_owned(),
		destination: destination.to_string_lossy().into_owned(),
		profile: "dev".into(),
		target: "local".into(),
		offline: true,
	}
}

mod generation;
mod preview;
