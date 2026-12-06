use compiler::{prepare_project, stage_prepared_project};
use engine_core::{
	asset_catalog::{AssetCatalog, AssetId, CATALOG_FILE},
	project::ProjectData,
	scene_data::SceneData,
};
use std::{fs, path::PathBuf};

#[test]
fn playable_fingerprint_survives_export_and_changes_with_playable_content() {
	let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
		"playtest-identity-{}",
		AssetId::generate().as_str()
	));
	fs::create_dir(&root).unwrap();
	struct TempProject(PathBuf);
	impl Drop for TempProject {
		fn drop(&mut self) {
			if self.0.canonicalize().is_ok_and(|path| path == self.0) {
				let _ = fs::remove_dir_all(&self.0);
			}
		}
	}
	let _temp = TempProject(root.clone());
	let assets = root.join("assets");
	fs::create_dir_all(assets.join("scenes")).unwrap();
	let scene_path = "scenes/route.json";
	let mut scene =
		SceneData::from_json(include_str!("../../apps/game/assets/scenes/robots.json")).unwrap();
	scene.entities.clear();
	scene.bindings.clear();
	scene.default_game_camera = None;
	scene.camera.follow = None;
	fs::write(assets.join(scene_path), scene.to_json().unwrap()).unwrap();
	let project = ProjectData::for_scene("Playtest Identity", scene_path, &scene).unwrap();
	let prepared = prepare_project(&project, &assets).unwrap();
	let first = prepared.playable_fingerprint().unwrap();
	let package = stage_prepared_project(&prepared, root.to_str().unwrap()).unwrap();
	let exported = prepare_project(&project, &package.path().join("assets")).unwrap();
	assert_eq!(first, exported.playable_fingerprint().unwrap());
	let receipts = prepared.into_playable_source_receipts();
	receipts.verify().unwrap();
	let catalog_path = assets.join(CATALOG_FILE);
	fs::write(&catalog_path, AssetCatalog::default().to_json().unwrap()).unwrap();
	let error = receipts.verify().unwrap_err();
	assert!(error.contains("catalog appeared"), "{error}");
	fs::remove_file(catalog_path).unwrap();
	fs::write(
		assets.join("unreferenced.bin"),
		b"ignored by playable closure",
	)
	.unwrap();
	assert_eq!(
		first,
		prepare_project(&project, &assets)
			.unwrap()
			.playable_fingerprint()
			.unwrap()
	);
	scene.camera.position[0] += 1.0;
	fs::write(assets.join(scene_path), scene.to_json().unwrap()).unwrap();
	assert_ne!(
		first,
		prepare_project(&project, &assets)
			.unwrap()
			.playable_fingerprint()
			.unwrap()
	);
}
