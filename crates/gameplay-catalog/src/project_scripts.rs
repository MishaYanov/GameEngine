//! Build and prepare an immutable set of project Rust scripts for one Play run.

use std::{
	collections::BTreeMap,
	path::{Path, PathBuf},
	sync::{Arc, OnceLock},
};

mod compilation;
mod widget;
pub(crate) use compilation::GameplaySources;
pub use compilation::{compile, compile_gameplay, compile_gameplay_inputs, gameplay_sources};
pub use widget::{WidgetEvent, WidgetInstance, WidgetProgram, WidgetUpdate};

use bridge::script_assets;
use engine_core::{
	asset_catalog::{AssetId, AssetKind, PersistentAsset},
	components::{
		MAX_RUST_SCRIPT_BYTES, ParticleBurstSettings, ParticleEmitterSettings, ScriptDescriptor,
		ScriptProperty, ScriptSettings, project_script_id,
	},
	simulation_session::{
		ObjectScript, ObjectScriptAction, ObjectScriptCommands, ObjectScriptContext,
		ProjectScriptBinding, ProjectScriptRegistration, ProjectileHit,
	},
};
use engine_script_runtime::{
	Hook, ObjectTransform, ScriptCommand, ScriptContext, ScriptModule, ScriptState, Setting,
};

#[derive(Clone)]
pub enum ScriptSource {
	Rust,
	/// Trusted Editor authoring. The viewport explicitly opts into live updates.
	Editor,
	Packaged,
	Auto,
	Prepared(Arc<BTreeMap<PathBuf, Vec<u8>>>),
}

pub(crate) struct ProjectScripts {
	root: PathBuf,
	source: ScriptSource,
	bindings: OnceLock<Result<Vec<ProjectScriptBinding>, String>>,
}

impl ProjectScripts {
	pub(crate) fn new(root: PathBuf, source: ScriptSource) -> Self {
		Self {
			root,
			source,
			bindings: OnceLock::new(),
		}
	}

	pub(crate) fn bindings(&self) -> Result<Vec<ProjectScriptBinding>, String> {
		self.bindings.get_or_init(|| self.load()).clone()
	}

	fn load(&self) -> Result<Vec<ProjectScriptBinding>, String> {
		let assets = script_assets::catalog(&self.root)?;
		let packaged = matches!(self.source, ScriptSource::Packaged)
			|| matches!(self.source, ScriptSource::Auto)
				&& self.root.join("script-compiled").is_dir();
		let mut entries = Vec::new();
		for asset in assets
			.assets
			.iter()
			.filter(|asset| asset.kind == AssetKind::RustScript)
		{
			// Snapshot authoring input once, even for prefabs spawned later. Only
			// an enabled attachment needs its metadata, compiler or diagnostics.
			if !packaged && !matches!(self.source, ScriptSource::Prepared(_)) {
				let source = script_assets::read_source(&self.root, asset);
				let asset = asset.clone();
				entries.push(ProjectScriptBinding::deferred(
					project_script_id(&asset.id),
					move || {
						let text = source?;
						let metadata = script_assets::metadata(&asset, &text)?;
						let bytes = compile(&asset.path, &text)?;
						Ok(registration(metadata, load_module(&asset.path, &bytes)?))
					},
				));
				continue;
			}
			// Export preflight and packaged scripts still validate the ABI eagerly.
			let (text, module) = if let ScriptSource::Prepared(files) = &self.source {
				let artifact = script_assets::artifact_path(&asset.id);
				let Some(bytes) = files.get(Path::new(&artifact)) else {
					continue;
				};
				(
					script_assets::read_source(&self.root, asset)?,
					load_module(&asset.path, bytes)?,
				)
			} else {
				let text = script_assets::read_packaged_source(&self.root, asset)?;
				let bytes = script_assets::read_artifact(&self.root, &asset.id)?;
				(text, load_module(&asset.path, &bytes)?)
			};
			let metadata = script_assets::metadata(asset, &text)?;
			entries.push(ProjectScriptBinding::ready(registration(metadata, module)));
		}
		Ok(entries)
	}
}

