use super::*;
use runtime::{
	assets::project_assets::{migrate_catalog, prepare_reimport_with_references},
	visibility::{LodMesh, MeshLodChain, MeshLodVariant, VisibilitySettings},
};

#[test]
fn authored_mesh_visibility_validates_assets_and_survives_history_and_reopen() {
	let fixture = Fixture::new();
	let manifest = fixture.write_project("scenes/main.json");
	let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../game/assets/props");
	for name in ["sphere.glb", "cube.glb"] {
		fs::copy(source.join(name), fixture.0.join("models").join(name)).unwrap();
	}
	let catalog = migrate_catalog(&fixture.0).unwrap();
	let tracked = |path| {
		let asset = catalog.by_path(path).unwrap();
		LodMesh {
			model: asset.id.clone(),
			mesh: asset.meshes[0].identity.as_ref().unwrap().id.clone(),
		}
	};
	let base = tracked("models/sphere.glb");
	let low = tracked("models/cube.glb");
	let settings = VisibilitySettings {
		mesh_lods: vec![MeshLodChain {
			base: base.clone(),
			variants: vec![MeshLodVariant {
				source: low.clone(),
				below_height_px: 128.0,
			}],
		}],
		occluders: vec![low.clone()],
	};
	let mut workspace = fixture.open();
	let document = workspace.backend.session().authored_document();
	let revision = workspace.backend.session().revision();
	let mut project = workspace.backend.session().project().clone();
	project.visibility = settings.clone();
	let mut invalid = project.clone();
	invalid.visibility.mesh_lods[0].base = low;
	invalid.visibility.mesh_lods[0].variants[0].source = base;
	let error = workspace
		.execute_receipt(EditorCommandRequest {
			expected_revision: revision,
			command: Command::SetProject { project: invalid },
		})
		.unwrap_err();
	assert!(error.message.contains("fewer triangles"), "{error:?}");
	assert_eq!(workspace.backend.session().revision(), revision);
	run(&mut workspace, Command::SetProject { project });
	assert_eq!(workspace.backend.session().project().visibility, settings);
	assert_eq!(workspace.backend.session().authored_document(), document);
	for mesh in [
		&settings.mesh_lods[0].base,
		&settings.mesh_lods[0].variants[0].source,
	] {
		let usage = workspace.used_model_references(&mesh.model).unwrap();
		assert_eq!(
			usage.stable,
			std::collections::HashSet::from([mesh.mesh.clone()])
		);
		assert!(usage.legacy.is_empty());
	}
	let low = &settings.mesh_lods[0].variants[0].source;
	let usage = workspace.used_model_references(&low.model).unwrap();
	let replacement = prepare_reimport_with_references(
		&fixture.0,
		&low.model,
		Some(&source.join("sphere.glb")),
		&catalog.by_id(&low.model).unwrap().fingerprint,
		&usage.legacy,
		&usage.stable,
	);
	let error = replacement
		.err()
		.expect("Reimport must keep the referenced mesh identity");
	assert!(error.contains(low.mesh.as_str()), "{error}");
	run(&mut workspace, Command::Undo);
	assert!(workspace.backend.session().project().visibility.is_empty());
	run(&mut workspace, Command::Redo);
	assert_eq!(workspace.backend.session().project().visibility, settings);
	workspace
		.save_all(workspace.backend.session().revision())
		.unwrap();
	let disk = runtime::project::ProjectData::load(&manifest).unwrap();
	assert_eq!(disk.visibility, settings);
	let mut reopened = fixture.open();
	assert_eq!(reopened.backend.session().project().visibility, settings);
	fs::remove_file(fixture.0.join("models/cube.glb")).unwrap();
	let mut repair = reopened.backend.session().project().clone();
	repair.visibility.occluders.clear();
	run(
		&mut reopened,
		Command::SetProject {
			project: repair.clone(),
		},
	);
	assert_eq!(
		reopened.backend.session().project().visibility,
		repair.visibility
	);
	repair.visibility.mesh_lods.clear();
	run(&mut reopened, Command::SetProject { project: repair });
	assert!(reopened.backend.session().project().visibility.is_empty());
}
