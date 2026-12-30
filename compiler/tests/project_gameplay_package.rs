//! A project module is a generated dependency, separate from attached Rust scripts.

#[path = "../../tests/support/project_fixture.rs"]
mod project_fixture;

use std::{fs, path::PathBuf};

use compiler::{packaged_playable_fingerprint, prepare_project, stage_prepared_project};
use engine_core::{components::MAX_RUST_SCRIPT_BYTES, project::ProjectData};
use gameplay_catalog::project_gameplay::{ARTIFACT, ID};
use project_fixture::ProjectFixture;

const SOURCE: &str = r#"
mod rules;
use engine_script_sdk::{Game, Gameplay, export_gameplay};
struct Demo;
impl Gameplay for Demo {
    fn update(game: &mut Game<'_>) -> Result<(), String> {
        game.hud("Welcome", "Hello", rules::SCORE, false);
        Ok(())
    }
}
export_gameplay!(Demo);
"#;

fn setup() -> (ProjectFixture, ProjectData, PathBuf) {
	let fixture = ProjectFixture::new("camera-room");
	let mut project = ProjectData::load(&fixture.manifest_path()).unwrap();
	project.gameplay_module = Some(ID.into());
	let assets = fixture.manifest_path().parent().unwrap().join("assets");
	fs::create_dir(assets.join("gameplay")).unwrap();
	(fixture, project, assets)
}

#[test]
fn gameplay_tree_is_sorted_and_shares_one_source_budget() {
	use bridge::script_assets::gameplay_sources;

	let (_fixture, _, assets) = setup();
	for directory in ["gameplay/a", "gameplay/b"] {
		fs::create_dir(assets.join(directory)).unwrap();
		fs::write(assets.join(directory).join("mod.rs"), "").unwrap();
	}
	fs::write(assets.join("gameplay/main.rs"), "").unwrap();
	fs::write(assets.join("gameplay/b/readme.txt"), "").unwrap();
	assert_eq!(
		gameplay_sources(&assets).unwrap(),
		["gameplay/a/mod.rs", "gameplay/b/mod.rs", "gameplay/main.rs"].map(PathBuf::from)
	);
	for index in 0..61 {
		fs::write(assets.join(format!("gameplay/a/m{index}.rs")), "").unwrap();
	}
	assert_eq!(gameplay_sources(&assets).unwrap().len(), 64);
	fs::write(assets.join("gameplay/b/extra.rs"), "").unwrap();
	assert!(
		gameplay_sources(&assets)
			.unwrap_err()
			.contains("64 Rust files")
	);
}

#[cfg(unix)]
#[test]
fn gameplay_tree_rejects_linked_module_directories() {
	let (_fixture, _, assets) = setup();
	fs::write(assets.join("gameplay/main.rs"), "").unwrap();
	std::os::unix::fs::symlink(&assets, assets.join("gameplay/linked")).unwrap();
	assert!(
		bridge::script_assets::gameplay_sources(&assets)
			.unwrap_err()
			.contains("symbolic")
	);
}

#[test]
fn invalid_nested_source_identifies_the_authored_path_before_compilation() {
	let (_fixture, project, assets) = setup();
	fs::write(assets.join("gameplay/main.rs"), SOURCE).unwrap();
	fs::create_dir(assets.join("gameplay/rules")).unwrap();
	let path = "gameplay/rules/mod.rs";
	fs::write(assets.join(path), [0xff]).unwrap();
	let error = prepare_project(&project, &assets).err().unwrap();
	assert!(error.contains(path), "{error}");
}

