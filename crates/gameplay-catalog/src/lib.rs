//! Compose generic runtime facilities with gameplay factories supplied by applications.

use std::{path::Path, sync::Arc};

use engine_core::{
	command::GameplayModuleDescriptorDto,
	game_progress::ProgressState,
	project::ProjectData,
	scene_catalog::SceneId,
	simulation_session::{
		GameModule, GameModuleFactory, GameModuleResolver, ModuleSettingReferences,
		ObjectScriptRegistration, PreparedModuleConfig, ProjectScriptBinding,
		ProjectScriptRegistration, resolve_default_gameplay,
	},
};

pub mod expedition;
pub mod expedition_environment;
pub mod project_gameplay;
pub mod project_scripts;
mod rotation_routine;

const BUILTIN_OBJECT_SCRIPTS: [ObjectScriptRegistration; 1] = [rotation_routine::registration()];

/// Gameplay available to both the standard and examples distributions.
pub fn descriptors() -> Vec<GameplayModuleDescriptorDto> {
	vec![expedition::descriptor(), project_gameplay::descriptor()]
}

pub fn script_descriptors() -> Vec<engine_core::components::ScriptDescriptor> {
	script_descriptors_with(&[])
}

/// Describe application-registered object scripts together with the engine's built-ins.
pub fn script_descriptors_with(
	native_registrations: &[ObjectScriptRegistration],
) -> Vec<engine_core::components::ScriptDescriptor> {
	native_registrations
		.iter()
		.chain(&BUILTIN_OBJECT_SCRIPTS)
		.map(|script| (script.descriptor)())
		.collect()
}

/// Select a module before composing application and built-in script registrations.
pub fn resolve_module(project: &ProjectData) -> Result<Arc<dyn GameModuleFactory>, String> {
	match project.gameplay_module.as_deref() {
		Some(expedition::ID) => expedition::resolve(project),
		Some(project_gameplay::ID) => project_gameplay::factory(project, None),
		_ => resolve_default_gameplay(project),
	}
}

/// Resolve gameplay, engine-configured behavior and built-in object scripts.
pub fn resolve(project: &ProjectData) -> Result<Arc<dyn GameModuleFactory>, String> {
	let module = resolve_module(project)?;
	Ok(Arc::new(RegisteredFactory::new(module, &[], None)))
}

/// Resolve engine-configured behavior plus scripts catalogued under the supplied project root.
pub fn project_resolver(root: &Path, source: project_scripts::ScriptSource) -> GameModuleResolver {
	with_project_scripts(root, source, Arc::new(resolve_module), &[])
}

/// Add the engine's built-in and supplied native registrations to a module resolver.
pub fn with_native_scripts(
	resolver: GameModuleResolver,
	native_registrations: &'static [ObjectScriptRegistration],
) -> GameModuleResolver {
	Arc::new(move |project| {
		let module = resolver(project)?;
		Ok(Arc::new(RegisteredFactory::new(
			module,
			native_registrations,
			None,
		)))
	})
}

/// Add project scripts and native registrations to an application-supplied module resolver.
pub fn with_project_scripts(
	root: &Path,
	source: project_scripts::ScriptSource,
	resolver: GameModuleResolver,
	native_registrations: &'static [ObjectScriptRegistration],
) -> GameModuleResolver {
	let root = root.to_path_buf();
	Arc::new(move |project| {
		let module = if project.gameplay_module.as_deref() == Some(project_gameplay::ID) {
			project_gameplay::factory(project, Some((&root, &source)))?
		} else {
			resolver(project)?
		};
		let scripts = project_scripts::ProjectScripts::new(root.clone(), source.clone());
		Ok(Arc::new(RegisteredFactory::new(
			module,
			native_registrations,
			Some(scripts),
		)))
	})
}

struct RegisteredFactory {
	module: Arc<dyn GameModuleFactory>,
	native_registrations: Vec<ObjectScriptRegistration>,
	scripts: Option<project_scripts::ProjectScripts>,
}

impl RegisteredFactory {
	fn new(
		module: Arc<dyn GameModuleFactory>,
		native_registrations: &[ObjectScriptRegistration],
		scripts: Option<project_scripts::ProjectScripts>,
	) -> Self {
		let native_registrations = native_registrations
			.iter()
			.chain(&BUILTIN_OBJECT_SCRIPTS)
			.chain(module.object_scripts())
			.copied()
			.collect();
		Self {
			module,
			native_registrations,
			scripts,
		}
	}
}

impl GameModuleFactory for RegisteredFactory {
	fn object_scripts(&self) -> &[ObjectScriptRegistration] {
		&self.native_registrations
	}

	fn project_scripts(&self) -> Result<Vec<ProjectScriptRegistration>, String> {
		self.project_script_bindings()?
			.iter()
			.map(|binding| binding.resolve().cloned())
			.collect()
	}

	fn project_script_bindings(&self) -> Result<Vec<ProjectScriptBinding>, String> {
		let mut registrations = self.module.project_script_bindings()?;
		if let Some(scripts) = &self.scripts {
			registrations.extend(scripts.bindings()?);
		}
		Ok(registrations)
	}

	fn prefab_references(
		&self,
		settings: &serde_json::Value,
	) -> Result<ModuleSettingReferences, String> {
		self.module.prefab_references(settings)
	}

	fn create_progress(&self) -> Result<ProgressState, String> {
		self.module.create_progress()
	}

	fn create(
		&self,
		project: &ProjectData,
		scene: &SceneId,
	) -> Result<Box<dyn GameModule>, String> {
		self.module.create(project, scene)
	}

	fn create_prepared(
		&self,
		config: PreparedModuleConfig<'_>,
	) -> Result<Box<dyn GameModule>, String> {
		self.module.create_prepared(config)
	}
}
