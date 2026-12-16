use engine_core::{project::ProjectData, scene_catalog::SceneId, scene_data::SceneData};
use serde_json::{Value, json};

#[path = "cli/retarget.rs"]
mod retarget;
use std::{
	fs,
	path::PathBuf,
	process::Command,
	sync::atomic::{AtomicU64, Ordering},
};

struct Fixture(PathBuf);
impl Fixture {
	fn new() -> Self {
		static NEXT: AtomicU64 = AtomicU64::new(0);
		let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
			.join("../target")
			.join(format!(
				"qa-compiler-cli-{}-{}",
				std::process::id(),
				NEXT.fetch_add(1, Ordering::Relaxed)
			));
		fs::create_dir(&root).unwrap();
		Self(root)
	}
	fn command(&self) -> Command {
		let mut command = Command::new(env!("CARGO_BIN_EXE_compiler"));
		command.current_dir(&self.0);
		command
	}
}
impl Drop for Fixture {
	fn drop(&mut self) {
		let _ = fs::remove_dir_all(&self.0);
	}
}

#[test]
fn semantic_scene_diff_uses_entity_identity_and_ignores_json_whitespace() {
	let fixture = Fixture::new();
	let scene = r#"{
		"schema_version":1,"bindings":{},"lights":[],"entities":[
			{"key":"gate","name":"Gate",
			 "components":[{"id":"mesh","schema_version":1,"enabled":true,
			    "data":{"kind":"mesh_renderer","model_path":"models/gate.glb"}}],
			 "transform":{"position":[0,0,0],"rotation":[0,0,0],"scale":[1,1,1]}}
		],"camera":{"position":[0,0,5],"yaw":0,"pitch":0,"vertical_fov":1,"near":0.1,"far":100}
	}"#;
	fs::write(fixture.0.join("before.json"), scene).unwrap();
	let mut changed: Value = serde_json::from_str(scene).unwrap();
	let invoke = || {
		let output = fixture
			.command()
			.args(["--diff-scene", "before.json", "after.json"])
			.output()
			.unwrap();
		assert!(
			output.status.success(),
			"{}",
			String::from_utf8_lossy(&output.stderr)
		);
		serde_json::from_slice::<Value>(&output.stdout).unwrap()
	};
	fs::write(fixture.0.join("after.json"), changed.to_string()).unwrap();
	assert_eq!(invoke()["changed"], false);
	changed["entities"][0]["transform"]["position"] = json!([0, 2, 0]);
	fs::write(fixture.0.join("after.json"), changed.to_string()).unwrap();
	let report = invoke();
	assert_eq!(
		report["entities"],
		json!([{"entity": "gate", "change": "modified", "fields": ["/transform/position"]}])
	);
	assert_eq!(report["entity_order_changed"], false);
	assert_eq!(
		fs::read_to_string(fixture.0.join("before.json")).unwrap(),
		scene
	);
}

#[test]
fn semantic_prefab_diff_reports_reordering_and_rejects_invalid_documents() {
	let fixture = Fixture::new();
	let object = |key| json!({"key": key, "name": key, "transform": {"position":[0,0,0],"rotation":[0,0,0],"scale":[1,1,1]}, "components": []});
	let before = json!({"schema_version": 1, "entities": [object("gate"), object("post")]});
	let after = json!({"schema_version": 1, "entities": [object("post"), object("gate")]});
	fs::write(fixture.0.join("before.json"), before.to_string()).unwrap();
	fs::write(fixture.0.join("after.json"), after.to_string()).unwrap();
	let invoke = || {
		fixture
			.command()
			.args(["--diff-prefab", "before.json", "after.json"])
			.output()
			.unwrap()
	};
	let output = invoke();
	assert!(
		output.status.success(),
		"{}",
		String::from_utf8_lossy(&output.stderr)
	);
	let report: Value = serde_json::from_slice(&output.stdout).unwrap();
	assert_eq!(report["entity_order_changed"], true);
	assert_eq!(report["entities"], json!([]));
	fs::write(fixture.0.join("after.json"), "{}").unwrap();
	let rejected = invoke();
	assert_eq!(rejected.status.code(), Some(1));
	assert!(String::from_utf8_lossy(&rejected.stderr).contains("after.json"));
}

