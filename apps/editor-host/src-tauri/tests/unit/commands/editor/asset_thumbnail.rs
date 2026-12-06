use super::*;

fn root() -> std::path::PathBuf {
	Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../projects/cinder-oath/assets")
}

#[test]
fn catalog_model_and_base_material_have_distinct_nonempty_previews() {
	let model = preview(&root(), "actors/knight.glb", false, false, None)
		.unwrap()
		.unwrap();
	let material = preview(&root(), "actors/knight.glb", false, true, None)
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
	assert!(preview(&root(), "../project.json", false, false, None).is_err());
	assert!(preview(&root(), "asset-catalog.json", false, false, None).is_err());
	assert!(preview(&root(), "../project.json", true, false, None).is_err());
}

#[test]
fn saved_scene_can_be_previewed_without_the_native_viewport() {
	let image = preview(&root(), "scenes/oath.json", true, false, None)
		.unwrap()
		.unwrap();
	assert!(image.pixels().any(|p| p[3] == 255));
}

#[test]
fn detailed_preview_renders_at_a_larger_size_and_rotates_the_saved_mesh() {
	let render = |material, angles| {
		preview(&root(), "actors/knight.glb", false, material, Some(angles))
			.unwrap()
			.unwrap()
	};
	let model = render(false, [0, 0]);
	assert_eq!(model.dimensions(), (384, 384));
	assert_ne!(model, render(false, [90, 30]));
	let material = render(true, [90, 30]);
	assert_eq!(material.dimensions(), model.dimensions());
	assert!(material.pixels().any(|p| p[3] == 255));
}
