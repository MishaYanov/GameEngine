//! Typed component adapters over the existing single entity backing store.
mod audio_source;
mod entity;
mod fog;
mod interactable;
mod light;
mod native_behavior;
mod particle_emitter;
mod player_controller;
mod post_process;
mod projectile;
mod scene_validation;
mod script;
mod sky;
mod terrain_tile;
mod water_surface;

use crate::{
	asset_catalog::AssetId,
	scene_data::{validate_model_path, ColliderData, EntityData, MaterialOverrideData, SceneData},
	EntityKey,
};
pub use audio_source::{
	AudioEventBinding, AudioSourceBus, AudioSourceComponent, AudioSourcePlayback,
	AudioSourceSettings, AudioSourceSpatial, LegacyCombatCue,
};
pub use fog::SceneFog;
pub use interactable::{
	interaction_reachable, InteractableComponent, InteractableSettings, MAX_INTERACTION_REACH,
};
pub use light::{LightComponent, LightSettings, SpotCone};
pub use post_process::PostProcessSettings;
mod scene_lighting;
pub use scene_lighting::{ExposureSettings, SceneLighting};
mod scene_acoustics;
pub use scene_acoustics::{AcousticZone, MAX_ACOUSTIC_ZONES, RoomAcoustics, SceneAcoustics};
mod volumetric_fog;
pub use volumetric_fog::{VolumetricFog, VolumetricQuality};
pub use native_behavior::{NativeBehaviorComponent, NativeBehaviorSpec};
pub(crate) use particle_emitter::MAX_PARTICLES_PER_EMITTER;
pub use particle_emitter::{
	ParticleBurstSettings, ParticleCollisionSettings, ParticleEmissionDirection, ParticleEmitterComponent,
	ParticleEmitterSettings, ParticleLifetimeCurve, ParticleLifetimeKey, ParticleSimulationSpace,
	ParticleSpriteBlend, ParticleSpritePlayback, ParticleSpriteSheet, ParticleVariation,
	MAX_ENABLED_PARTICLE_EMITTERS, MAX_PARTICLE_LIFETIME_KEYS,
};
pub use player_controller::{
	InputActionsRef, PlayerControllerComponent, PlayerControllerSettings, PlayerMovementSpace,
};
pub use projectile::{ProjectileLauncherSettings, ProjectileSettings};
pub use scene_validation::{validate_scene_components, validate_scene_components_with_slots};
pub use script::{
	project_script_asset, project_script_id, ScriptComponent, ScriptDescriptor, ScriptField,
	ScriptIssue, ScriptProperty, ScriptReference, ScriptReferenceField, ScriptReferenceKind,
	ScriptSettings, MAX_RUST_SCRIPT_BYTES, MAX_SCRIPTS_PER_OBJECT,
};
use serde::{Deserialize, Deserializer, Serialize};
pub use sky::{
	SceneEnvironment, SkyBackground, SkyComponent,
	SkySettings, DEFAULT_AMBIENT_LINEAR, MAX_SKY_EXPOSURE_EV, MAX_SKY_PANORAMA_FILE_BYTES, MAX_SKY_PANORAMA_HEIGHT,
	MAX_SKY_PANORAMA_WIDTH,
};
use std::collections::{BTreeMap, HashMap, HashSet};
pub use terrain_tile::{TerrainTileComponent, TerrainTileSettings};
pub use water_surface::{WaterSurfaceComponent, WaterSurfaceSettings};

