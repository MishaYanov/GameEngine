use super::capabilities;

#[cfg(feature = "native-examples")]
#[test]
fn advertised_modules_resolve_through_the_editors_gameplay_resolver() {
	let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
		.join("../../..")
		.join(native_game_examples::BUNDLED_PROJECT_DIRECTORY)
		.join("project.json");
	let mut project = runtime::project::ProjectData::load(manifest).unwrap();
	let capabilities = capabilities(true);
	assert!(capabilities.demo_project);
	let maze_manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
		.join("../../../projects/the-hollow-maze/project.json");
	let maze = runtime::project::ProjectData::load(maze_manifest).unwrap();
	assert!(native_game_examples::resolve(&maze).is_ok());
	assert!(capabilities
		.gameplay_modules
		.iter()
		.any(|module| module.id == maze.gameplay_module.as_deref().unwrap()));
	assert_eq!(
		project.gameplay_module.as_deref(),
		Some(native_game_examples::CINDER_OATH_ID)
	);
	assert!(native_game_examples::resolve(&project).is_ok());
	project.gameplay_module = None;
	assert!(native_game_examples::resolve(&project).is_ok());
	let wire = serde_json::to_value(capabilities).unwrap();
	assert_eq!(
		wire["state_machines"],
		serde_json::to_value(runtime::state_machine::descriptor()).unwrap()
	);
	assert_eq!(wire["demo_project"], true);
	assert_eq!(
		wire["gameplay_modules"][0]["id"],
		native_game_examples::CINDER_OATH_ID
	);
}

#[cfg(not(feature = "native-examples"))]
#[test]
fn core_capabilities_retain_engine_tools_without_example_modules() {
	let capabilities = capabilities(false);
	assert!(!capabilities.demo_project);
	assert_eq!(capabilities.gameplay_modules.len(), 2);
	assert_eq!(capabilities.gameplay_modules[0].id, "expedition");
	assert_eq!(capabilities.gameplay_modules[1].id, "project");
	assert!(!capabilities.object_scripts.is_empty());

	let wire = serde_json::to_value(capabilities).unwrap();
	assert!(wire.get("demo_project").is_none());
	assert_eq!(
		wire["state_machines"],
		serde_json::to_value(runtime::state_machine::descriptor()).unwrap()
	);
}
