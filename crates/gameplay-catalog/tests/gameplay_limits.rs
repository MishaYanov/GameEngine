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

#[test]
fn invalid_targeting_and_ambiguous_bindings_fail_before_play() {
	let (mut project, _) = fixture();
	for settings in [
		serde_json::json!({"targeting":{"mask":0,"distance":5}}),
		serde_json::json!({"targeting":{"mask":1,"distance":5,"exclude":"absent"}}),
		serde_json::json!({"events":["contact","contact"]}),
		serde_json::json!({"runtime":["bad key"]}),
		serde_json::json!({"screens":{"inventory":"no-asset"}}),
		serde_json::json!({"variables":{"phase":{"kind":"flag"}},"runtime":["phase"]}),
	] {
		project.gameplay_settings = Some(settings);
		assert!(gameplay_catalog::resolve(&project).is_err());
	}
}

#[test]
#[ignore = "requires the wasm32-unknown-unknown Rust standard library"]
fn camera_hit_runtime_events_and_checkpoint_are_distinct() {
	use engine_core::collider::ColliderData;
	use project_gameplay::{Checkpoint, Progress};
	let (_, mut scene) = fixture();
	scene.entities = vec![
		EntityData::new(
			EntityKey::new("target").unwrap(),
			"Target",
			"models/unit.glb",
		)
		.with_collider(Some(ColliderData::Box {
			half_extents: [0.5; 3],
			offset: [0.; 3],
			interaction: Default::default(),
		})),
	];
	let mut project = ProjectData::for_scene("Aim", "scenes/main.json", &scene).unwrap();
	project.gameplay_module = Some(project_gameplay::ID.into());
	project.input_profile = Some(
		serde_json::from_value(serde_json::json!({
			"schema_version":1,
			"movement":{"negative_x":"a","positive_x":"d","negative_y":"s","positive_y":"w"},
			"actions":[{"id":"confirm","key":"e"},{"id":"use","key":"q"}]
		}))
		.unwrap(),
	);
	project.gameplay_settings = Some(serde_json::json!({
	"actions":["use","confirm"], "screen_actions":{"bag":{"use":"confirm"}},
	"targeting":{"mask":1,"distance":10},
	"events":["impact"], "runtime":["phase"], "save_id":"aim", "save_version":1,
	"screens":{"bag":"76b9fb74-c6b4-418e-aa27-4f91cfaa4370"},
	"variables":{"bag":{"kind":"items","persistent":true},"aim":{"kind":"position"}}
	}));
	let bytes = compile(
		"gameplay/main.rs",
		r#"
        use engine_script_sdk::{Game, Gameplay, Value};
        struct Rules;
        impl Gameplay for Rules {
            fn update(g: &mut Game<'_>) -> Result<(), String> {
                match g.runtime("phase") {
                    0 => {
                        assert_eq!(g.pointer(), Some([0.5, 0.5]));
                        let hit = g.aim().unwrap().hit.as_ref().unwrap();
                        assert_eq!(hit.entity, "target");
                        let point = hit.position;
                        assert!((point[2] - 0.5).abs() < 0.001);
                        g.emit("impact", point, 7);
                        g.set("score", 2);
                        g.set_variable("bag", Value::Items(vec![2, 3, 5]));
                        g.set_variable("aim", Value::Position(point));
                        g.push_priority_overlay("bag", 10, true, 0.25);
                        g.push_overlay("bag", false, 1.0);
                        g.save();
                    }
                    1 => {
                        assert!(g.pressed("use"));
                        assert_eq!(g.events().len(), 1);
                        assert_eq!(g.events()[0].value, 7);
                        assert_eq!(g.pointer_delta(), [0.25, 0.]);
                        assert_eq!(g.variable("bag"), Some(&Value::Items(vec![2, 3, 5])));
                        assert!(matches!(g.variable("aim"), Some(Value::Position(_))));
                        g.release_overlay("bag");
                        g.pop_screen();
                    }
                    _ => {
                        assert!(g.events().is_empty());
                        assert_eq!(g.pointer_delta(), [0.; 2]);
                    }
                }
                g.set_runtime("phase", g.runtime("phase") + 1);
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
	assert!(session.submit_play_pointer(Some([1.1, 0.5, 1.])).is_err());
	session.submit_play_pointer(Some([0.5, 0.5, 1.])).unwrap();
	session.tick(0.018).unwrap();
	let p = session.play_progress::<Progress>().unwrap();
	assert_eq!(p.events().len(), 1);
	use engine_core::{game_progress::GameProgress, ui_document::UiValue};
	assert_eq!(p.widget_value("bag.count"), Some(UiValue::Integer(3)));
	assert_eq!(p.widget_value("bag.item.2"), Some(UiValue::Integer(3)));
	assert_eq!(p.widget_value("bag.item.4"), Some(UiValue::Empty));
	assert_eq!(p.widget_value("bag.item.0"), None);
	assert!(p.screen().is_some() && p.captures_controls());
	assert_eq!(p.time_scale(), 0.25);
	assert_eq!(p.overlays().collect::<Vec<_>>(), [("bag", 10), ("bag", 0)]);
	let saved = p.checkpoint().unwrap().encode().unwrap();
	let restored = Checkpoint::decode(&saved, 1).unwrap().into_progress();
	assert_eq!(restored.values()["score"], 2);
	assert_eq!(
		restored.variables()["bag"],
		project_gameplay::Value::Items(vec![2, 3, 5])
	);
	assert!(restored.temporary_variables().is_empty() && restored.screen().is_none());
	assert!(restored.runtime().is_empty() && restored.events().is_empty());
	session
		.set_game_controls_from_codes(&["KeyE".to_owned()].into(), Default::default())
		.unwrap();
	session.submit_play_pointer(Some([0.75, 0.5, 1.])).unwrap();
	session.tick(0.034).unwrap();
	let p = session.play_progress::<Progress>().unwrap();
	assert_eq!(p.runtime()["phase"], 3);
	assert!(p.screen().is_none() && !p.captures_controls());
	assert_eq!(p.time_scale(), 1.0);
	assert_eq!(p.recent_events().count(), 1);
	assert!(p.events().is_empty());
}

#[test]
fn saved_entrance_must_belong_to_the_saved_scene() {
	let mut save = serde_json::json!({
		"scene":"yard", "version":1, "values":{},
		"arrival":{"scene":"yard","name":"west"}
	});
	let decode = |save: &serde_json::Value| {
		project_gameplay::Checkpoint::decode(&serde_json::to_vec(save).unwrap(), 1)
	};
	let encoded = decode(&save).unwrap().encode().unwrap();
	assert_eq!(
		serde_json::from_slice::<serde_json::Value>(&encoded).unwrap(),
		save
	);
	save["arrival"]["scene"] = serde_json::json!("hill");
	assert!(decode(&save).is_err());
	save["arrival"]["scene"] = serde_json::json!("yard");
	save["arrival"]["name"] = serde_json::json!("");
	assert!(decode(&save).is_err());
}

#[test]
fn old_saves_roundtrip_and_oversized_items_are_rejected() {
	let mut save = serde_json::json!({"scene":"yard","version":1,"values":{"coins":4}});
	let bytes = serde_json::to_vec(&save).unwrap();
	let parsed = project_gameplay::Checkpoint::decode(&bytes, 1).unwrap();
	assert_eq!(
		serde_json::from_slice::<serde_json::Value>(&parsed.encode().unwrap()).unwrap(),
		save
	);
	save["variables"] = serde_json::json!({"bag":{"items":vec![0;65]}});
	assert!(project_gameplay::Checkpoint::decode(&serde_json::to_vec(&save).unwrap(), 1).is_err());
}

#[test]
#[ignore = "requires the wasm32-unknown-unknown Rust standard library"]
fn packaged_v1_receives_only_the_original_packet() {
	// Independent of the current SDK so that future version bumps cannot silently change this test.
	let source = r#"
        #[link(wasm_import_module="game_engine")]
        unsafe extern "C" {
            fn read_input(destination: *mut u8, capacity: usize) -> i32;
            fn write_output(source: *const u8, length: usize) -> i32;
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn game_engine_gameplay_version() -> i32 { 1 }
        #[unsafe(no_mangle)]
        pub extern "C" fn game_engine_gameplay_call() -> i32 {
            let mut data = [0u8; 512];
            // SAFETY: both buffers are live until the host returns and lengths match their allocations.
            let size = unsafe { read_input(data.as_mut_ptr(), data.len()) };
            let scene_len = u32::from_le_bytes(data[1..5].try_into().unwrap());
            // Hook, scene, fixed step, four empty record counts.
            if size != 25 + scene_len as i32 { return 1; }
            let result = [0u8; 5];
            // SAFETY: the host copies the five response bytes synchronously.
            unsafe { write_output(result.as_ptr(), result.len()) }
        }
 "#;
	let bytes = compile("gameplay/main.rs", source).unwrap();
	let (_, mut scene) = fixture();
	scene.entities.truncate(1);
	let mut project = ProjectData::for_scene("Legacy", "scenes/main.json", &scene).unwrap();
	project.gameplay_module = Some(project_gameplay::ID.into());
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
}
