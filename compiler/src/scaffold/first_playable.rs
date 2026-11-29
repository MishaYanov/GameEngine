//! Publish the editable First Playable starter using the generic engine.
use engine_core::{
	asset_catalog::{AssetCatalog, AssetId, AssetKind, CATALOG_FILE, MeshSignature, PersistentAsset},
	scene_data::SceneData,
	ui_document::UiDocument,
};
use sha2::{Digest, Sha256};

use super::{
	BLANK_SCENE_PATH, PathBuf, ProjectData, fs, project_json, project_path, write_new,
	write_project,
};

const MANIFEST: &str = include_str!("../../../examples/starter-projects/first-playable/project.json");
const SCENE: &str = include_str!("../../../examples/starter-projects/first-playable/scene.json");
const HUD: &[u8] =
	include_bytes!("../../../examples/starter-projects/first-playable/play-prompt.ui.json");
const BLOCK: &[u8] =
	include_bytes!("../../../apps/editor-host/src-tauri/assets/primitives/cube.glb");
const BLOCK_PATH: &str = "models/block.glb";
const BLOCK_ID: &str = "74d901d0-5676-46bd-ae0a-d62a39c2a67c";
const HUD_PATH: &str = "ui/play-prompt.ui.json";

/// Create a new project that can run in the generic Player and be edited normally.
pub fn create_first_playable_project(name: &str, destination: &str) -> Result<PathBuf, String> {
	let path = project_path(name, destination)?;
	let scene = SceneData::from_json(SCENE)?;
	let hud_id = AssetId::generate();
	UiDocument::from_json(HUD)?;
	let mut project = ProjectData::from_json(MANIFEST)?;
	project.name = name.trim().to_owned();
	project.validate_scene(&scene)?;
	project.game_hud = Some(hud_id.clone());
	let mut block = record(AssetId::new(BLOCK_ID)?, BLOCK_PATH, AssetKind::Model, BLOCK);
	block.meshes.push(MeshSignature {
		index: 0,
		name: "Block".into(),
		primitives: 1,
		identity: None,
	});
	let catalog = AssetCatalog {
		assets: vec![
			block,
			record(hud_id, HUD_PATH, AssetKind::UiDocument, HUD),
		],
		..Default::default()
	}
	.to_json()?;
	let scene = scene.to_json()?;
	let manifest = project_json(&project)?;
	write_project(path, |root| {
		let assets = root.join("assets");
		for directory in ["models", "scenes", "ui"] {
			fs::create_dir_all(assets.join(directory))?;
		}
		write_new(&assets.join(BLOCK_PATH), BLOCK)?;
		write_new(&assets.join(HUD_PATH), HUD)?;
		write_new(&assets.join(BLANK_SCENE_PATH), scene.as_bytes())?;
		write_new(&assets.join(CATALOG_FILE), catalog.as_bytes())?;
		write_new(&root.join("project.json"), manifest.as_bytes())
	})
}

fn record(id: AssetId, path: &str, kind: AssetKind, source: &[u8]) -> PersistentAsset {
	PersistentAsset {
		id,
		path: path.into(),
		kind,
		aliases: Vec::new(),
		revision: 1,
		fingerprint: format!("{:x}", Sha256::digest(source)),
		bytes: source.len() as u64,
		source_path: None,
		meshes: Vec::new(),
		dependencies: Vec::new(),
	}
}
