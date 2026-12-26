//! Trusted host adapter for a project's bounded Wasm gameplay module.
use crate::project_scripts::{ScriptSource, compile_gameplay};
use engine_core::{
	EntityKey,
	command::GameplayModuleDescriptorDto,
	game_progress::{ProgressState, ProgressView},
	project::ProjectData,
	scene_catalog::SceneId,
	simulation_session::{
		ActionWriter, GameModule, GameModuleFactory, GameplayContext, GameplayStatus, InputFrame,
		SimulationAction,
	},
	world::RuntimeWorld,
};
use engine_script_runtime::GameplayModule;
use serde::Deserialize;
use std::{collections::HashSet, path::Path, sync::Arc};

mod progress;
mod protocol;
mod reload;
pub use progress::{Checkpoint, Progress};
pub use reload::{reload_status, tick_editor};

pub const ID: &str = "project";
pub const ARTIFACT: &str = "gameplay/main.wasm";

pub fn descriptor() -> GameplayModuleDescriptorDto {
	GameplayModuleDescriptorDto {
		id: ID.into(),
		label: "Project gameplay".into(),
		description: "Run the game's assets/gameplay/main.rs module.".into(),
		default_roles: Vec::new(),
		scene_roles: Default::default(),
	}
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Settings {
	actions: Vec<String>,
	objects: Vec<EntityKey>,
	save_id: Option<String>,
	save_version: Option<u32>,
}
impl Settings {
	fn parse(project: &ProjectData) -> Result<Self, String> {
		let settings: Self = match &project.gameplay_settings {
			None => Self::default(),
			Some(value) => serde_json::from_value(value.clone())
				.map_err(|e| format!("Project gameplay settings: {e}"))?,
		};
		let mut seen = HashSet::new();
		if settings.actions.len() > 32
			|| settings
				.actions
				.iter()
				.any(|id| !progress::valid_id(id) || !seen.insert(id))
		{
			return Err("Expected at most 32 distinct gameplay action identifiers".into());
		}
		let mut keys = HashSet::new();
		if settings.objects.len() > 1024
			|| settings
				.objects
				.iter()
				.any(|key| key.validate().is_err() || key.as_str().len() > 256 || !keys.insert(key))
		{
			return Err("Expected at most 1024 distinct gameplay object keys".into());
		}
		match (&settings.save_id, settings.save_version) {
			(None, None) => {}
			(Some(id), Some(1..)) if progress::valid_id(id) => {}
			_ => return Err("Use a gameplay save_id and a positive save_version together".into()),
		}
		Ok(settings)
	}
}

/// Stable opt-in slot identity. The host owns file names and storage policy.
pub fn save_slot(project: &ProjectData) -> Result<Option<(String, u32)>, String> {
	if project.gameplay_module.as_deref() != Some(ID) {
		return Ok(None);
	}
	let settings = Settings::parse(project)?;
	Ok(settings.save_id.zip(settings.save_version))
}

struct Factory {
	settings: Arc<Settings>,
	module: Option<Program>,
}

#[derive(Clone)]
enum Program {
	Fixed(GameplayModule),
	Editor(reload::Live),
}

pub(super) fn factory(
	project: &ProjectData,
	inputs: Option<(&Path, &ScriptSource)>,
) -> Result<Arc<dyn GameModuleFactory>, String> {
	let settings = Arc::new(Settings::parse(project)?);
	let module = inputs
		.map(|(root, source)| {
			if matches!(source, ScriptSource::Editor) {
				reload::Live::new(root).map(Program::Editor)
			} else {
				load(root, source).map(Program::Fixed)
			}
		})
		.transpose()
		.map_err(|e| format!("Project gameplay ({ARTIFACT}): {e}"))?;
	Ok(Arc::new(Factory { settings, module }))
}

fn load(root: &Path, source: &ScriptSource) -> Result<GameplayModule, String> {
	match source {
		ScriptSource::Prepared(files) => GameplayModule::load(
			files
				.get(Path::new(ARTIFACT))
				.ok_or("Missing compiled gameplay module")?,
		),
		ScriptSource::Rust | ScriptSource::Editor => GameplayModule::load(&compile_gameplay(root)?),
		ScriptSource::Auto
			if root
				.join("gameplay/main.rs")
				.try_exists()
				.map_err(|e| e.to_string())? =>
		{
			GameplayModule::load(&compile_gameplay(root)?)
		}
		ScriptSource::Packaged | ScriptSource::Auto => {
			GameplayModule::load(&bridge::script_assets::read_gameplay_file(
				root,
				ARTIFACT,
				bridge::script_assets::MAX_SCRIPT_ARTIFACT_BYTES,
			)?)
		}
	}
}

impl GameModuleFactory for Factory {
	fn create_progress(&self) -> Result<ProgressState, String> {
		ProgressState::new(Progress::default())
	}
	fn create(&self, _: &ProjectData, scene: &SceneId) -> Result<Box<dyn GameModule>, String> {
		Ok(Box::new(Rules {
			settings: self.settings.clone(),
			scene: scene.clone(),
			module: self
				.module
				.clone()
				.ok_or("Project gameplay requires an asset root")?,
		}))
	}
}

struct Rules {
	settings: Arc<Settings>,
	scene: SceneId,
	module: Program,
}

impl Rules {
	fn invoke(
		&self,
		world: &RuntimeWorld,
		progress: ProgressView<'_>,
		tick: Option<&GameplayContext<'_>>,
	) -> Result<Vec<SimulationAction>, String> {
		let state = progress.get::<Progress>().ok_or("Missing gameplay state")?;
		let run = |module: &GameplayModule, context: Option<&GameplayContext<'_>>| {
			let packet = protocol::input(self, world, state, context)?;
			let output = module.invoke(packet)?;
			protocol::actions(self, world, &output, context.is_none())
		};
		match &self.module {
			Program::Fixed(module) => run(module, tick),
			Program::Editor(live) => live.invoke(tick, run),
		}
	}
}