#[test]
fn semantic_conflicts_distinguish_disjoint_fields_and_delete_versus_edit() {
	let fixture = Fixture::new();
	let base = json!({"schema_version": 1, "entities": [
		{"key":"gate", "name":"Gate", "components":[], "transform": {"position":[0,0,0],"rotation":[0,0,0],"scale":[1,1,1]}},
		{"key":"post", "name":"Post", "components":[], "transform": {"position":[0,0,0],"rotation":[0,0,0],"scale":[1,1,1]}}
	]});
	let mut left = base.clone();
	left["entities"][0]["name"] = json!("Outer Gate");
	let mut right = base.clone();
	right["entities"][0]["transform"]["position"] = json!([1, 0, 0]);
	fs::write(fixture.0.join("base.json"), base.to_string()).unwrap();
	fs::write(fixture.0.join("left.json"), left.to_string()).unwrap();
	let check = |right: &Value| {
		fs::write(fixture.0.join("right.json"), right.to_string()).unwrap();
		let output = fixture
			.command()
			.args([
				"--check-prefab-conflicts",
				"base.json",
				"left.json",
				"right.json",
			])
			.output()
			.unwrap();
		assert!(
			output.status.success(),
			"{}",
			String::from_utf8_lossy(&output.stderr)
		);
		serde_json::from_slice::<Value>(&output.stdout).unwrap()
	};
	assert_eq!(check(&right)["conflicted"], false);
	right["entities"][0]["name"] = json!("Inner Gate");
	assert_eq!(
		check(&right)["entities"],
		json!([{"entity": "gate", "fields": ["/name"]}])
	);
	right["entities"].as_array_mut().unwrap().remove(0);
	assert_eq!(
		check(&right)["entities"],
		json!([{"entity": "gate", "fields": [""]}])
	);
}

#[test]
fn semantic_conflicts_reports_incompatible_insertions_rejected_by_merge() {
	let fixture = Fixture::new();
	let object = |key: &str| json!({"key":key,"name":key,"transform":{"position":[0,0,0],"rotation":[0,0,0],"scale":[1,1,1]},"components":[]});
	let prefab = |keys: &[&str]| json!({"schema_version":1,"entities":keys.iter().map(|key| object(*key)).collect::<Vec<_>>()});
	let paths = ["base.json", "left.json", "right.json"];
	let cases = [
		(
			prefab(&["gate", "post"]),
			prefab(&["gate", "sign", "post"]),
			prefab(&["gate", "post", "sign"]),
		),
		(
			prefab(&["gate", "post"]),
			prefab(&["gate", "sign", "floor", "post"]),
			prefab(&["gate", "floor", "sign", "post"]),
		),
	];
	for (base, left, right) in cases {
		for (path, value) in paths.into_iter().zip([base, left, right]) {
			fs::write(fixture.0.join(path), value.to_string()).unwrap();
		}
		let checked = fixture
			.command()
			.arg("--check-prefab-conflicts")
			.args(paths)
			.output()
			.unwrap();
		assert!(
			checked.status.success(),
			"{}",
			String::from_utf8_lossy(&checked.stderr)
		);
		let report: Value = serde_json::from_slice(&checked.stdout).unwrap();
		assert_eq!(report["conflicted"], true);
		assert_eq!(report["entity_order_conflict"], true);
		assert_eq!(report["entities"], json!([]));
		let merged = fixture
			.command()
			.arg("--merge-prefab")
			.args(paths)
			.output()
			.unwrap();
		assert_eq!(merged.status.code(), Some(1));
		assert!(merged.stdout.is_empty());
	}
}

#[test]
fn semantic_merge_emits_valid_prefab_with_independent_edits_and_preserved_insertions() {
	let fixture = Fixture::new();
	let object = |key| json!({"key":key,"name":key,"transform":{"position":[0,0,0],"rotation":[0,0,0],"scale":[1,1,1]},"components":[]});
	let base = json!({"schema_version":1,"entities":[object("gate"),object("post")]});
	let mut left = base.clone();
	left["entities"][0]["name"] = json!("Main Gate");
	left["entities"]
		.as_array_mut()
		.unwrap()
		.insert(1, object("plaque"));
	let mut right = base.clone();
	right["entities"][0]["transform"]["position"] = json!([1, 2, 3]);
	right["entities"]
		.as_array_mut()
		.unwrap()
		.push(object("floor"));
	for (name, value) in [("base", &base), ("left", &left), ("right", &right)] {
		fs::write(fixture.0.join(format!("{name}.json")), value.to_string()).unwrap();
	}
	let invoke = || {
		fixture
			.command()
			.args(["--merge-prefab", "base.json", "left.json", "right.json"])
			.output()
			.unwrap()
	};
	let output = invoke();
	assert!(
		output.status.success(),
		"{}",
		String::from_utf8_lossy(&output.stderr)
	);
	let prefab =
		engine_core::editor::PrefabData::from_json(std::str::from_utf8(&output.stdout).unwrap())
			.unwrap();
	assert_eq!(
		prefab
			.entities
			.iter()
			.map(|item| item.key.as_str())
			.collect::<Vec<_>>(),
		["gate", "plaque", "post", "floor"]
	);
	assert_eq!(prefab.entities[0].name, "Main Gate");
	assert_eq!(prefab.entities[0].transform.position, [1.0, 2.0, 3.0]);
	right["entities"][0]["name"] = json!("Service Gate");
	fs::write(fixture.0.join("right.json"), right.to_string()).unwrap();
	let rejected = invoke();
	assert_eq!(rejected.status.code(), Some(1));
	assert!(rejected.stdout.is_empty());
	assert!(String::from_utf8_lossy(&rejected.stderr).contains("/entities/gate/name"));
	assert_eq!(
		fs::read_to_string(fixture.0.join("left.json")).unwrap(),
		left.to_string()
	);
}

