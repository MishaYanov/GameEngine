//! Check that authored game UI and widget scripts survive a project export.

use std::{
	fs,
	path::{Path, PathBuf},
};

use engine_core::{
	SceneData,
	asset_catalog::{AssetCatalog, AssetId, AssetKind, CATALOG_FILE, PersistentAsset},
	project::ProjectData,
	scene_data::CURRENT_SCHEMA_VERSION,
	ui_document::{UiAction, UiBinding, UiDocument, UiField, UiKind, UiSource, UiValue, UiWidget},
};
use gameplay_catalog::project_scripts::{WidgetEvent, WidgetProgram};
use sha2::{Digest, Sha256};

const SCENE_PATH: &str = "scenes/main.json";
const HUD_PATH: &str = "ui/hud.ui.json";
const PAUSE_PATH: &str = "ui/pause.ui.json";
const IMAGE_PATH: &str = "textures/reticle.png";
const SCRIPT_PATH: &str = "scripts/hud.rs";
const IMAGE: &[u8] = include_bytes!("fixtures/sky-panorama-4x2.png");

const SCRIPT: &str = r#"// engine-script {"label":"HUD fixture","receive_local_actions":false}
use engine_script_sdk::{Context, Script};

#[derive(Default)]
struct Hud {
    changes: u8,
}

impl Script for Hud {
    fn on_widget_mount(&mut self, context: &mut Context<'_>) {
        context.set_widget_text("Mounted");
    }

    fn on_widget_binding_changed(&mut self, context: &mut Context<'_>) {
        self.changes += 1;
        let health = context.number("current_hp").unwrap();
        let maximum = context.number("max_hp").unwrap();
        if health > maximum {
            // A binding change cannot activate a gameplay action.
            context.activate_widget_action();
            return;
        }
        context.set_widget_text(&format!("{health}/{maximum} (update {})", self.changes));
        context.set_widget_opacity(health / maximum);
    }

    fn on_widget_activate(&mut self, context: &mut Context<'_>) {
        context.set_widget_visible(false);
        context.activate_widget_action();
    }

    fn on_widget_unmount(&mut self, context: &mut Context<'_>) {
        context.set_widget_text("Unmounted");
    }

    fn read_state(&mut self, state: &[u8]) -> Result<(), String> {
        match state {
            [] => Ok(()),
            [changes] => {
                self.changes = *changes;
                Ok(())
            }
            _ => Err("Invalid HUD state".into()),
        }
    }

    fn write_state(&self) -> Vec<u8> {
        vec![self.changes]
    }
}

engine_script_sdk::export_script!(Hud);
"#;

struct Fixture {
	directory: PathBuf,
	project: ProjectData,
	catalog: AssetCatalog,
	hud: UiDocument,
	pause: UiDocument,
	image_id: AssetId,
	script_id: AssetId,
}

