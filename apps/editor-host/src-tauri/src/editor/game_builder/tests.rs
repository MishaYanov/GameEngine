use super::*;
use crate::project_location::ProjectLocation;
use bridge::editor::{EditorCommandDto as Command, EditorCommandRequest};
use std::{
	fs,
	path::{Path, PathBuf},
};

struct Scratch(PathBuf);
impl Scratch {
	fn create() -> Self {
		let root = std::env::temp_dir().join(format!("builder-{}", AssetId::generate().as_str()));
		fs::create_dir(&root).unwrap();
		Self(root)
	}
	fn project(&self, name: &str) -> EditorWorkspace {
		let dir = compiler::create_blank_project(name, self.0.to_str().unwrap()).unwrap();
		open(&dir)
	}
}
impl Drop for Scratch {
	fn drop(&mut self) {
		let _ = fs::remove_dir_all(&self.0);
	}
}
fn open(dir: &Path) -> EditorWorkspace {
	let location = ProjectLocation::from_manifest(&dir.join("project.json")).unwrap();
	EditorWorkspace::open_project_with_notifier(location, || {}).unwrap()
}
fn run(workspace: &mut EditorWorkspace, action: &str, data: Value) -> Result<Value, String> {
	workspace.game_builder(BuilderRequest {
		expected_generation: workspace.generation,
		expected_revision: workspace.backend.session().revision(),
		action: action.into(),
		data,
	})
}
fn command(workspace: &mut EditorWorkspace, command: Command) {
	workspace
		.execute_receipt(EditorCommandRequest {
			expected_revision: workspace.backend.session().revision(),
			command,
		})
		.unwrap();
}
fn apply(workspace: &mut EditorWorkspace, draft: Value) {
	let review = run(workspace, "preview", json!({"draft":draft})).unwrap();
	assert_eq!(review["status"]["spawn"], true);
	let body = json!({"draft":draft,"preview_hash":review["preview_hash"]});
	run(workspace, "apply", body.clone()).unwrap();
	assert!(run(workspace, "apply", body).is_err());
}

#[test]
fn desktop_profiles_roundtrip_to_playable_projects() {
	let scratch = Scratch::create();
	let mut workspace = scratch.project("Profiles");
	let status = run(&mut workspace, "status", json!({})).unwrap();
	let profiles = status["profiles"].as_array().unwrap();
	assert_eq!(profiles.len(), 5);
	for profile in profiles {
		let label = profile["profile"].as_str().unwrap();
		let mut target = scratch.project(label);
		apply(&mut target, profile.clone());
		let status = run(&mut target, "status", json!({})).unwrap();
		assert_eq!(status["current"]["profile"], label);
		assert_eq!(status["camera"], true);
		target
			.save_all(target.backend.session().revision())
			.unwrap();
		drop(target);
		let mut reopened = open(&scratch.0.join(label));
		let state = run(&mut reopened, "status", json!({})).unwrap();
		assert_eq!(state["current"]["profile"], label);
		command(&mut reopened, Command::StartPlay);
		assert!(reopened.backend.session().is_playing());
		command(&mut reopened, Command::StopPlay);
	}
}

#[test]
fn blank_to_play_blueprint_reopen_and_standalone_stage() {
	let scratch = Scratch::create();
	let mut source = scratch.project("From");
	let draft = json!({"preset":"courtyard","walk_speed":5.5});
	let review = run(&mut source, "preview", json!({"draft":draft})).unwrap();
	assert!(!source
		.asset_root
		.join("models/primitives/v1/cube.glb")
		.exists());
	assert!(run(
		&mut source,
		"apply",
		json!({"draft":{"walk_speed":8},"preview_hash":review["preview_hash"]})
	)
	.is_err());
	apply(&mut source, draft.clone());
	command(&mut source, Command::Undo);
	assert!(source
		.backend
		.session()
		.authored_document()
		.local_player()
		.is_none());
	command(&mut source, Command::Redo);
	command(&mut source, Command::StartPlay);
	assert!(source.backend.session().is_playing());
	command(&mut source, Command::StopPlay);
	let recipe = run(
		&mut source,
		"save_blueprint",
		json!({"name":"Quick court","tags":["fps"],"draft":draft}),
	)
	.unwrap();
	let text = source
		.blueprint_export(recipe["id"].as_str().unwrap())
		.unwrap();
	let mut target = scratch.project("To");
	let imported = target.parse_blueprint("", &text).unwrap();
	assert_eq!(imported["draft"]["walk_speed"], 5.5);
	assert_eq!(imported["draft"]["player_key"], Value::Null);
	apply(&mut target, imported["draft"].clone());
	target
		.save_all(target.backend.session().revision())
		.unwrap();
	store::write(
		&target.asset_root,
		"design",
		"secret",
		"Private design",
		None,
	)
	.unwrap();
	drop(target);
	let mut reopened = open(&scratch.0.join("To"));
	let state = run(&mut reopened, "status", json!({})).unwrap();
	for step in ["player", "camera", "spawn", "input", "map", "lighting"] {
		assert_eq!(state[step], true, "{step}");
	}
	command(&mut reopened, Command::StartPlay);
	command(&mut reopened, Command::StopPlay);
	let destination = scratch.0.join("Export");
	fs::create_dir(&destination).unwrap();
	let prepared =
		compiler::prepare_project(reopened.backend.session().project(), &reopened.asset_root)
			.unwrap();
	let package =
		compiler::stage_prepared_project(&prepared, destination.to_str().unwrap()).unwrap();
	assert!(package.path().join("project.json").is_file());
	assert!(package
		.path()
		.join("assets/models/primitives/v1/cube.glb")
		.is_file());
	assert!(!package.path().join("authoring").exists());
	let mut exported = open(package.path());
	command(&mut exported, Command::StartPlay);
}