pub const MAX_COMPONENTS_PER_OBJECT: usize = 16;
pub const MAX_NATIVE_BEHAVIORS_PER_OBJECT: usize = 8;
pub const MAX_ACTIVE_NATIVE_BEHAVIORS: usize = 4096;
pub const MESH_TYPE: &str = "engine.mesh_renderer";
pub const COLLIDER_TYPE: &str = "engine.collider";
pub const SCRIPT_TYPE: &str = "engine.script";
pub const NATIVE_TYPE: &str = "engine.native_behavior";
pub const CHARACTER_TYPE: &str = "engine.character_controller";
pub const ANIMATION_TYPE: &str = "engine.animation";
pub const ANIMATOR_TYPE: &str = "engine.animator";
pub const INTERACTABLE_TYPE: &str = "engine.interactable";
pub const CAMERA_TYPE: &str = "engine.camera";
pub const PLAYER_CONTROLLER_TYPE: &str = "engine.player_controller";
pub const AUDIO_SOURCE_TYPE: &str = "engine.audio_source";
pub const LIGHT_TYPE: &str = "engine.light";
pub const SKY_TYPE: &str = "engine.sky";
pub const PARTICLE_EMITTER_TYPE: &str = "engine.particle_emitter";
pub const TERRAIN_TILE_TYPE: &str = "engine.terrain_tile";
pub const WATER_SURFACE_TYPE: &str = "engine.water_surface";
pub const NO_MESH_PATH: &str = "__no_mesh__";

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct ComponentId(String);
impl ComponentId {
	pub fn new(value: impl Into<String>) -> Result<Self, String> {
		let value = value.into();
		if value.is_empty()
			|| value.len() > 128
			|| !value
				.bytes()
				.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
		{
			return Err(
				"Component ID requires 1–128 ASCII letters, digits, underscores or hyphens".into(),
			);
		}
		Ok(Self(value.into_boxed_str().into_string()))
	}
	pub fn generate() -> Self {
		Self(uuid::Uuid::new_v4().to_string())
	}
	pub fn as_str(&self) -> &str {
		&self.0
	}
}
impl<'de> Deserialize<'de> for ComponentId {
	fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
		Self::new(String::deserialize(deserializer)?).map_err(serde::de::Error::custom)
	}
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ComponentData {
	Light {
		settings: LightSettings,
	},
	ParticleEmitter {
		settings: ParticleEmitterSettings,
	},
	Sky {
		settings: SkySettings,
	},
	AudioSource {
		settings: AudioSourceSettings,
	},
	PlayerController {
		settings: PlayerControllerSettings,
	},
	Camera {
		settings: crate::game_camera::CameraSettings,
	},
	CharacterController {
		settings: crate::character_controller::CharacterControllerSettings,
	},
	Animation {
		settings: crate::animation::AnimationSettings,
	},
	Animator {
		settings: crate::animation::AnimatorSettings,
	},
	Interactable {
		settings: InteractableSettings,
	},
	MeshRenderer {
		model_path: String,
		#[serde(default)]
		asset_id: Option<AssetId>,
		#[serde(default)]
		mesh_index: Option<usize>,
		#[serde(default, skip_serializing_if = "Option::is_none")]
		mesh_id: Option<crate::asset_catalog::MeshSubassetId>,
		#[serde(default)]
		material: Option<MaterialOverrideData>,
	},
	TerrainTile {
		settings: TerrainTileSettings,
	},
	WaterSurface {
		settings: WaterSurfaceSettings,
	},
	Collider {
		collider: ColliderData,
	},
	NativeBehavior {
		behavior: NativeBehaviorSpec,
	},
	Script {
		settings: ScriptSettings,
	},
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComponentRecord {
	pub id: ComponentId,
	pub schema_version: u32,
	pub enabled: bool,
	pub data: ComponentData,
}
impl ComponentRecord {
	pub fn type_id(&self) -> &'static str {
		match self.data {
			ComponentData::Sky { .. } => SKY_TYPE,
			ComponentData::Light { .. } => LIGHT_TYPE,
			ComponentData::ParticleEmitter { .. } => PARTICLE_EMITTER_TYPE,
			ComponentData::AudioSource { .. } => AUDIO_SOURCE_TYPE,
			ComponentData::PlayerController { .. } => PLAYER_CONTROLLER_TYPE,
			ComponentData::Camera { .. } => CAMERA_TYPE,
			ComponentData::CharacterController { .. } => CHARACTER_TYPE,
			ComponentData::Animation { .. } => ANIMATION_TYPE,
			ComponentData::Animator { .. } => ANIMATOR_TYPE,
			ComponentData::Interactable { .. } => INTERACTABLE_TYPE,
			ComponentData::MeshRenderer { .. } => MESH_TYPE,
			ComponentData::TerrainTile { .. } => TERRAIN_TILE_TYPE,
			ComponentData::WaterSurface { .. } => WATER_SURFACE_TYPE,
			ComponentData::Collider { .. } => COLLIDER_TYPE,
			ComponentData::NativeBehavior { .. } => NATIVE_TYPE,
			ComponentData::Script { .. } => SCRIPT_TYPE,
		}
	}
	pub fn validate(&self) -> Result<(), String> {
		ComponentId::new(self.id.as_str())?;
		if self.schema_version != 1 {
			return Err("Unsupported component schema version".into());
		}
		match &self.data {
			ComponentData::Sky { settings } => settings.validate(),
			ComponentData::Light { settings } => settings.validate(),
			ComponentData::ParticleEmitter { settings } => settings.validate(),
			ComponentData::AudioSource { settings } => settings.validate(),
			ComponentData::PlayerController { settings } if settings.local && !self.enabled => {
				Err("A disabled Player Controller cannot own local input".into())
			}
			ComponentData::PlayerController { .. } => Ok(()),
			ComponentData::Camera { settings } => settings.validate(),
			ComponentData::CharacterController { settings } => settings.validate(),
			ComponentData::Animation { settings } => settings.validate(),
			ComponentData::Animator { settings } => settings.validate(),
			ComponentData::Interactable { settings } => settings.validate(),
			ComponentData::MeshRenderer {
				model_path,
				asset_id,
				mesh_index,
				mesh_id,
				material,
			} => {
				validate_model_path(model_path)?;
				if model_path == NO_MESH_PATH || mesh_index.is_some_and(|index| index > 1_000_000) {
					return Err("Invalid mesh component asset or mesh index".into());
				}
				if mesh_id.is_some() && asset_id.is_none() {
					return Err("A stable mesh reference requires its model asset ID".into());
				}
				material
					.as_ref()
					.map_or(Ok(()), MaterialOverrideData::validate)
			}
			ComponentData::Collider { collider } => collider.validate(),
			ComponentData::TerrainTile { settings } => settings.validate(),
			ComponentData::WaterSurface { .. } => Ok(()),
			ComponentData::NativeBehavior { behavior } => behavior.validate(),
			ComponentData::Script { settings } => settings.validate(),
		}
	}
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComponentTypeDescriptor {
	pub type_id: String,
	pub kind: String,
	pub label: String,
	pub description: String,
	pub max_per_object: usize,
}
pub fn descriptors() -> Vec<ComponentTypeDescriptor> {
	[
		(
			PARTICLE_EMITTER_TYPE,
			"particle_emitter",
			"Particle Emitter",
			"Emits visual particles during Play.",
			1,
		),
		(
			LIGHT_TYPE,
			"light",
			"Light",
			"Directional or point lighting from this object's transform.",
			1,
		),
		(
			SKY_TYPE,
			"sky",
			"Sky",
			"Gradient background for the Scene and Game views.",
			1,
		),
		(
			AUDIO_SOURCE_TYPE,
			"audio_source",
			"Audio Source",
			"Clip, gain, playback and audio bus for this object.",
			1,
		),
		(
			PLAYER_CONTROLLER_TYPE,
			"player_controller",
			"Player Controller",
			"Routes local input to a scene-root Character Controller.",
			1,
		),
		(
			CAMERA_TYPE,
			"camera",
			"Camera",
			"Game camera lens and Fixed, Follow, Orbit, or First Person rig.",
			1,
		),
		(
			CHARACTER_TYPE,
			"character_controller",
			"Character Controller",
			"Grounded motion for an upright scene-root box body.",
			1,
		),
		(
			ANIMATION_TYPE,
			"animation",
			"Animation",
			"Deterministic native animation playback.",
			1,
		),
		(
			ANIMATOR_TYPE,
			"animator",
			"Animator",
			"Reusable state graph with a rig or visual binding.",
			1,
		),
		(
			INTERACTABLE_TYPE,
			"interactable",
			"Interactable",
			"Game action and reach for a deliberate interaction.",
			1,
		),
		(
			MESH_TYPE,
			"mesh_renderer",
			"Mesh Renderer",
			"Shared model, material and visible state.",
			1,
		),
		(
			COLLIDER_TYPE,
			"collider",
			"Collider",
			"Authored shape, sensor/filter data and enabled state.",
			1,
		),
		(
			TERRAIN_TILE_TYPE,
			"terrain_tile",
			"Terrain Tile",
			"Terrain revision, collision layers, and walkable slope settings.",
			1,
		),
		(
			WATER_SURFACE_TYPE,
			"water_surface",
			"Water Surface",
			"Water geometry, color, and flow from an authored recipe.",
			1,
		),
		(
			NATIVE_TYPE,
			"native_behavior",
			"Native Behavior",
			"Independent native gameplay state for this attachment.",
			MAX_NATIVE_BEHAVIORS_PER_OBJECT,
		),
		(
			SCRIPT_TYPE,
			"script",
			"Script",
			"Project script, saved settings, and object references.",
			MAX_SCRIPTS_PER_OBJECT,
		),
	]
	.into_iter()
	.map(
		|(type_id, kind, label, description, max_per_object)| ComponentTypeDescriptor {
			type_id: type_id.into(),
			kind: kind.into(),
			label: label.into(),
			description: description.into(),
			max_per_object,
		},
	)
	.collect()
}

/// Stable semantic addresses for flat linked-prefab overrides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PropertyId {
	CharacterController,
	Animation,
	Name,
	TransformPosition,
	TransformRotation,
	TransformScale,
	MeshModelPath,
	MeshAssetId,
	MeshIndex,
	MeshMaterial,
	Collider,
	ComponentEnabled,
	NativeBehavior,
}

/// Singleton metadata is stored only when it differs from deterministic legacy IDs.
pub fn singleton_ids(records: &[ComponentRecord]) -> BTreeMap<String, ComponentId> {
	records
		.iter()
		.filter(|record| matches!(record.type_id(), MESH_TYPE | COLLIDER_TYPE))
		.filter(|record| {
			record.id.as_str()
				!= if record.type_id() == MESH_TYPE {
					"mesh"
				} else {
					"collider"
				}
		})
		.map(|record| (record.type_id().into(), record.id.clone()))
		.collect()
}