impl Fixture {
	fn new() -> Self {
		let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
			.join("../target")
			.join(format!("ui-package-{}", AssetId::generate().as_str()));
		for path in [
			"assets/scenes",
			"assets/ui",
			"assets/textures",
			"assets/scripts",
			"exports",
		] {
			fs::create_dir_all(directory.join(path)).unwrap();
		}
		let root = directory.join("assets");
		let scene = SceneData {
			schema_version: CURRENT_SCHEMA_VERSION,
			entities: Vec::new(),
			bindings: Default::default(),
			camera: Default::default(),
			default_game_camera: None,
			lights: Vec::new(),
			organization: Default::default(),
			navigation: None,
			environment: Default::default(),
		};
		fs::write(root.join(SCENE_PATH), scene.to_json().unwrap()).unwrap();

		let image = asset(IMAGE_PATH, AssetKind::Texture, IMAGE);
		let script = asset(SCRIPT_PATH, AssetKind::RustScript, SCRIPT.as_bytes());
		fs::write(root.join(IMAGE_PATH), IMAGE).unwrap();
		fs::write(root.join(SCRIPT_PATH), SCRIPT).unwrap();

		let hud = UiDocument {
			schema_version: 1,
			reference_size: [1920., 1080.],
			widgets: vec![
				UiWidget {
					image: Some(image.id.clone()),
					..widget("reticle", UiKind::Crosshair)
				},
				UiWidget {
					binding: Some(UiBinding {
						source: UiSource::LocalPlayer,
						target: None,
						field: UiField::Health,
					}),
					script: Some(script.id.clone()),
					..widget("health", UiKind::ProgressBar)
				},
			],
		};
		let pause = UiDocument {
			widgets: vec![UiWidget {
				text: "Retry".into(),
				script: Some(script.id.clone()),
				action: Some(UiAction::Restart),
				..widget("retry", UiKind::Button)
			}],
			..hud.clone()
		};
		let hud_json = hud.to_json().unwrap();
		let pause_json = pause.to_json().unwrap();
		let hud_asset = asset(HUD_PATH, AssetKind::UiDocument, hud_json.as_bytes());
		let pause_asset = asset(PAUSE_PATH, AssetKind::UiDocument, pause_json.as_bytes());
		fs::write(root.join(HUD_PATH), &hud_json).unwrap();
		fs::write(root.join(PAUSE_PATH), &pause_json).unwrap();

		let mut project = ProjectData::for_scene("Widget package", SCENE_PATH, &scene).unwrap();
		project.game_hud = Some(hud_asset.id.clone());
		project.game_pause_ui = Some(pause_asset.id.clone());
		let image_id = image.id.clone();
		let script_id = script.id.clone();
		let catalog = AssetCatalog {
			schema_version: 1,
			assets: vec![image, script, hud_asset, pause_asset],
		};
		fs::write(root.join(CATALOG_FILE), catalog.to_json().unwrap()).unwrap();
		Self {
			directory,
			project,
			catalog,
			hud,
			pause,
			image_id,
			script_id,
		}
	}

	fn assets(&self) -> PathBuf {
		self.directory.join("assets")
	}
}

impl Drop for Fixture {
	fn drop(&mut self) {
		let _ = fs::remove_dir_all(&self.directory);
	}
}

fn widget(id: &str, kind: UiKind) -> UiWidget {
	UiWidget {
		id: id.into(),
		label: id.into(),
		parent: None,
		kind,
		anchor: [0.5; 2],
		anchor_max: None,
		pivot: [0.5; 2],
		offset: [0.; 2],
		size: [20.; 2],
		color: [1.; 4],
		visible: true,
		text: String::new(),
		image: None,
		value: 0.,
		binding: None,
		action: None,
		script: None,
	}
}

fn asset(path: &str, kind: AssetKind, contents: &[u8]) -> PersistentAsset {
	PersistentAsset {
		id: AssetId::generate(),
		path: path.into(),
		kind,
		revision: 1,
		fingerprint: format!("{:x}", Sha256::digest(contents)),
		bytes: contents.len() as u64,
		aliases: Vec::new(),
		source_path: None,
		meshes: Vec::new(),
		dependencies: Vec::new(),
	}
}

#[test]
fn ui_export_rejects_wrong_asset_kinds_with_the_widget_id() {
	let fixture = Fixture::new();
	let root = fixture.assets();
	let mut hud = fixture.hud.clone();
	hud.widgets[0].image = Some(fixture.script_id.clone());
	let source = hud.to_json().unwrap();
	let mut catalog = fixture.catalog.clone();
	let hud_asset = catalog
		.assets
		.iter_mut()
		.find(|entry| entry.path == HUD_PATH)
		.unwrap();
	hud_asset.fingerprint = format!("{:x}", Sha256::digest(source.as_bytes()));
	hud_asset.bytes = source.len() as u64;
	fs::write(root.join(HUD_PATH), source).unwrap();
	fs::write(root.join(CATALOG_FILE), catalog.to_json().unwrap()).unwrap();
	let error = compiler::prepare_project(&fixture.project, &root)
		.err()
		.unwrap();
	assert!(
		error.contains("reticle") && error.contains("Texture"),
		"{error}"
	);

	let mut invalid_project = fixture.project.clone();
	invalid_project.game_hud = None;
	invalid_project.game_pause_ui = Some(fixture.image_id.clone());
	let error = compiler::prepare_project(&invalid_project, &root)
		.err()
		.unwrap();
	assert!(
		error.contains("UiDocument") && error.contains(fixture.image_id.as_str()),
		"{error}"
	);
}