pub fn descriptors(root: &Path) -> Result<Vec<ScriptDescriptor>, String> {
	let catalog = script_assets::catalog(root)?;
	catalog
		.assets
		.iter()
		.filter(|asset| asset.kind == AssetKind::RustScript)
		.map(|asset| script_assets::descriptor(asset, &script_assets::read_source(root, asset)?))
		.collect()
}

/// Validate a draft's metadata and load the compiled script through the production ABI.
/// Returns the artifact size. Compilation uses the same disposable workspace as Play.
pub fn check_draft(asset: &PersistentAsset, source: &str) -> Result<usize, String> {
	if asset.kind != AssetKind::RustScript {
		return Err("Choose a Rust script asset".into());
	}
	if source.len() > MAX_RUST_SCRIPT_BYTES || asset.bytes != source.len() as u64 {
		return Err("Rust script draft size must match its metadata and fit within 64 KiB".into());
	}
	asset.validate()?;
	script_assets::metadata(asset, source)?;
	let bytes = compile(&asset.path, source)?;
	ScriptModule::load(&bytes).map_err(|error| format!("{}: {error}", asset.path))?;
	Ok(bytes.len())
}

fn load_module(path: &str, bytes: &[u8]) -> Result<ScriptModule, String> {
	ScriptModule::load(bytes).map_err(|error| format!("{path}: {error}"))
}

fn registration(
	metadata: script_assets::ScriptMetadata,
	module: ScriptModule,
) -> ProjectScriptRegistration {
	let captured = metadata.descriptor.clone();
	let sprites: Arc<[AssetId]> = metadata.particle_sprites.into();
	ProjectScriptRegistration {
		descriptor: metadata.descriptor,
		instantiate: Arc::new(move |saved: &ScriptSettings| {
			let settings = captured
				.fields
				.iter()
				.filter_map(|field| {
					let key = field.key();
					let value = match captured.property(saved, key)? {
						ScriptProperty::Boolean(value) => Setting::Boolean(value),
						ScriptProperty::Number(value) => Setting::Number(value),
						ScriptProperty::Text(value) => Setting::Text(value),
					};
					Some((key.to_owned(), value))
				})
				.collect();
			Ok(Box::new(Instance {
				module: module.clone(),
				state: ScriptState::default(),
				settings: Arc::new(settings),
				sprites: sprites.clone(),
			}))
		}),
	}
}

#[derive(Clone)]
struct Instance {
	module: ScriptModule,
	state: ScriptState,
	settings: Arc<BTreeMap<String, Setting>>,
	sprites: Arc<[AssetId]>,
}

impl Instance {
	fn invoke(
		&mut self,
		hook: Hook<'_>,
		context: &ObjectScriptContext<'_>,
		output: &mut ObjectScriptCommands<'_, '_>,
	) -> Result<(), String> {
		for command in self.call(hook, context)? {
			match command {
				ScriptCommand::SetLocalPosition(position) => output.set_local_position(position)?,
				ScriptCommand::ExcludeParticlesInBox {
					center,
					half_extents,
				} => output.exclude_particles_in_box(center, half_extents)?,
				ScriptCommand::SetLocalYaw(value) => output.set_local_yaw(value)?,
				ScriptCommand::SetSaturation {
					value,
					duration_ticks,
				} => output.set_saturation(value, duration_ticks)?,
				ScriptCommand::SetAnimatorBool { parameter, value } => {
					output.set_animator_bool(parameter, value)?
				}
				ScriptCommand::EmitParticleBurst { effect, position } => {
					let id = AssetId::new(effect)?;
					if !self.sprites.contains(&id) {
						return Err(
							"Script must declare the sprite in particle_sprites before emitting it"
								.into(),
						);
					}
					output.emit_particle_burst(
						position,
						ParticleBurstSettings {
							count: 12,
							settings: ParticleEmitterSettings {
								sprite_asset_id: Some(id),
								..Default::default()
							},
						},
					)?;
				}
				ScriptCommand::DestroyOwner => output.destroy_owner()?,
				ScriptCommand::SetWidgetOpacity(_)
				| ScriptCommand::SetWidgetText(_)
				| ScriptCommand::SetWidgetVisible(_)
				| ScriptCommand::ActivateWidgetAction => {
					return Err("Widget commands require a UI attachment".into());
				}
			}
		}
		Ok(())
	}