#[test]
fn missing_model_requires_reconnection_and_a_resolved_layout_is_undoable() {
	let scratch = Scratch::create();
	let dir =
		compiler::create_first_playable_project("Source", scratch.0.to_str().unwrap()).unwrap();
	let mut from = open(&dir);
	command(
		&mut from,
		Command::Select {
			keys: vec!["floor".into()],
		},
	);
	let objects = run(&mut from, "capture", json!({})).unwrap();
	let saved = run(
		&mut from,
		"save_blueprint",
		json!({"name":"Floor","draft":{"preset":"selection","steps":["map"],"objects":objects}}),
	)
	.unwrap();
	let encoded = from
		.blueprint_export(saved["id"].as_str().unwrap())
		.unwrap();
	let mut target = scratch.project("New");
	let imported = target.parse_blueprint("", &encoded).unwrap();
	assert_eq!(imported["dependencies"][0]["missing"], true);
	let mut draft = imported["draft"].clone();
	assert!(run(&mut target, "preview", json!({"draft":draft})).is_err());
	draft["objects"][0]["model_path"] = json!(runtime::editor::game_builder::BUILDER_CUBE_PATH);
	draft["objects"][0]["asset_id"] = Value::Null;
	let review = run(&mut target, "preview", json!({"draft":draft})).unwrap();
	run(
		&mut target,
		"apply",
		json!({"draft":draft,"preview_hash":review["preview_hash"]}),
	)
	.unwrap();
	assert!(target.backend.session().game_builder_status().map);
	command(&mut target, Command::Undo);
	assert!(!target.backend.session().game_builder_status().map);
}

#[test]
fn review_approves_only_the_submitted_snapshot() {
	let scratch = Scratch::create();
	let mut workshop = scratch.project("Review");
	run(&mut workshop, "proposals", json!({"allow":true})).unwrap();
	let mut draft = GameBuilderDraft::default();
	let review = workshop.builder_review(&mut draft).unwrap();
	let receipt = workshop
		.submit_builder(
			"FPS starter",
			Some(draft.clone()),
			None,
			review["preview_hash"].as_str().map(str::to_owned),
			Box::new(|| true),
		)
		.unwrap();
	assert_eq!(workshop.backend.session().revision(), 0);
	let mut payload =
		json!({"draft":draft,"proposal_id":receipt["id"],"preview_hash":review["preview_hash"]});
	payload["draft"]["walk_speed"] = json!(15);
	assert!(run(&mut workshop, "apply", payload.clone()).is_err());
	payload["draft"] = json!(draft);
	run(&mut workshop, "apply", payload.clone()).unwrap();
	assert_eq!(workshop.backend.session().revision(), 1);
	assert!(run(&mut workshop, "apply", payload).is_err());
}

#[test]
fn invalid_import_and_stale_blueprint_edit_do_not_publish() {
	let scratch = Scratch::create();
	let mut project = scratch.project("Draft");
	for invalid in [
		json!({"schema_version":8,"name":"Newer","draft":{}}),
		json!({"schema_version":1,"name":"Bad","draft":{"script":"untrusted"}}),
		json!({"schema_version":1,"name":"Bad","draft":{"width":-9}}),
	] {
		assert!(project.parse_blueprint("", &invalid.to_string()).is_err());
	}
	let saved = run(
		&mut project,
		"save_blueprint",
		json!({"name":"Room","draft":{}}),
	)
	.unwrap();
	let edit = json!({"id":saved["id"],"name":"Changed","draft":{},"expected_hash":saved["hash"]});
	run(&mut project, "save_blueprint", edit.clone()).unwrap();
	assert!(run(&mut project, "save_blueprint", edit).is_err());
	assert_eq!(
		project.builder_library().unwrap().as_array().unwrap().len(),
		1
	);
	assert_eq!(project.backend.session().revision(), 0);
}