#[test]
#[ignore = "compiles a project script using the rustc wasm32-unknown-unknown target"]
fn hud_pause_texture_and_widget_script_survive_export_with_equivalent_hooks() {
	let fixture = Fixture::new();
	let root = fixture.assets();
	let prepared = compiler::prepare_project(&fixture.project, &root).unwrap();
	let destination = fixture.directory.join("exports");
	let staged =
		compiler::stage_prepared_project(&prepared, destination.to_str().unwrap()).unwrap();
	let packaged_root = staged.path().join("assets");
	let packaged_project = ProjectData::load(staged.path().join("project.json")).unwrap();
	assert_eq!(packaged_project.game_hud, fixture.project.game_hud);
	assert_eq!(
		packaged_project.game_pause_ui,
		fixture.project.game_pause_ui
	);

	for assets in [&root, &packaged_root] {
		for (id, expected) in [
			(packaged_project.game_hud.as_ref().unwrap(), &fixture.hud),
			(
				packaged_project.game_pause_ui.as_ref().unwrap(),
				&fixture.pause,
			),
		] {
			let (_, document) = bridge::ui_document::load_project(assets, id).unwrap();
			assert_eq!(&document, expected);
		}
		assert_eq!(fs::read(assets.join(IMAGE_PATH)).unwrap(), IMAGE);
	}
	let packaged_wasm =
		packaged_root.join(bridge::script_assets::artifact_path(&fixture.script_id));
	assert!(fs::read(packaged_wasm).unwrap().starts_with(b"\0asm"));

	for (assets, packaged) in [(&root, false), (&packaged_root, true)] {
		let program = WidgetProgram::load(assets, &fixture.script_id, packaged).unwrap();
		let mut health = program.instantiate();
		let mut retry = program.instantiate();
		for (name, script) in [("health", &mut health), ("retry", &mut retry)] {
			let mounted = script.run(name, WidgetEvent::Mount, None).unwrap();
			assert_eq!(mounted.text.as_deref(), Some("Mounted"));
			assert!(!mounted.activated);
		}
		let data = |current| {
			Some(UiValue::Health {
				current,
				maximum: 100.,
			})
		};
		let changed = health
			.run("health", WidgetEvent::BindingChanged, data(75.))
			.unwrap();
		assert_eq!(changed.opacity, Some(0.75));
		assert_eq!(changed.text.as_deref(), Some("75/100 (update 1)"));
		let rejected = health
			.run("health", WidgetEvent::BindingChanged, data(125.))
			.err()
			.unwrap();
		assert!(
			rejected.contains("health") && rejected.contains("BindingChanged"),
			"{rejected}"
		);
		let recovered = health
			.run("health", WidgetEvent::BindingChanged, data(50.))
			.unwrap();
		assert_eq!(recovered.text.as_deref(), Some("50/100 (update 2)"));
		let independent = retry
			.run("retry", WidgetEvent::BindingChanged, data(10.))
			.unwrap();
		assert_eq!(independent.text.as_deref(), Some("10/100 (update 1)"));

		let clicked = retry.run("retry", WidgetEvent::Activate, None).unwrap();
		assert!(clicked.activated);
		assert_eq!(clicked.visible, Some(false));
		let unmounted = retry.run("retry", WidgetEvent::Unmount, None).unwrap();
		assert_eq!(unmounted.text.as_deref(), Some("Unmounted"));
	}
}
