use super::super::{AssetId, PreparedPrimitive, fs, prepare_primitive};
use super::*;
use engine_core::{PrimitiveKind, biome::BiomePaletteItem};

#[test]
fn biome_rule_publication_preserves_prior_recipe_and_stable_model_mesh() {
	let parent = std::env::temp_dir().canonicalize().unwrap();
	let root = parent.join(format!("biome-revision-{}", AssetId::generate().as_str()));
	fs::create_dir(&root).unwrap();
	struct Fixture(std::path::PathBuf);
	impl Drop for Fixture {
		fn drop(&mut self) {
			if self.0.canonicalize().is_ok_and(|path| path == self.0) {
				let _ = fs::remove_dir_all(&self.0);
			}
		}
	}
	let _fixture = Fixture(root.clone());
	let bytes =
		include_bytes!("../../../../../apps/editor-host/src-tauri/assets/primitives/cube.glb");
	let pending = prepare_primitive(&root, PrimitiveKind::Cube, bytes).unwrap();
	let PreparedPrimitive::New(pending) = pending else {
		panic!("fresh catalog should prepare a model")
	};
	let model = pending.publish().unwrap();
	let mesh = &model.meshes[0].identity.as_ref().unwrap().id;
	let rule = BiomeRule {
		schema_version: 1,
		rule_id: AssetId::generate(),
		seed: 12,
		density_per_square_metre: 0.3,
		minimum_spacing_metres: 0.5,
		palette: vec![BiomePaletteItem {
			model: model.id.clone(),
			mesh: mesh.clone(),
			weight: 1.0,
		}],
		scale_range: [0.8, 1.4],
		yaw_range_degrees: [-180.0, 180.0],
		surface_layers: 1,
		elevation: [0.0, 15.0],
		slope_degrees: [0.0, 28.0],
		moisture: None,
	};
	let pending = prepare_biome_revision(&root, &rule).unwrap();
	let first = pending.entries().next().unwrap().clone();
	assert_ne!(first.id, rule.rule_id);
	assert_eq!(first.dependencies, [model.id.clone()]);
	assert!(!root.join(&first.path).exists());
	assert_eq!(pending.publish().unwrap(), [first.clone()]);
	let second_rule = BiomeRule {
		seed: 24,
		..rule.clone()
	};
	let second = prepare_biome_revision(&root, &second_rule)
		.unwrap()
		.publish()
		.unwrap()
		.remove(0);
	assert_ne!(second.id, first.id);
	let loaded = bridge::biome_asset::load_project(&root, &first.id).unwrap();
	assert_eq!(loaded.rule, rule);
	assert_eq!(&loaded.palette[0].mesh_id, mesh);
	assert_eq!(
		bridge::biome_asset::load_project(&root, &second.id)
			.unwrap()
			.rule,
		second_rule
	);
}
