//! Optional native gameplay and object scripts for the engine's example projects.

use std::{path::Path, sync::Arc};

pub use cinder_oath_gameplay::{self as cinder_oath, CINDER_OATH_ID};
use engine_core::{
	command::GameplayModuleDescriptorDto,
	project::ProjectData,
	simulation_session::{GameModuleFactory, GameModuleResolver, ObjectScriptRegistration},
};
pub use gameplay_catalog::project_scripts;

pub mod castle_offense;
mod maze;
#[cfg(feature = "presentation")]
pub mod presentation;

pub const BUNDLED_PROJECT_DIRECTORY: &str = "projects/cinder-oath";

const NATIVE_OBJECT_SCRIPTS: [ObjectScriptRegistration; 1] =
	[cinder_oath_gameplay::object_script_registration()];

/// Describe the example gameplay modules to an opted-in editor.
pub fn descriptors() -> Vec<GameplayModuleDescriptorDto> {
	vec![
		cinder_oath_gameplay::descriptor(),
		maze::descriptor(),
		castle_offense::descriptor(),
		gameplay_catalog::expedition::descriptor(),
		gameplay_catalog::project_gameplay::descriptor(),
	]
}

pub fn script_descriptors() -> Vec<engine_core::components::ScriptDescriptor> {
	gameplay_catalog::script_descriptors_with(&NATIVE_OBJECT_SCRIPTS)
}

/// Resolve an example's gameplay module and retain the base engine's no-module behavior.
pub fn resolve(project: &ProjectData) -> Result<Arc<dyn GameModuleFactory>, String> {
	gameplay_catalog::with_native_scripts(Arc::new(resolve_example), &NATIVE_OBJECT_SCRIPTS)(
		project,
	)
}

pub fn project_resolver(root: &Path, source: project_scripts::ScriptSource) -> GameModuleResolver {
	gameplay_catalog::with_project_scripts(
		root,
		source,
		Arc::new(resolve_example),
		&NATIVE_OBJECT_SCRIPTS,
	)
}

fn resolve_example(project: &ProjectData) -> Result<Arc<dyn GameModuleFactory>, String> {
	match project.gameplay_module.as_deref() {
		Some(CINDER_OATH_ID) => cinder_oath_gameplay::resolve(project),
		Some(maze::ID) => maze::resolve(project),
		Some(castle_offense::ID) => Ok(castle_offense::resolve(project)),
		_ => gameplay_catalog::resolve_module(project),
	}
}
