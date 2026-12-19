//! Authored player configuration. Behavior targets use persistent scene keys;
//! no engine policy depends on demo roles, keyboard mappings, or editor layout.
mod behavior;
mod export_config;
mod physics_layers;
mod region_navigation;
mod scene_flow;
mod static_glb_import;
mod world_grid;
mod world_regions;
use crate::project_format::SizeBudget;
pub use behavior::{
	BehaviorDefinition, BehaviorSettings, BehaviorSpace, BehaviorSpec, ResolvedBehavior,
	SceneBehavior,
};
pub use export_config::{ProjectExportConfig, RuntimeExportFile};
pub use region_navigation::{RegionNavigationStep, RegionNavigator, RegionPath};
pub use scene_flow::{
	MAX_SCENE_ROUTES, SceneRoute, SceneRouteActivation, SceneRouteCondition, SceneRouteId,
	SceneRoutePreload,
};
pub use static_glb_import::{StaticGlbImportPreset, validate_static_glb_import_settings};
use std::collections::{HashMap, HashSet};
pub use world_grid::{WorldGridCell, WorldGridDraft, WorldGridPreview};
pub use world_regions::{RegionBounds, RegionControl, WorldCanopySource, WorldLod, WorldRegion, WorldResidency, WorldResidencyLimits};

pub(crate) use physics_layers::validate_required_physics_contacts;
pub use physics_layers::{COLLISION_LAYER_COUNT, PhysicsLayer, PhysicsLayers};
pub use physics_layers::{PhysicsContactIssue, inspect_physics_contacts};
use serde::{Deserialize, Serialize};

use crate::{
	EntityKey,
	input::InputProfile,
	scene_catalog::{SceneCatalog, SceneDescriptor, SceneId},
	scene_data::SceneData,
};

pub const PROJECT_SCHEMA_VERSION: u32 = 1;
pub const MAX_PROJECT_BYTES: usize = 1024 * 1024;
pub const MAX_BEHAVIORS: usize = 1024;
pub const MAX_BEHAVIOR_DEFINITIONS: usize = 1024;

/// Shared traversal budget for opaque native-module settings. Run this before
/// cloning/serializing a direct DTO as well as before accepting a project.
pub fn validate_gameplay_payload(settings: &serde_json::Value) -> Result<(), String> {
	let mut pending = vec![(settings, 0usize)];
	let mut nodes = 0usize;
	let mut bytes = 0usize;
	while let Some((value, depth)) = pending.pop() {
		nodes += 1;
		if depth > 16 || nodes > 16_384 || bytes > 256 * 1024 {
			return Err("Gameplay settings exceed their size or nesting budget".into());
		}
		match value {
			serde_json::Value::Object(fields) => {
				if fields.len() + pending.len() > 16_384 - nodes {
					return Err("Gameplay settings exceed their node budget".into());
				}
				for (key, value) in fields {
					bytes = bytes.saturating_add(key.len());
					pending.push((value, depth + 1));
				}
			}
			serde_json::Value::Array(values) => {
				if values.len() + pending.len() > 16_384 - nodes {
					return Err("Gameplay settings exceed their node budget".into());
				}
				pending.extend(values.iter().map(|value| (value, depth + 1)));
			}
			serde_json::Value::String(value) => bytes = bytes.saturating_add(value.len()),
			_ => {}
		}
	}
	if bytes > 256 * 1024 {
		return Err("Gameplay settings exceed their size budget".into());
	}
	Ok(())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectData {
	#[serde(deserialize_with = "crate::project_format::read_project_version")]
	pub schema_version: u32,
	pub name: String,
	pub scenes: SceneCatalog,
	pub startup_scene_id: SceneId,
	#[serde(default = "default_hz")]
	pub fixed_hz: u32,
	#[serde(default = "default_catchup")]
	pub max_catchup_steps: u32,
	#[serde(default)]
	pub behaviors: Vec<SceneBehavior>,
	#[serde(default)]
	pub behavior_definitions: Vec<BehaviorDefinition>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub input_profile: Option<InputProfile>,
	/// Omission allows every pair of layers to interact.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub physics_layers: Option<PhysicsLayers>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub rigid_body_scenes: Vec<crate::rigid_body_scene::ScenePhysics>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub gameplay_module: Option<String>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub game_hud: Option<crate::asset_catalog::AssetId>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub game_pause_ui: Option<crate::asset_catalog::AssetId>,
	/// Native modules own the typed schema. Core bounds the generic payload.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub gameplay_settings: Option<serde_json::Value>,
	/// Optional native host and additional files for standalone exports.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub export: Option<ProjectExportConfig>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub scene_routes: Vec<SceneRoute>,
	#[serde(
		default,
		skip_serializing_if = "crate::sequence::SequenceLibrary::is_empty"
	)]
	pub sequences: crate::sequence::SequenceLibrary,
	#[serde(default, skip_serializing_if = "crate::environment_profile::EnvironmentLibrary::is_empty")]
	pub environment: crate::environment_profile::EnvironmentLibrary,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub world_regions: Vec<WorldRegion>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub region_controls: Vec<RegionControl>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub world_residency: Vec<WorldResidency>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub world_lods: Vec<WorldLod>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub biome_assignments: Vec<crate::biome::BiomeAssignment>,
	#[serde(default, skip_serializing_if = "crate::visibility::VisibilitySettings::is_empty")]
	pub visibility: crate::visibility::VisibilitySettings,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub static_glb_import_presets: Vec<StaticGlbImportPreset>,
}