#[test]
#[ignore = "requires the wasm32-unknown-unknown Rust standard library"]
fn project_audio_preserves_each_fixed_step_and_does_not_replay_history() {
	use engine_core::{
		SceneData,
		asset_catalog::AssetId,
		audio_clip::AudioClipRef,
		components::{
			AudioEventBinding, AudioSourceComponent, AudioSourcePlayback, AudioSourceSettings,
			AudioSourceSpatial, ComponentId,
		},
		game_session::GameSession,
		scene_audio::AudioOnsetCause,
	};
	use gameplay_catalog::project_scripts::ScriptSource;
	use std::sync::Arc;

	let (_fixture, mut project, assets) = setup();
	project.gameplay_settings = Some(serde_json::json!({"events": ["foot.rock", "ignored"]}));
	fs::write(
		assets.join("gameplay/main.rs"),
		r#"
use engine_script_sdk::{Game, Gameplay, export_gameplay};
struct Steps;
impl Gameplay for Steps {
    fn update(game: &mut Game<'_>) -> Result<(),String> {
        let step = game.get("steps");
        if step < 2 {
            game.emit("ignored", [0.; 3], 0);
            game.emit("foot.rock", [step as f32, 0., 2.], 1);
            game.emit("foot.rock", [step as f32, 0., 2.], 1);
        }
        game.set("steps", step+1);
        Ok(())
    }
}
export_gameplay!(Steps);
"#,
	)
	.unwrap();
	let scene = project.startup_scene_id.clone();
	let mut data = SceneData::from_json(
		&fs::read_to_string(assets.join(project.scene_path(&scene).unwrap())).unwrap(),
	)
	.unwrap();
	let clip = AssetId::generate();
	data.entities[0].audio_source = Some(Box::new(AudioSourceComponent {
		id: ComponentId::new("audio").unwrap(),
		enabled: true,
		settings: AudioSourceSettings {
			clip: Some(AudioClipRef {
				asset: clip.clone(),
			}),
			playback: AudioSourcePlayback::OnEvent,
			event: Some(AudioEventBinding::ProjectEvent {
				name: "foot.rock".into(),
			}),
			spatial: AudioSourceSpatial::Spatial { near: 1., far: 30. },
			..Default::default()
		},
	}));
	let factory =
		gameplay_catalog::project_resolver(&assets, ScriptSource::Rust)(&project).unwrap();
	let mut run =
		GameSession::with_factory_for_scene(Arc::new(project), scene, Arc::new(data), factory)
			.unwrap();
	run.set_animation_resolver(Arc::new(move |scene| {
		bridge::animation_asset::prepare_scene(&assets, scene)
	}))
	.unwrap();
	let onsets = run.tick(2. / 60.).unwrap().audio_onsets;
	assert_eq!(onsets.len(), 4);
	for (i, onset) in onsets.iter().enumerate() {
		assert_eq!(onset.tick, (i / 2 + 1) as u64);
		assert_eq!(onset.voice.clip, clip);
		assert_eq!(
			onset.cause,
			AudioOnsetCause::ProjectEvent {
				name: "foot.rock".into(),
				position: [(i / 2) as f32, 0., 2.],
				occurrence: (i % 2) as u32
			}
		);
	}
	assert!(run.tick(0.).unwrap().audio_onsets.is_empty());
	assert!(run.tick(1. / 60.).unwrap().audio_onsets.is_empty());
}

#[test]
#[ignore = "requires the wasm32-unknown-unknown Rust standard library"]
fn rejected_wasm_step_preserves_world_hud_values_and_last_checkpoint() {
	use engine_core::{
		SceneData,
		game_session::GameSession,
		ui_document::{UiBinding, UiField, UiSource, UiValue},
	};
	use gameplay_catalog::{
		project_gameplay::{Checkpoint, Progress},
		project_scripts::ScriptSource,
	};
	use std::sync::Arc;

	let (_fixture, mut project, assets) = setup();
	project.gameplay_settings = Some(serde_json::json!({
		"objects":["player","gone"], "save_id":"roundtrip", "save_version":1
	}));
	fs::write(
		assets.join("gameplay/main.rs"),
		r#"
use engine_script_sdk::{Game, Gameplay, export_gameplay};
struct Rules;
impl Gameplay for Rules {
    fn update(game: &mut Game<'_>) -> Result<(),String> {
        let score = game.get("score")+1;
        game.set("score",score);
        game.hud("Test","",score,false);
        game.save();
        if score > 1 {
            game.visible("player",false);
            game.visible("gone",false);
        }
        Ok(())
    }
}
export_gameplay!(Rules);
"#,
	)
	.unwrap();
	let scene = project.startup_scene_id.clone();
	let data = SceneData::from_json(
		&fs::read_to_string(assets.join(project.scene_path(&scene).unwrap())).unwrap(),
	)
	.unwrap();
	let factory =
		gameplay_catalog::project_resolver(&assets, ScriptSource::Rust)(&project).unwrap();
	let mut run =
		GameSession::with_factory_for_scene(Arc::new(project), scene, Arc::new(data), factory)
			.unwrap();
	run.set_animation_resolver(Arc::new(move |scene| {
		bridge::animation_asset::prepare_scene(&assets, scene)
	}))
	.unwrap();
	run.tick(1.0 / 60.0).unwrap();
	let before = run.active().document();
	let save = run
		.progress::<Progress>()
		.unwrap()
		.checkpoint()
		.unwrap()
		.clone();
	let encoded = save.encode().unwrap();
	assert_eq!(Checkpoint::decode(&encoded, 1).unwrap(), *save);
	assert!(Checkpoint::decode(&encoded, 2).is_err());
	let error = run.tick(1.0 / 60.0).unwrap_err();
	assert!(error.contains("gone"), "{error}");
	assert_eq!(run.active().document(), before);
	assert_eq!(run.status().gameplay.unwrap().score, Some(1));
	assert_eq!(
		run.ui_value(&UiBinding {
			source: UiSource::Gameplay,
			target: Some("score".into()),
			field: UiField::Value
		}),
		Some(UiValue::Integer(1))
	);
	assert_eq!(
		run.progress::<Progress>().unwrap().checkpoint(),
		Some(&save)
	);
}