impl GameModule for Rules {
	fn authoring_tools(&self) -> Option<&dyn std::any::Any> {
		match &self.module {
			Program::Editor(live) => Some(live),
			Program::Fixed(_) => None,
		}
	}
	fn prepare_entry(
		&self,
		world: &RuntimeWorld,
		progress: ProgressView<'_>,
	) -> Result<Option<Vec<SimulationAction>>, String> {
		self.invoke(world, progress, None)
			.map(Some)
			.map_err(|e| format!("Gameplay entry {}: {e}", self.scene.as_str()))
	}
	fn route_flag(&self, key: &str, progress: ProgressView<'_>) -> Option<bool> {
		progress::valid_id(key).then(|| {
			progress
				.get::<Progress>()
				.and_then(|p| p.values.get(key))
				.is_some_and(|v| *v != 0)
		})
	}
	fn plan_with_progress(
		&self,
		ctx: GameplayContext<'_>,
		out: &mut ActionWriter<'_>,
	) -> Result<(), String> {
		let actions = self
			.invoke(ctx.world, ctx.progress, Some(&ctx))
			.map_err(|e| format!("Gameplay update {}: {e}", self.scene.as_str()))?;
		for action in actions {
			out.push(action)?;
		}
		Ok(())
	}
	fn needs_tick(&self, _: &InputFrame) -> bool {
		true
	}
	fn plan(
		&self,
		_: &RuntimeWorld,
		_: &InputFrame,
		_: f32,
		_: &mut ActionWriter<'_>,
	) -> Result<(), String> {
		Err("Project gameplay requires run progress".into())
	}
	fn status(&self, progress: ProgressView<'_>) -> Option<GameplayStatus> {
		progress.get::<Progress>()?.hud.clone()
	}
}
