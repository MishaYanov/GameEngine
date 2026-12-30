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
use std::{
	collections::{BTreeMap, HashSet},
	path::Path,
	sync::Arc,
};

mod arrivals;
mod camera_blend;
mod effects;
mod migrations;
mod progress;
mod variables;
pub use variables::Value;
mod protocol;
mod reload;
pub use progress::{Checkpoint, Progress, SpatialEvent};
pub use protocol::TargetRay;
pub use reload::{finish_step, reload_status, script_budget, target_ray, tick_editor};

pub const ID: &str = "project";
pub const ARTIFACT: &str = "gameplay/main.wasm";

/// Assets for script-selected UI must be captured even when no HUD is configured.
pub fn screen_assets(
	project: &ProjectData,
) -> Result<Vec<engine_core::asset_catalog::AssetId>, String> {
	if project.gameplay_module.as_deref() != Some(ID) {
		return Ok(Vec::new());
	}
	Ok(Settings::parse(project)?.screens.into_values().collect())
}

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
	entrances: Vec<arrivals::Entrance>,
	variables: variables::Schema,
	screen_actions: BTreeMap<String, BTreeMap<String, String>>,
	screens: BTreeMap<String, engine_core::asset_catalog::AssetId>,
	effects: Vec<effects::Cue>,
	reduced_motion: bool,
	events: Vec<String>,
	runtime: Vec<String>,
	targeting: Option<Targeting>,
	actions: Vec<String>,
	objects: Vec<EntityKey>,
	save_id: Option<String>,
	save_version: Option<u32>,
	save_migrations: Vec<migrations::Migration>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Targeting {
	mask: u32,
	distance: f32,
	#[serde(default)]
	center: bool,
	#[serde(default)]
	exclude: Option<EntityKey>,
}
impl Settings {
	fn parse(project: &ProjectData) -> Result<Self, String> {
		let settings: Self = match &project.gameplay_settings {
			None => Self::default(),
			Some(value) => serde_json::from_value(value.clone())
				.map_err(|e| format!("Project gameplay settings: {e}"))?,
		};
		if settings.screens.len() > 16 || settings.screens.keys().any(|id| !progress::valid_id(id))
		{
			return Err("Expected up to 16 named gameplay screens".into());
		}
		for names in [&settings.events, &settings.runtime] {
			let mut ids = HashSet::new();
			if names.len() > 64
				|| names
					.iter()
					.any(|name| !progress::valid_id(name) || !ids.insert(name))
			{
				return Err("Expected at most 64 distinct runtime or event identifiers".into());
			}
		}
		if let Some(t) = &settings.targeting
			&& (t.mask == 0
				|| !t.distance.is_finite()
				|| t.distance <= 0.
				|| t.distance > 100000.
				|| t.exclude
					.as_ref()
					.is_some_and(|key| !settings.objects.contains(key)))
		{
			return Err("Targeting requires a nonzero mask, positive distance up to 100000 and a declared exclusion".into());
		}
		if settings.variables.len() > 32
			|| settings
				.variables
				.keys()
				.any(|id| !progress::valid_id(id) || settings.runtime.contains(id))
		{
			return Err(
				"Expected up to 32 distinct gameplay variables outside runtime keys".into(),
			);
		}
		let mut seen = HashSet::new();
		if settings.actions.len() > 32
			|| settings
				.actions
				.iter()
				.any(|id| !progress::valid_id(id) || !seen.insert(id))
		{
			return Err("Expected at most 32 distinct gameplay action identifiers".into());
		}
		for (screen, bindings) in &settings.screen_actions {
			if !settings.screens.contains_key(screen)
				|| bindings.iter().any(|(key, source)| {
					!settings.actions.contains(key) || !settings.actions.contains(source)
				}) {
				return Err(format!(
					"Screen {screen} must map declared gameplay actions"
				));
			}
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
		arrivals::validate(&settings, project)?;
		migrations::validate(&settings)?;
		effects::validate(&settings)?;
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
			let (packet, ray) = protocol::input(self, world, state, context, module.version())?;
			let (output, used, limit) = module.invoke_metered(packet)?;
			if let Program::Editor(live) = &self.module
				&& context.is_some()
			{
				live.sample(used, limit, ray);
			}
			protocol::actions(
				self,
				world,
				&output,
				context,
				module.version(),
				!state.events.is_empty(),
			)
		};
		match &self.module {
			Program::Fixed(module) => run(module, tick),
			Program::Editor(live) => live.invoke(tick, run),
		}
	}
}

