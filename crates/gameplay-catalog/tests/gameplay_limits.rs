use engine_core::{
	EntityKey, SceneData,
	command::{EditorCommandDto, EditorCommandRequest},
	editor::EditorSession,
	project::ProjectData,
	scene_data::{CURRENT_SCHEMA_VERSION, EntityData},
};
use gameplay_catalog::{
	project_gameplay,
	project_scripts::{ScriptSource, compile},
};
use std::{path::Path, sync::Arc};

fn fixture() -> (ProjectData, SceneData) {
	let keys: Vec<_> = (0..1024)
		.map(|i| format!("object_{i:04}_{}", "x".repeat(180)))
		.collect();
	let scene = SceneData {
		entities: keys
			.iter()
			.map(|k| {
				EntityData::new(
					EntityKey::new(k.clone()).unwrap(),
					"Object",
					"models/unit.glb",
				)
			})
			.collect(),
		schema_version: CURRENT_SCHEMA_VERSION,
		bindings: Default::default(),
		lights: Vec::new(),
		organization: Default::default(),
		navigation: None,
		camera: Default::default(),
		default_game_camera: None,
		environment: Default::default(),
	};
	let mut project = ProjectData::for_scene("Limits", "scenes/main.json", &scene).unwrap();
	project.gameplay_module = Some(project_gameplay::ID.into());
	project.gameplay_settings = Some(serde_json::json!({"objects": keys}));
	(project, scene)
}

#[test]
fn accepts_1024_distinct_keys_and_rejects_overflow_and_duplicates() {
	let (mut project, _) = fixture();
	gameplay_catalog::resolve(&project).unwrap();
	project.gameplay_settings.as_mut().unwrap()["objects"]
		.as_array_mut()
		.unwrap()
		.push("extra".into());
	assert!(gameplay_catalog::resolve(&project).is_err());
	project.gameplay_settings = Some(serde_json::json!({"objects":["same","same"]}));
	assert!(gameplay_catalog::resolve(&project).is_err());
}

#[test]
#[ignore = "requires the wasm32-unknown-unknown Rust standard library"]
fn gameplay_step_reads_1024_objects_and_updates_all_of_them() {
	let (project, scene) = fixture();
	let bytes = compile(
		"gameplay/main.rs",
		r#"
		use engine_script_sdk::{Game, Gameplay};
		struct Rules;
		impl Gameplay for Rules {
			fn update(game: &mut Game<'_>) -> Result<(), String> {
				for i in 0..1024 {
					let key = format!("object_{i:04}_{}", "x".repeat(180));
					game.local_position(&key).ok_or("missing object")?;
					game.position(&key, [1., 2., 3.]);
				}
				Ok(())
			}
		}
		engine_script_sdk::export_gameplay!(Rules);
	"#,
	)
	.unwrap();
	let files = [(project_gameplay::ARTIFACT.into(), bytes)].into();
	let resolver =
		gameplay_catalog::project_resolver(Path::new("."), ScriptSource::Prepared(Arc::new(files)));
	let mut session = EditorSession::for_project(scene, project).unwrap();
	session.set_module_resolver(resolver).unwrap();
	session
		.execute_command(EditorCommandRequest {
			expected_revision: session.revision(),
			command: EditorCommandDto::StartPlay,
		})
		.unwrap();
	session.tick(0.018).unwrap();
	assert!(
		session
			.render_world()
			.unwrap()
			.data()
			.entities
			.iter()
			.all(|e| e.transform.position == [1., 2., 3.])
	);
}
