use engine_core::{
	Bounds3, SceneData,
	command::{EditorCommandDto as Command, EditorCommandRequest},
	editor::EditorSession,
	material::pbr::PbrMaterialOverride,
	scene_data::{ColliderData, MaterialOverrideData},
};

mod support;
use support::{entity, key, scene};

#[test]
fn bulk_setup_fits_only_missing_colliders_and_roundtrips_in_one_undo_entry() {
	let mut arch = entity("arch", [1.0, 2.0, 3.0]);
	arch.transform.rotation[1] = 0.5;
	let mut pillar = entity("pillar", [0.0; 3]);
	pillar.material = Some(MaterialOverrideData {
		base_color_factor: [0.8, 0.7, 0.6, 0.5],
		binding: Some(engine_core::material::definition::MaterialBinding {
			asset_id: engine_core::asset_catalog::AssetId::generate(),
			overrides: Default::default(),
		}),
		saturation: Some(0.0),
		source_graph: None,
		pbr: Some(PbrMaterialOverride {
			roughness: Some(0.65),
			..Default::default()
		}),
	});
	let existing = ColliderData::Sphere {
		radius: 2.0,
		offset: [0.0; 3],
		interaction: Default::default(),
	};
	pillar.collider = Some(existing.clone());
	let mut editor = EditorSession::new(scene(vec![arch, pillar])).unwrap();
	select(&mut editor);
	let before = editor.authored_document();
	editor.set_model_bounds(
		"models/triangle.gltf".into(),
		0,
		Bounds3::new([-1.0, 2.0, -4.0], [5.0, 2.0, 0.0]).unwrap(),
	);
	let setup = setup();
	run(&mut editor, setup.clone()).unwrap();
	let after = editor.authored_document();
	assert_eq!(
		after.entities[0].collider,
		Some(ColliderData::OrientedBox {
			half_extents: [3.0, 0.005, 2.0],
			offset: [2.0, 2.0, -2.0],
			interaction: Default::default(),
		})
	);
	assert_eq!(after.entities[1].collider, Some(existing));
	assert_eq!(
		after.entities[1].material.as_ref().unwrap().binding,
		before.entities[1].material.as_ref().unwrap().binding
	);
	assert_eq!(
		after.entities[1].material.as_ref().unwrap().saturation,
		Some(0.0)
	);
	assert_eq!(
		after.entities[1].material.as_ref().unwrap().pbr,
		before.entities[1].material.as_ref().unwrap().pbr
	);
	assert_eq!(
		after.entities[0]
			.material
			.as_ref()
			.unwrap()
			.base_color_factor,
		[0.1, 0.2, 0.3, 1.0]
	);
	assert_eq!(
		after.entities[1]
			.material
			.as_ref()
			.unwrap()
			.base_color_factor,
		[0.1, 0.2, 0.3, 0.5]
	);
	let (cursor, entries) = editor.edit_history();
	assert_eq!(cursor, 1);
	assert_eq!(entries[0].1, "Set up selected meshes · 2 objects");
	let serialized = after.to_json().unwrap();
	assert_eq!(
		SceneData::from_json(&serialized).unwrap().entities,
		after.entities
	);
	let revision = editor.revision();
	run(&mut editor, setup).unwrap();
	assert_eq!(
		editor.revision(),
		revision,
		"An already-applied setup is a no-op"
	);
	run(&mut editor, Command::Undo).unwrap();
	assert_eq!(editor.authored_document(), before);
	run(&mut editor, Command::Redo).unwrap();
	assert_eq!(editor.authored_document(), after);
}

#[test]
fn a_missing_mesh_bound_or_changed_selection_keeps_the_scene_and_history_intact() {
	let mut pillar = entity("pillar", [0.0; 3]);
	pillar.model_path = "models/unloaded.gltf".into();
	let mut editor = EditorSession::new(scene(vec![entity("arch", [0.0; 3]), pillar])).unwrap();
	select(&mut editor);
	editor.set_model_bounds(
		"models/triangle.gltf".into(),
		0,
		Bounds3::new([-1.0; 3], [1.0; 3]).unwrap(),
	);
	let before = editor.authored_document();
	let revision = editor.revision();
	let missing = run(&mut editor, setup()).unwrap_err();
	assert!(missing.contains("pillar: Load the mesh"), "{missing}");
	assert_eq!(editor.revision(), revision);
	assert_eq!(editor.authored_document(), before);
	assert!(editor.edit_history().1.is_empty());
	run(
		&mut editor,
		Command::Select {
			keys: vec!["arch".into()],
		},
	)
	.unwrap();
	let stale = run(&mut editor, setup()).unwrap_err();
	assert!(stale.contains("mesh selection changed"), "{stale}");
	assert_eq!(editor.authored_document(), before);
	assert!(editor.edit_history().1.is_empty());
}

fn setup() -> Command {
	Command::SetupSelectedMeshes {
		keys: vec![key("arch"), key("pillar")],
		base_color: Some([0.1, 0.2, 0.3]),
		add_missing_colliders: true,
	}
}

fn select(editor: &mut EditorSession) {
	run(
		editor,
		Command::Select {
			keys: vec!["arch".into(), "pillar".into()],
		},
	)
	.unwrap();
}

fn run(editor: &mut EditorSession, command: Command) -> Result<(), String> {
	editor.execute_command(EditorCommandRequest {
		expected_revision: editor.revision(),
		command,
	})
}