fn default_hz() -> u32 {
	60
}
fn default_catchup() -> u32 {
	8
}

impl ProjectData {
	/// A new authored project starts with no implicit game behavior. Applications
	/// may explicitly provide scene behavior through `behaviors`.
	pub fn for_scene(
		name: impl Into<String>,
		startup_scene: impl Into<String>,
		scene: &SceneData,
	) -> Result<Self, String> {
		Self::for_scene_with_id(name, SceneId::generate(), startup_scene, scene)
	}

	/// Supply an existing identity, or a stable identity for a transient tool
	/// document. Newly authored scenes normally use `for_scene` instead.
	pub fn for_scene_with_id(
		name: impl Into<String>,
		id: SceneId,
		startup_scene: impl Into<String>,
		scene: &SceneData,
	) -> Result<Self, String> {
		let mut scenes = SceneCatalog::default();
		scenes
			.insert(SceneDescriptor::new(id.clone(), startup_scene)?)
			.map_err(|e| e.to_string())?;
		let project = Self {
			schema_version: PROJECT_SCHEMA_VERSION,
			name: name.into(),
			scenes,
			startup_scene_id: id,
			fixed_hz: default_hz(),
			max_catchup_steps: default_catchup(),
			behaviors: Vec::new(),
			behavior_definitions: Vec::new(),
			input_profile: None,
			physics_layers: None,
			rigid_body_scenes: Vec::new(),
			gameplay_module: None,
			game_hud: None,
			game_pause_ui: None,
			gameplay_settings: None,
			export: None,
			scene_routes: Vec::new(),
			sequences: Default::default(),
			environment: Default::default(),
			world_regions: Vec::new(),
			region_controls: Vec::new(),
			world_residency: Vec::new(),
			world_lods: Vec::new(),
			biome_assignments: Vec::new(),
			visibility: Default::default(),
			static_glb_import_presets: Vec::new(),
		};
		project.validate_scene(scene)?;
		Ok(project)
	}

	/// A streamed cell uses the persistent world's environment profile.
	pub fn environment_profile_for(&self, scene: &SceneId) -> Option<&crate::environment_profile::EnvironmentProfile> {
		let world = self.world_regions.iter().find(|region| &region.scene == scene)
			.map_or(scene, |region| &region.world);
		self.environment.profile_for(world)
	}

	pub fn validate(&self) -> Result<(), String> {
		self.validated_definitions().map(|_| ())
	}

	pub(crate) fn validate_biome_assignments(&self) -> Result<(), String> {
		if self.biome_assignments.len() > 4096 {
			return Err("Project exceeds 4,096 biome assignments".into());
		}
		if self.biome_assignments.is_empty() {
			return Ok(());
		}
		let regions: HashMap<_, _> = self
			.world_regions
			.iter()
			.map(|region| (&region.scene, region.bounds))
			.collect();
		let mut used = HashSet::new();
		for assignment in &self.biome_assignments {
			assignment.validate()?;
			self.scenes
				.get(&assignment.scene_id)
				.map_err(|error| error.to_string())?;
			if !used.insert((&assignment.scene_id, &assignment.rule_id)) {
				return Err("A scene can have only one assignment for each biome rule".into());
			}
			if let Some(bounds) = regions.get(&assignment.scene_id)
				&& assignment.bounds != *bounds
			{
				return Err("A streamed cell biome assignment must match its authored bounds".into());
			}
		}
		Ok(())
	}

	pub(crate) fn upsert_biome_assignment(&mut self, assignment: crate::biome::BiomeAssignment) {
		if let Some(previous) = self.biome_assignments.iter_mut().find(|previous| {
			previous.scene_id == assignment.scene_id && previous.rule_id == assignment.rule_id
		}) {
			*previous = assignment;
		} else {
			self.biome_assignments.push(assignment);
		}
		self.biome_assignments.sort_unstable_by(|left, right| {
			(left.scene_id.as_str(), &left.rule_id).cmp(&(right.scene_id.as_str(), &right.rule_id))
		});
	}

	pub fn startup_scene_path(&self) -> Result<&str, String> {
		self.scene_path(&self.startup_scene_id)
	}
	pub fn scene_path(&self, id: &SceneId) -> Result<&str, String> {
		self.scenes
			.get(id)
			.map(|s| s.asset_path())
			.map_err(|e| e.to_string())
	}
}