#[test]
fn stage_cli_exports_authored_inputs_without_a_native_build_and_never_overwrites() {
	let fixture = Fixture::new();
	let authoring = fixture.0.join("authoring");
	let destination = fixture.0.join("exports");
	fs::create_dir_all(authoring.join("assets/scenes")).unwrap();
	fs::create_dir(&destination).unwrap();
	let scene = SceneData::from_json(
		r#"{
		"schema_version":1,"bindings":{},"entities":[],"lights":[],
		"camera":{"position":[0,0,5],"yaw":0,"pitch":0,"vertical_fov":1,"near":0.1,"far":100}
	}"#,
	)
	.unwrap();
	let project = ProjectData::for_scene_with_id(
		"CPU stage",
		SceneId::new("main").unwrap(),
		"scenes/main.json",
		&scene,
	)
	.unwrap();
	let manifest = authoring.join("project.json");
	fs::write(&manifest, project.to_json().unwrap()).unwrap();
	let scene_bytes = scene.to_json().unwrap();
	fs::write(authoring.join("assets/scenes/main.json"), &scene_bytes).unwrap();
	let invoke = || {
		fixture
			.command()
			.arg("--stage")
			.arg(&manifest)
			.arg(&destination)
			.output()
			.unwrap()
	};
	let staged = invoke();
	assert!(
		staged.status.success(),
		"{}",
		String::from_utf8_lossy(&staged.stderr)
	);
	let exported = destination.join("CPU stage");
	assert!(String::from_utf8_lossy(&staged.stdout).contains("Project staged at"));
	assert_eq!(
		ProjectData::load(exported.join("project.json")).unwrap(),
		project
	);
	assert_eq!(
		fs::read_to_string(exported.join("assets/scenes/main.json")).unwrap(),
		scene_bytes
	);
	assert!(
		!exported
			.join(format!("game{}", std::env::consts::EXE_SUFFIX))
			.exists()
	);
	let manifest_bytes = fs::read(exported.join("project.json")).unwrap();
	let rejected = invoke();
	assert!(!rejected.status.success());
	assert!(String::from_utf8_lossy(&rejected.stderr).contains("already exists"));
	assert_eq!(
		fs::read(exported.join("project.json")).unwrap(),
		manifest_bytes
	);
	let mut unknown = project;
	unknown.gameplay_module = Some("unavailable".into());
	unknown.name = "Rejected module".into();
	fs::write(&manifest, unknown.to_json().unwrap()).unwrap();
	let rejected = invoke();
	assert!(!rejected.status.success());
	assert!(String::from_utf8_lossy(&rejected.stderr).contains("unavailable"));
	assert!(!destination.join("Rejected module").exists());
}

#[test]
fn stage_cli_rejects_incomplete_or_unknown_argument_forms() {
	let fixture = Fixture::new();
	for args in [
		vec![],
		vec!["--stage"],
		vec!["--stage", "project.json"],
		vec!["--export"],
		vec!["--export", "project.json"],
		vec!["--unknown", "destination"],
		vec!["Name", "destination", "extra"],
	] {
		let output = fixture.command().args(args).output().unwrap();
		assert_eq!(output.status.code(), Some(2));
		assert!(String::from_utf8_lossy(&output.stderr).contains("Usage: compiler"));
	}
}

#[test]
fn export_cli_checks_manifest_before_creating_an_output_folder_or_building_player() {
	let fixture = Fixture::new();
	let output = fixture
		.command()
		.arg("--export")
		.arg("missing.json")
		.arg(&fixture.0)
		.output()
		.unwrap();
	assert_eq!(output.status.code(), Some(1));
	assert!(!String::from_utf8_lossy(&output.stderr).contains("Usage: compiler"));
	assert_eq!(fs::read_dir(&fixture.0).unwrap().count(), 0);
}

