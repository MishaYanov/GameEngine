use super::*;

fn root() -> std::path::PathBuf {
	Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../projects/cinder-oath/assets")
}

#[test]
fn catalog_model_and_base_material_have_distinct_nonempty_previews() {
	let model = preview(&root(), "actors/knight.glb", false, false)
		.unwrap()
		.unwrap();
	let material = preview(&root(), "actors/knight.glb", false, true)
		.unwrap()
		.unwrap();
	for image in [&model, &material] {
		assert_eq!(image.dimensions(), (160, 160));
		assert!(image.pixels().any(|p| p[3] == 255));
		assert!(image.pixels().any(|p| p[3] == 0));
	}
	assert_ne!(model, material);
}

#[test]
fn preview_rejects_uncatalogued_files_and_parent_paths() {
	assert!(preview(&root(), "../project.json", false, false).is_err());
	assert!(preview(&root(), "asset-catalog.json", false, false).is_err());
	assert!(preview(&root(), "../project.json", true, false).is_err());
}

#[test]
fn saved_scene_can_be_previewed_without_the_native_viewport() {
	let image = preview(&root(), "scenes/oath.json", true, false)
		.unwrap()
		.unwrap();
	assert!(image.pixels().any(|p| p[3] == 255));
}