	fn call(
		&mut self,
		hook: Hook<'_>,
		context: &ObjectScriptContext<'_>,
	) -> Result<Vec<ScriptCommand>, String> {
		let references = context
			.reference_transforms()
			.map(|(name, transform)| {
				(
					name.to_owned(),
					ObjectTransform {
						position: transform.position,
						rotation: transform.rotation,
						scale: transform.scale,
					},
				)
			})
			.collect();
		self.module.invoke(
			&mut self.state,
			hook,
			&ScriptContext {
				tick: context.tick(),
				step_seconds: context.step_seconds(),
				owner: context.owner().key.as_str(),
				owner_yaw: context.owner_yaw()?,
				settings: &self.settings,
				references: &references,
			},
		)
	}
}

impl ObjectScript for Instance {
	fn clone_instance(&self) -> Box<dyn ObjectScript> {
		Box::new(self.clone())
	}
	fn on_start(
		&mut self,
		context: &ObjectScriptContext<'_>,
		output: &mut ObjectScriptCommands<'_, '_>,
	) -> Result<(), String> {
		self.invoke(Hook::Start, context, output)
	}
	fn on_fixed_update(
		&mut self,
		context: &ObjectScriptContext<'_>,
		output: &mut ObjectScriptCommands<'_, '_>,
	) -> Result<(), String> {
		self.invoke(Hook::FixedUpdate, context, output)
	}
	fn on_action(
		&mut self,
		context: &ObjectScriptContext<'_>,
		input: ObjectScriptAction<'_>,
		output: &mut ObjectScriptCommands<'_, '_>,
	) -> Result<(), String> {
		self.invoke(
			Hook::Action {
				id: input.id,
				pressed: input.pressed,
			},
			context,
			output,
		)
	}
	fn on_hit(
		&mut self,
		context: &ObjectScriptContext<'_>,
		hit: &ProjectileHit,
		output: &mut ObjectScriptCommands<'_, '_>,
	) -> Result<(), String> {
		self.invoke(
			Hook::Hit {
				position: hit.position,
				normal: hit.normal,
				target: hit.target.key.as_str(),
			},
			context,
			output,
		)
	}
	fn on_destroy(&mut self, context: &ObjectScriptContext<'_>) -> Result<(), String> {
		self.call(Hook::Destroy, context).map(|_| ())
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	const VALID_SCRIPT: &str = "use engine_script_sdk::Script;
#[derive(Default)]
struct Behavior;
impl Script for Behavior {}
engine_script_sdk::export_script!(Behavior);
";

	fn draft(path: &str, source: &str) -> PersistentAsset {
		PersistentAsset {
			id: AssetId::generate(),
			path: path.into(),
			kind: AssetKind::RustScript,
			aliases: Vec::new(),
			revision: 1,
			fingerprint: "0".repeat(64),
			bytes: source.len() as u64,
			source_path: None,
			meshes: Vec::new(),
			dependencies: Vec::new(),
		}
	}

	#[test]
	fn draft_checks_paths_metadata_and_source_budget_before_rustc() {
		for path in ["../behavior.rs", "scripts/behavior.txt"] {
			assert!(check_draft(&draft(path, VALID_SCRIPT), VALID_SCRIPT).is_err());
		}
		let path = "scripts/behavior.rs";
		let bad_metadata = "// engine-script {not-json}";
		let error = check_draft(&draft(path, bad_metadata), bad_metadata).unwrap_err();
		assert!(error.starts_with("scripts/behavior.rs:1: "), "{error}");
		let oversize = " ".repeat(MAX_RUST_SCRIPT_BYTES + 1);
		let error = check_draft(&draft(path, VALID_SCRIPT), &oversize).unwrap_err();
		assert!(error.contains("64 KiB"), "{error}");
	}

	#[test]
	#[ignore = "requires the wasm32-unknown-unknown Rust standard library"]
	fn draft_check_reports_source_line_checks_wasm_abi_and_can_retry() {
		let path = "scripts/behavior.rs";
		let invalid_source = "compile_error!(\"draft is incomplete\");";
		let error = check_draft(&draft(path, invalid_source), invalid_source).unwrap_err();
		assert!(error.contains("scripts/behavior.rs:1:"), "{error}");
		assert!(error.contains("draft is incomplete"), "{error}");
		let missing_abi = "pub fn hello() {}";
		let error = check_draft(&draft(path, missing_abi), missing_abi).unwrap_err();
		assert!(!error.contains("Rust script compilation failed"), "{error}");
		assert!(error.starts_with("scripts/behavior.rs: "), "{error}");
		assert!(check_draft(&draft(path, VALID_SCRIPT), VALID_SCRIPT).unwrap() > 0);
	}

	#[test]
	#[ignore = "requires the wasm32-unknown-unknown Rust standard library"]
	fn wasm_saturation_reaches_only_its_owner_and_rejects_invalid_transitions() {
		use engine_core::{
			EntityKey, SceneData,
			components::{ComponentId, ScriptComponent},
			project::ProjectData,
			scene_catalog::SceneId,
			scene_data::{CURRENT_SCHEMA_VERSION, EntityData},
			simulation_session::{
				ConfiguredBehaviorFactory, GameModule, GameModuleFactory, SimulationSession,
			},
		};

		struct Factory(ProjectScriptRegistration);
		impl GameModuleFactory for Factory {
			fn project_scripts(&self) -> Result<Vec<ProjectScriptRegistration>, String> {
				Ok(vec![self.0.clone()])
			}
			fn create(
				&self,
				project: &ProjectData,
				scene: &SceneId,
			) -> Result<Box<dyn GameModule>, String> {
				ConfiguredBehaviorFactory.create(project, scene)
			}
		}

		let source = r#"
			use engine_script_sdk::{Context, Script};
			#[derive(Default)]
			struct Behavior;
			impl Script for Behavior {
				fn on_start(&mut self, context: &mut Context<'_>) {
					match context.owner() {
						"bad-value" => context.set_saturation(1.1, 0),
						"bad-duration" => context.set_saturation(0.5, 1_000_001),
						_ => context.set_saturation(0.0, 2),
					}
				}
			}
			engine_script_sdk::export_script!(Behavior);
		"#;
		let asset = draft("scripts/saturation.rs", source);
		let metadata = script_assets::metadata(&asset, source).unwrap();
		let bytes = compile(&asset.path, source).unwrap();
		let factory = Factory(registration(
			metadata,
			load_module(&asset.path, &bytes).unwrap(),
		));
		let session = |name: &str| {
			let mut owner =
				EntityData::new(EntityKey::new(name).unwrap(), name, "models/unit.gltf");
			owner.scripts.push(ScriptComponent {
				id: ComponentId::generate(),
				enabled: true,
				settings: ScriptSettings {
					script_id: factory.0.descriptor.id.clone(),
					config_version: 1,
					properties: Default::default(),
					references: Default::default(),
				},
			});
			let other = EntityData::new(
				EntityKey::new("other").unwrap(),
				"Other",
				"models/unit.gltf",
			);
			let data = SceneData {
				schema_version: CURRENT_SCHEMA_VERSION,
				entities: vec![owner, other],
				bindings: Default::default(),
				camera: Default::default(),
				default_game_camera: None,
				environment: Default::default(),
				navigation: None,
				lights: vec![],
				organization: Default::default(),
			};
			let project = ProjectData::for_scene("Scripts", "scenes/main.json", &data).unwrap();
			SimulationSession::with_factory(project, Arc::new(data), &factory).unwrap()
		};
		let mut game = session("owner");
		for expected in [1., 0.5, 0.] {
			assert_eq!(game.tick(1. / 60.).unwrap().steps, 1);
			assert_eq!(game.materials().len(), 1);
			assert_eq!(
				game.materials()[&EntityKey::new("owner").unwrap()].saturation,
				Some(expected)
			);
		}
		for name in ["bad-value", "bad-duration"] {
			let mut game = session(name);
			assert!(game.tick(1. / 60.).unwrap_err().contains("Material"));
			assert_eq!(game.tick_index(), 0);
			assert!(game.materials().is_empty());
		}
	}
}