impl GameModule for Rules {
	fn arrival(
		&self,
		progress: ProgressView<'_>,
	) -> Result<Option<(EntityKey, EntityKey)>, String> {
		progress
			.get::<Progress>()
			.and_then(|s| s.arrival.as_ref())
			.filter(|a| a.scene == self.scene)
			.map(|a| a.resolve(&self.settings))
			.transpose()
	}
	fn owns_projection(&self) -> bool {
		self.settings.targeting.is_some()
			|| self.settings.effects.iter().any(effects::Cue::changes_lens)
	}
	fn presentation_camera(
		&self,
		camera: &engine_core::Camera,
		progress: ProgressView<'_>,
	) -> engine_core::Camera {
		let mut view = camera.clone();
		if let Some(p) = progress.get::<Progress>() {
			if let Some(blend) = p.blend && !self.settings.reduced_motion {
				blend.apply(&mut view);
			}
			p.effects.apply_lens(&self.scene, &mut view);
		}
		view
	}
	fn captures_controls(&self, progress: ProgressView<'_>) -> bool {
		progress
			.get::<Progress>()
			.is_some_and(Progress::captures_controls)
	}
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
		if let Some(state) = progress.get::<Progress>() {
			for (id, value) in state.variables() {
				if !variables::persistent(&self.settings.variables, id, value)? {
					return Err(format!(
						"Saved gameplay variable {id} is no longer persistent"
					));
				}
			}
		}
		for entity in &world.data().entities {
			if let Some(stop) = entity.audio_source.as_ref().and_then(|source| source.settings.stop_event.as_ref())
				&& !self.settings.events.contains(stop)
			{
				return Err(format!("Audio source {} references undeclared stop event {stop}", entity.key.as_str()));
			}
			if let Some(engine_core::components::AudioEventBinding::ProjectEvent { name }) = entity
				.audio_source
				.as_ref()
				.and_then(|source| source.settings.event.as_ref())
				&& !self.settings.events.contains(name)
			{
				return Err(format!(
					"Audio source {} references undeclared project event {name}",
					entity.key.as_str()
				));
			}
		}
		self.invoke(world, progress, None)
			.map(Some)
			.map_err(|e| format!("gameplay/main.rs entry in {}: {e}", self.scene.as_str()))
	}
	fn route_flag(&self, key: &str, progress: ProgressView<'_>) -> Option<bool> {
		progress::valid_id(key).then(|| {
			progress.get::<Progress>().is_some_and(|p| {
				matches!(
					p.variables().get(key).or_else(|| p.temporary.get(key)),
					Some(Value::Flag(true))
				) || p
					.runtime
					.get(key)
					.or_else(|| p.values.get(key))
					.is_some_and(|v| *v != 0)
			})
		})
	}
	fn plan_with_progress(
		&self,
		ctx: GameplayContext<'_>,
		out: &mut ActionWriter<'_>,
	) -> Result<(), String> {
		let actions = self
			.invoke(ctx.world, ctx.progress, Some(&ctx))
			.map_err(|e| format!("gameplay/main.rs update in {}: {e}", self.scene.as_str()))?;
		if let Some(blend) = ctx.progress.get::<Progress>().and_then(|p| p.blend) {
			out.push_progress::<Progress>(progress::Change::Blend(blend.next()))?;
		}
		let travel = actions.iter().any(|action| {
			matches!(
				action,
				SimulationAction::RequestScene { .. } | SimulationAction::ReloadScene
			)
		});
		for action in actions {
			out.push(action)?;
		}
		if travel {
			return Ok(());
		}
		effects::plan(self, &ctx, out)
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