#[test]
#[ignore = "requires the wasm32-unknown-unknown Rust standard library"]
fn editor_reloads_siblings_without_losing_progress_and_rejects_bad_replacements() {
	use engine_core::{
		Engine, EngineBuilder, SceneData,
		command::{EditorCommandDto as Command, EditorCommandRequest},
	};
	use gameplay_catalog::{
		project_gameplay::{Progress, reload_status, tick_editor},
		project_scripts::ScriptSource,
	};
	use std::{
		sync::Arc,
		thread,
		time::{Duration, Instant},
	};

	fn wait_for(engine: &mut Engine, phase: &str, count: u32) -> Option<String> {
		let deadline = Instant::now() + Duration::from_secs(65);
		loop {
			tick_editor(engine, 1.0 / 60.0).unwrap();
			let status = reload_status(engine.session());
			if status.0 == phase && status.1 == count {
				return status.2;
			}
			assert!(
				Instant::now() < deadline,
				"expected {phase}/{count}, got {status:?}"
			);
			thread::sleep(Duration::from_millis(20));
		}
	}

	let (_fixture, project, assets) = setup();
	let entry = assets.join("gameplay/main.rs");
	fs::create_dir(assets.join("gameplay/rules")).unwrap();
	fs::write(
		assets.join("gameplay/rules.rs"),
		"mod script; pub use script::SCORE;",
	)
	.unwrap();
	let rules = assets.join("gameplay/rules/script.rs");
	let source = SOURCE.replace(
		"game.hud(",
		"game.set(\"ticks\",game.get(\"ticks\")+1); game.hud(",
	);
	fs::write(&entry, &source).unwrap();
	fs::write(&rules, "pub const SCORE: i32 = 1;").unwrap();
	let scene = SceneData::from_json(
		&fs::read_to_string(assets.join(project.startup_scene_path().unwrap())).unwrap(),
	)
	.unwrap();
	let mut engine = EngineBuilder::new(scene, project)
		.module_resolver(gameplay_catalog::project_resolver(
			&assets,
			ScriptSource::Editor,
		))
		.animation_resolver(Arc::new(move |scene| {
			bridge::animation_asset::prepare_scene(&assets, scene)
		}))
		.build()
		.unwrap();
	engine
		.execute(EditorCommandRequest {
			expected_revision: engine.session().revision(),
			command: Command::StartPlay,
		})
		.unwrap();
	tick_editor(&mut engine, 1.0 / 60.0).unwrap();
	let run = engine.play_status().unwrap().run_id;
	let score = |engine: &Engine| engine.play_status().unwrap().gameplay.unwrap().score;
	assert_eq!(score(&engine), Some(1));
	fs::write(&rules, "invalid source").unwrap();
	assert!(
		wait_for(&mut engine, "error", 0)
			.unwrap()
			.replace('\\', "/")
			.contains("rules/script.rs")
	);
	assert_eq!(score(&engine), Some(1));
	fs::write(&rules, "pub const SCORE: i32 = 9;").unwrap();
	wait_for(&mut engine, "applied", 1);
	assert_eq!(score(&engine), Some(9));
	let ticks = |engine: &Engine| {
		engine
			.session()
			.play_progress::<Progress>()
			.unwrap()
			.values()["ticks"]
	};
	assert!(ticks(&engine) > 1);

	let before = ticks(&engine);
	fs::write(
		&entry,
		source.replace("Ok(())", "Err(\"bad update\".into())"),
	)
	.unwrap();
	assert!(
		wait_for(&mut engine, "error", 1)
			.unwrap()
			.contains("bad update")
	);
	assert_eq!(score(&engine), Some(9));
	assert!(ticks(&engine) > before);
	fs::write(&entry, source.replace("rules::SCORE", "rules::SCORE+1")).unwrap();
	wait_for(&mut engine, "applied", 2);
	assert_eq!(score(&engine), Some(10));
	assert_eq!(engine.play_status().unwrap().run_id, run);
	engine
		.execute(EditorCommandRequest {
			expected_revision: engine.session().revision(),
			command: Command::StopPlay,
		})
		.unwrap();
	assert_eq!(reload_status(engine.session()), ("idle", 0, None));
}

