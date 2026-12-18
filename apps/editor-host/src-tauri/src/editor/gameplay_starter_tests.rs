use super::*;
use bridge::editor::{EditorCommandDto as Command, EditorCommandRequest};

fn open(root: &Path) -> EditorWorkspace {
	let location = ProjectLocation::from_manifest(&root.join("project.json")).unwrap();
	EditorWorkspace::open_project_with_notifier(location, || {}).unwrap()
}

fn run(workspace: &mut EditorWorkspace, command: Command) {
	workspace
		.execute(EditorCommandRequest {
			expected_revision: workspace.backend.session().revision(),
			command,
		})
		.unwrap();
}

#[test]
fn both_new_projects_use_the_selected_embedded_source_and_preserve_occupied_paths() {
	let dir = tempfile::tempdir().unwrap();
	let destination = dir.path().to_str().unwrap();
	for (name, starter) in [
		("Empty", Starter::GameplayBlank),
		("Counter", Starter::GameplayCounter),
	] {
		let root = starter.create(name, destination).unwrap();
		let workspace = open(&root);
		let inspection = workspace.inspect_gameplay(workspace.generation).unwrap();
		assert!(inspection.active);
		assert!(inspection.run_id.is_none() && inspection.values.is_empty());
		assert!(starter.create(name, destination).is_err());
		assert_eq!(
			fs::read(root.join("assets/gameplay/main.rs")).unwrap(),
			starter.source()
		);
	}
}

#[test]
fn adding_a_module_checks_scope_and_clean_state_then_reloads_saved_project() {
	let dir = tempfile::tempdir().unwrap();
	let root = compiler::create_blank_project("Test", dir.path().to_str().unwrap()).unwrap();
	let mut w = open(&root);
	let generation = w.generation;
	let revision = w.backend.session().revision();
	let starter = Starter::GameplayCounter;
	let scene = fs::read(&w.scene_path).unwrap();
	let original = fs::read(&w.project_path).unwrap();
	assert!(!w.inspect_gameplay(generation).unwrap().active);
	assert!(w
		.create_gameplay_module(generation + 1, revision, starter)
		.is_err());
	assert!(w
		.create_gameplay_module(generation, revision + 1, starter)
		.is_err());
	run(&mut w, Command::StartPlay);
	assert!(w
		.create_gameplay_module(generation, w.backend.session().revision(), starter)
		.is_err());
	run(&mut w, Command::StopPlay);
	run(&mut w, Command::CreateCamera);
	assert!(w
		.create_gameplay_module(generation, w.backend.session().revision(), starter)
		.is_err());
	assert!(!w.asset_root.join("gameplay").exists());
	assert_eq!(fs::read(&w.project_path).unwrap(), original);
	let mut workspace = open(&root);
	let generation = workspace.generation;
	let revision = workspace.backend.session().revision();
	let next = workspace
		.create_gameplay_module(generation, revision, starter)
		.unwrap();
	assert!(next.revision > revision);
	assert!(workspace.inspect_gameplay(generation).is_err());
	assert!(
		workspace
			.inspect_gameplay(workspace.generation)
			.unwrap()
			.active
	);
	assert!(!workspace.backend.session().is_dirty());
	assert_eq!(fs::read(&workspace.scene_path).unwrap(), scene);
	assert!(workspace
		.create_gameplay_module(workspace.generation, next.revision, Starter::GameplayBlank)
		.is_err());
	assert_eq!(
		fs::read(workspace.asset_root.join("gameplay/main.rs")).unwrap(),
		starter.source()
	);
	workspace.save_project(next.revision).unwrap();
	assert_eq!(
		open(&root)
			.backend
			.session()
			.project()
			.gameplay_module
			.as_deref(),
		Some(ID)
	);
}

#[test]
fn creation_refuses_external_edits_and_preserves_an_existing_source() {
	let dir = tempfile::tempdir().unwrap();
	let root = compiler::create_blank_project("Test", dir.path().to_str().unwrap()).unwrap();
	let mut w = open(&root);
	let generation = w.generation;
	let revision = w.backend.session().revision();
	let manifest = fs::read(&w.project_path).unwrap();
	let scene = fs::read(&w.scene_path).unwrap();
	for (path, bytes) in [
		(w.project_path.clone(), manifest.clone()),
		(w.scene_path.clone(), scene),
	] {
		let edited = [bytes.as_slice(), b"\n "].concat();
		fs::write(&path, &edited).unwrap();
		assert!(w
			.create_gameplay_module(generation, revision, Starter::GameplayBlank)
			.is_err());
		assert_eq!(fs::read(&path).unwrap(), edited);
		assert!(!w.asset_root.join("gameplay").exists());
		fs::write(path, bytes).unwrap();
	}
	let folder = w.asset_root.join("gameplay");
	fs::create_dir(&folder).unwrap();
	fs::write(folder.join("main.rs"), b"existing source").unwrap();
	assert!(w
		.create_gameplay_module(generation, revision, Starter::GameplayBlank)
		.is_err());
	assert_eq!(
		fs::read(folder.join("main.rs")).unwrap(),
		b"existing source"
	);
	assert_eq!(fs::read(&w.project_path).unwrap(), manifest);
	assert_eq!(w.generation, generation);
	assert_eq!(w.backend.session().revision(), revision);
}

#[test]
fn a_late_manifest_conflict_removes_only_the_new_source() {
	let dir = tempfile::tempdir().unwrap();
	let root = compiler::create_blank_project("Test", dir.path().to_str().unwrap()).unwrap();
	let w = open(&root);
	let starter = Starter::GameplayCounter;
	let (mut project, baseline) =
		documents::read_project_with_fingerprint(&w.project_path, "test").unwrap();
	let json = starter.configure(&mut project).unwrap();
	fs::write(&w.project_path, b"external edit").unwrap();
	assert!(starter
		.publish(&w.project_path, &w.asset_root, baseline, &json)
		.is_err());
	assert_eq!(fs::read(&w.project_path).unwrap(), b"external edit");
	assert!(!w.asset_root.join("gameplay").exists());
}

#[test]
#[ignore = "requires rustc and wasm32-unknown-unknown"]
fn starter_play_inspection_reads_committed_values_and_stop_releases_them() {
	let dir = tempfile::tempdir().unwrap();
	for (name, starter) in [
		("Blank", Starter::GameplayBlank),
		("Counter", Starter::GameplayCounter),
	] {
		let root = starter.create(name, dir.path().to_str().unwrap()).unwrap();
		let mut workspace = open(&root);
		run(&mut workspace, Command::StartPlay);
		for _ in 0..65 {
			workspace.backend.tick(1.0 / 60.0).unwrap();
		}
		let live = workspace.inspect_gameplay(workspace.generation).unwrap();
		let status = workspace.backend.play_status().unwrap();
		assert_eq!(live.run_id, Some(status.run_id));
		if name == "Counter" {
			assert_eq!(live.values["seconds"], 1);
			assert_eq!(status.gameplay.unwrap().score, Some(1));
		} else {
			assert!(live.values.is_empty());
			assert_eq!(status.gameplay.unwrap().objective, "Project gameplay");
		}
		run(&mut workspace, Command::StopPlay);
		let stopped = workspace.inspect_gameplay(workspace.generation).unwrap();
		assert!(stopped.run_id.is_none() && stopped.values.is_empty());
	}
}