#[test]
fn legacy_names_starting_with_a_hyphen_reach_project_validation() {
	let fixture = Fixture::new();
	let output = fixture
		.command()
		.arg("-Game")
		.arg(fixture.0.join("missing-destination"))
		.output()
		.unwrap();
	assert_eq!(output.status.code(), Some(1));
	let error = String::from_utf8_lossy(&output.stderr);
	assert!(error.contains("Destination must be an existing absolute folder path"));
	assert!(!error.contains("Usage: compiler"));
}

#[test]
fn audio_stage_preserves_only_referenced_bytes_and_rejects_malformed_clips() {
	const KEY_CLIP: &[u8] = include_bytes!("../../projects/cinder-oath/assets/audio/blade-hit.wav");
	let fixture = Fixture::new();
	let authoring = fixture.0.join("audio-authoring");
	let assets = authoring.join("assets");
	let audio = assets.join("audio");
	let destination = fixture.0.join("audio-exports");
	fs::create_dir_all(assets.join("scenes")).unwrap();
	fs::create_dir(&audio).unwrap();
	fs::create_dir(&destination).unwrap();
	let source = r#"{
		"schema_version":1,"bindings":{},"entities":[],"lights":[],
		"camera":{"position":[0,0,5],"yaw":0,"pitch":0,"vertical_fov":1,"near":0.1,"far":100}
	}"#;
	let scene = SceneData::from_json(source).unwrap();
	fs::write(assets.join("scenes/main.json"), scene.to_json().unwrap()).unwrap();
	let mut project =
		ProjectData::for_scene("CPU audio stage", "scenes/main.json", &scene).unwrap();
	let manifest = authoring.join("project.json");
	fs::write(&manifest, project.to_json().unwrap()).unwrap();
	use bridge::feedback_audio::{CueAssignment, FeedbackCue, prepare_catalog_with_mix};
	fs::write(audio.join("cue-key.wav"), KEY_CLIP).unwrap();
	fs::write(audio.join("cue-unused.wav"), KEY_CLIP).unwrap();
	let mix = serde_json::from_value(serde_json::json!({
		"bus_percent": {"collection": 35},
		"scene_bus_percent": { (project.startup_scene_id.as_str()): {"mechanisms": 60} },
	}))
	.unwrap();
	let catalog = prepare_catalog_with_mix(
		&assets,
		vec![
			CueAssignment {
				event: FeedbackCue::KeyCollected,
				path: "audio/cue-key.wav".into(),
			},
			CueAssignment {
				event: FeedbackCue::GateOpened,
				path: "audio/cue-key.wav".into(),
			},
		],
		mix,
	)
	.unwrap();
	fs::write(audio.join("cues.json"), catalog.manifest()).unwrap();

	let stage = || {
		fixture
			.command()
			.arg("--stage")
			.arg(&manifest)
			.arg(&destination)
			.output()
			.unwrap()
	};
	let success = stage();
	assert!(
		success.status.success(),
		"{}",
		String::from_utf8_lossy(&success.stderr)
	);
	let staged_audio = destination.join("CPU audio stage/assets/audio");
	assert_eq!(
		fs::read(staged_audio.join("cues.json")).unwrap(),
		catalog.manifest()
	);
	assert_eq!(
		fs::read(staged_audio.join("cue-key.wav")).unwrap(),
		KEY_CLIP
	);
	assert_eq!(fs::read_dir(&staged_audio).unwrap().count(), 2);

	project.name = "Rejected audio stage".into();
	fs::write(&manifest, project.to_json().unwrap()).unwrap();
	fs::write(
		audio.join("cues.json"),
		br#"{"schema_version":1,"cues":[],"scene_bus_percent":{"unregistered":{}}}"#,
	)
	.unwrap();
	let unknown = stage();
	assert!(!unknown.status.success());
	assert!(String::from_utf8_lossy(&unknown.stderr).contains("unregistered scene"));
	assert!(!destination.join("Rejected audio stage").exists());

	fs::write(audio.join("cues.json"), catalog.manifest()).unwrap();
	let mut corrupt = KEY_CLIP.to_vec();
	corrupt[24] = 0;
	fs::write(audio.join("cue-key.wav"), corrupt).unwrap();
	let invalid = stage();
	assert!(!invalid.status.success());
	assert!(String::from_utf8_lossy(&invalid.stderr).contains("canonical 16 kHz"));
	assert!(!destination.join("Rejected audio stage").exists());

	fs::remove_file(audio.join("cue-key.wav")).unwrap();
	let missing = stage();
	assert!(!missing.status.success());
	assert!(!destination.join("Rejected audio stage").exists());
}