#[test]
fn authoring_requires_source_even_when_a_compiled_artifact_exists() {
	let (_fixture, mut project, assets) = setup();
	fs::write(assets.join(ARTIFACT), b"stale Wasm").unwrap();
	let error = prepare_project(&project, &assets).err().unwrap();
	assert!(error.contains("gameplay/main.rs"), "{error}");
	fs::write(
		assets.join("gameplay/main.rs"),
		[b'a'; MAX_RUST_SCRIPT_BYTES + 1],
	)
	.unwrap();
	let error = prepare_project(&project, &assets).err().unwrap();
	assert!(error.contains("gameplay/main.rs"), "{error}");
	project.gameplay_module = None;
	prepare_project(&project, &assets).unwrap();
}

#[test]
#[ignore = "requires the wasm32-unknown-unknown Rust standard library"]
fn editable_templates_keep_the_gameplay_tree_independent() {
	let (fixture, project, assets) = setup();
	fs::write(fixture.manifest_path(), project.to_json().unwrap()).unwrap();
	fs::write(assets.join("gameplay/main.rs"), SOURCE).unwrap();
	fs::create_dir(assets.join("gameplay/rules")).unwrap();
	let path = "gameplay/rules/mod.rs";
	let original = "pub const SCORE: i32 = 3;";
	fs::write(assets.join(path), original).unwrap();
	let copy = compiler::create_authoring_project_from_template(
		"Editable",
		assets.parent().unwrap().to_str().unwrap(),
		&fixture.manifest_path(),
	)
	.unwrap();
	let copied = copy.join("assets");
	assert_eq!(
		fs::read_to_string(copied.join("gameplay/main.rs")).unwrap(),
		SOURCE
	);
	assert_eq!(fs::read_to_string(copied.join(path)).unwrap(), original);
	fs::write(copied.join(path), "pub const SCORE: i32 = 7;").unwrap();
	assert_eq!(fs::read_to_string(assets.join(path)).unwrap(), original);
}

#[test]
#[ignore = "requires the wasm32-unknown-unknown Rust standard library"]
fn project_modules_export_only_wasm_and_track_all_inputs() {
	let (_fixture, project, assets) = setup();
	let entry = assets.join("gameplay/main.rs");
	fs::create_dir_all(assets.join("gameplay/rules/score")).unwrap();
	fs::write(
		assets.join("gameplay/rules/mod.rs"),
		"mod score; pub use score::SCORE;",
	)
	.unwrap();
	let rules = assets.join("gameplay/rules/score/mod.rs");
	fs::write(&entry, SOURCE).unwrap();
	fs::write(&rules, "pub const SCORE: i32 = 1;").unwrap();
	let prepared = prepare_project(&project, &assets).unwrap();
	let fingerprint = prepared.playable_fingerprint().unwrap();
	let exports = assets.parent().unwrap().join("exports");
	fs::create_dir(&exports).unwrap();
	let output = exports.to_str().unwrap();

	fs::write(&rules, "pub const SCORE: i32 = 2;").unwrap();
	let error = stage_prepared_project(&prepared, output).err().unwrap();
	assert!(error.contains("mod.rs"), "{error}");
	assert_eq!(fs::read_dir(&exports).unwrap().count(), 0);
	assert_ne!(
		prepare_project(&project, &assets)
			.unwrap()
			.playable_fingerprint()
			.unwrap(),
		fingerprint
	);

	fs::write(&rules, "pub const SCORE: i32 = 1;").unwrap();
	let new_module = assets.join("gameplay/rules/score.rs");
	fs::write(&new_module, "").unwrap();
	let error = stage_prepared_project(&prepared, output).err().unwrap();
	assert!(error.contains("score.rs"), "{error}");
	fs::remove_file(&new_module).unwrap();
	let staged = stage_prepared_project(&prepared, output).unwrap();
	let packaged = staged.path().join("assets");
	assert!(!packaged.join("gameplay/rules").exists());
	assert!(!packaged.join("gameplay/main.rs").exists());
	assert!(
		fs::read(packaged.join(ARTIFACT))
			.unwrap()
			.starts_with(b"\0asm")
	);
	assert_eq!(
		packaged_playable_fingerprint(&project, &packaged).unwrap(),
		fingerprint
	);

	fs::write(packaged.join(ARTIFACT), b"corrupt").unwrap();
	assert!(packaged_playable_fingerprint(&project, &packaged).is_err());
	let receipts = prepared.into_playable_source_receipts();
	receipts.verify().unwrap();
	fs::write(entry, "fn broken() {").unwrap();
	assert!(receipts.verify().unwrap_err().contains("main.rs"));
	let error = prepare_project(&project, &assets).err().unwrap();
	assert!(error.contains("gameplay/main.rs"), "{error}");
}
