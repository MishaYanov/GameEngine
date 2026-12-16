//! Canonical component-based disk format and the separate flat editor projection.
use crate::{
	EntityKey,
	components::{ComponentRecord, NO_MESH_PATH},
	npc_navigation::SceneNavigation,
	scene_data::{
		CURRENT_SCHEMA_VERSION, CameraData, EntityData, LightData, MAX_SCENE_BYTES,
		MaterialOverrideData, ParsedScene, SceneData, SceneEnvironment, SceneOrganization,
		TransformData,
	},
};
use serde::{
	Deserialize, Deserializer, Serialize, Serializer,
	ser::{SerializeMap, SerializeSeq},
};
use std::collections::{BTreeMap, HashSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectionScene {
	schema_version: u32,
	bindings: BTreeMap<String, EntityKey>,
	entities: Vec<EntityData>,
	camera: CameraData,
	#[serde(default)]
	default_game_camera: Option<EntityKey>,
	#[serde(default)]
	lights: Vec<LightData>,
	#[serde(default)]
	organization: SceneOrganization,
	#[serde(default)]
	environment: SceneEnvironment,
	#[serde(default)]
	navigation: Option<SceneNavigation>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredScene {
	schema_version: u32,
	bindings: BTreeMap<String, EntityKey>,
	entities: Vec<StoredEntity>,
	#[serde(default)]
	camera: Option<CameraData>,
	#[serde(default)]
	default_game_camera: Option<EntityKey>,
	#[serde(default)]
	lights: Vec<LightData>,
	#[serde(default)]
	organization: SceneOrganization,
	#[serde(default)]
	environment: SceneEnvironment,
	#[serde(default)]
	navigation: Option<SceneNavigation>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredEntity {
	key: EntityKey,
	name: String,
	transform: TransformData,
	#[serde(default = "super::scene_data::default_renderable")]
	active: bool,
	#[serde(default)]
	parent: Option<EntityKey>,
	components: Vec<ComponentRecord>,
	#[serde(default)]
	terrain_tint: Option<[f32; 3]>,
	#[serde(default)]
	linked_prefab: Option<crate::linked_prefab::LinkedPrefabInstance>,
	#[serde(default)]
	foliage_instance: Option<crate::scene_data::FoliageInstance>,
	#[serde(default)]
	biome_provenance: Option<Box<crate::biome::BiomeProvenance>>,
}
impl StoredScene {
	fn into_scene(self) -> Result<SceneData, String> {
		if self.schema_version != CURRENT_SCHEMA_VERSION {
			return Err(format!(
				"Unsupported schema version: {}",
				self.schema_version
			));
		}
		let camera = match (self.default_game_camera.as_ref(), self.camera) {
			(Some(_), None) => CameraData::default(),
			(None, Some(camera)) => camera,
			(Some(_), Some(_)) => return Err("Canonical scene cannot contain both a Game Camera assignment and a fallback camera".into()),
			(None, None) => return Err("Scene requires a Game Camera assignment or a fallback camera".into()),
		};
		Ok(SceneData {
			schema_version: self.schema_version,
			bindings: self.bindings,
			entities: self
				.entities
				.into_iter()
				.map(StoredEntity::into_entity)
				.collect::<Result<_, _>>()?,
			camera,
			default_game_camera: self.default_game_camera,
			lights: self.lights,
			organization: self.organization,
			environment: self.environment,
			navigation: self.navigation,
		})
	}
}

impl StoredEntity {
	fn into_entity(self) -> Result<EntityData, String> {
		if self.components.len() > crate::components::MAX_COMPONENTS_PER_OBJECT {
			return Err("Object component count exceeds its limit".into());
		}
		let mut entity = EntityData::new(self.key, self.name, NO_MESH_PATH)
			.with_transform(self.transform)
			.with_parent(self.parent)
			.with_renderable(false);
		let ids = crate::components::singleton_ids(&self.components);
		for component in self.components {
			entity.put_component(component, false)?;
		}
		if let Some([red, green, blue]) = self.terrain_tint {
			if entity.terrain_tile.is_none() {
				return Err("Surface tint requires a Terrain Tile".into());
			}
			entity.material = Some(MaterialOverrideData {
				base_color_factor: [red, green, blue, 1.0],
				binding: None,
				saturation: None,
				source_graph: None,
				pbr: None,
			});
		}
		entity.active = self.active;
		entity.component_ids = ids;
		entity.linked_prefab = self.linked_prefab;
		entity.foliage_instance = self.foliage_instance;
		entity.biome_provenance = self.biome_provenance;
		Ok(entity)
	}
}
impl<'de> Deserialize<'de> for SceneData {
	fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
		let value = serde_json::Value::deserialize(deserializer)?;
		decode_scene(value).map_err(serde::de::Error::custom)
	}
}

impl Serialize for SceneData {
	fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
		if self.schema_version != CURRENT_SCHEMA_VERSION {
			return Err(serde::ser::Error::custom(
				"Unsupported scene schema version",
			));
		}
		let mut map = serializer.serialize_map(None)?;
		map.serialize_entry("schema_version", &self.schema_version)?;
		map.serialize_entry("bindings", &self.bindings)?;
		map.serialize_entry("entities", &self.entities)?;
		let camera = self
			.authored_game_camera()
			.map_err(serde::ser::Error::custom)?;
		map.serialize_entry("camera", &camera)?;
		if let Some(default) = &self.default_game_camera {
			map.serialize_entry("default_game_camera", default)?;
		}
		let lights = self.projected_lights().map_err(serde::ser::Error::custom)?;
		map.serialize_entry("lights", &lights)?;
		if !self.organization.is_empty() {
			map.serialize_entry("organization", &self.organization)?;
		}
		if !self.environment.is_empty() {
			map.serialize_entry("environment", &self.environment)?;
		}
		if let Some(navigation) = &self.navigation {
			map.serialize_entry("navigation", navigation)?;
		}
		map.end()
	}
}

fn decode_scene(value: serde_json::Value) -> Result<SceneData, String> {
	let version = value
		.get("schema_version")
		.and_then(serde_json::Value::as_u64)
		.ok_or("Scene requires an integer schema_version")?;
	if version != u64::from(CURRENT_SCHEMA_VERSION) {
		return Err(format!("Unsupported schema version: {version}"));
	}

	// The editor projects a camera even for a scene with an assigned Camera object.
	let canonical = value.get("camera").is_none()
		|| value
			.get("entities")
			.and_then(|value| value.as_array())
			.is_some_and(|entities| {
				entities
					.iter()
					.any(|entity| entity.get("components").is_some())
			});
	let mut scene = if canonical {
		let stored: StoredScene =
			serde_json::from_value(value).map_err(|error| error.to_string())?;
		stored.into_scene()?
	} else {
		let mut projection: ProjectionScene =
			serde_json::from_value(value).map_err(|error| error.to_string())?;
		// The editor projection includes object lights in both the entity and the compatibility list.
		let typed_keys = projection
			.entities
			.iter()
			.filter(|entity| entity.light.is_some())
			.map(|entity| &entity.key)
			.collect::<HashSet<_>>();
		projection
			.lights
			.retain(|light| !typed_keys.contains(&light.key));
		SceneData {
			schema_version: projection.schema_version,
			bindings: projection.bindings,
			entities: projection.entities,
			camera: projection.camera,
			default_game_camera: projection.default_game_camera,
			lights: projection.lights,
			organization: projection.organization,
			environment: projection.environment,
			navigation: projection.navigation,
		}
	};
	scene.refresh_game_camera_projection()?;
	Ok(scene)
}

struct StoredEntityRef<'a>(&'a EntityData);
impl Serialize for StoredEntityRef<'_> {
	fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
		let entity = self.0;
		let mut map = serializer.serialize_map(None)?;
		map.serialize_entry("key", &entity.key)?;
		map.serialize_entry("name", &entity.name)?;
		map.serialize_entry("transform", &entity.transform)?;
		if !entity.active {
			map.serialize_entry("active", &entity.active)?;
		}
		if let Some(parent) = &entity.parent {
			map.serialize_entry("parent", parent)?;
		}
		if let Some(link) = &entity.linked_prefab {
			map.serialize_entry("linked_prefab", link)?;
		}
		if let Some(marker) = &entity.foliage_instance {
			map.serialize_entry("foliage_instance", marker)?;
		}
		if let Some(provenance) = &entity.biome_provenance {
			map.serialize_entry("biome_provenance", provenance)?;
		}
		if entity.terrain_tile.is_some()
			&& let Some(material) = &entity.material
		{
			map.serialize_entry("terrain_tint", &material.base_color_factor[..3])?;
		}
		map.serialize_entry("components", &entity.component_records())?;
		map.end()
	}
}
struct StoredEntities<'a>(&'a [EntityData]);
impl Serialize for StoredEntities<'_> {
	fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
		let mut sequence = serializer.serialize_seq(Some(self.0.len()))?;
		for entity in self.0 {
			sequence.serialize_element(&StoredEntityRef(entity))?;
		}
		sequence.end()
	}
}
pub(crate) struct StoredSceneRef<'a>(pub &'a SceneData);
impl Serialize for StoredSceneRef<'_> {
	fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
		let scene = self.0;
		let mut map = serializer.serialize_map(Some(
			5 + usize::from(!scene.organization.is_empty())
				+ usize::from(!scene.environment.is_empty())
				+ usize::from(scene.navigation.is_some()),
		))?;
		map.serialize_entry("schema_version", &CURRENT_SCHEMA_VERSION)?;
		map.serialize_entry("bindings", &scene.bindings)?;
		map.serialize_entry("entities", &StoredEntities(&scene.entities))?;
		if let Some(default) = &scene.default_game_camera {
			map.serialize_entry("default_game_camera", default)?;
		} else {
			map.serialize_entry("camera", &scene.camera)?;
		}
		map.serialize_entry("lights", &scene.lights)?;
		if !scene.organization.is_empty() {
			map.serialize_entry("organization", &scene.organization)?;
		}
		if !scene.environment.is_empty() {
			map.serialize_entry("environment", &scene.environment)?;
		}
		if let Some(navigation) = &scene.navigation {
			map.serialize_entry("navigation", navigation)?;
		}
		map.end()
	}
}
/// Prefab writers can use the same canonical entity codec without a second
/// component representation. Flat bridge DTOs continue using EntityData serde.
pub fn serialize_entities<S: Serializer>(
	entities: &[EntityData],
	serializer: S,
) -> Result<S::Ok, S::Error> {
	StoredEntities(entities).serialize(serializer)
}
pub fn deserialize_entities<'de, D: Deserializer<'de>>(
	deserializer: D,
) -> Result<Vec<EntityData>, D::Error> {
	Vec::<StoredEntity>::deserialize(deserializer)?
		.into_iter()
		.map(|entity| entity.into_entity().map_err(serde::de::Error::custom))
		.collect()
}

pub fn parse_json(source: &str) -> Result<ParsedScene, String> {
	if source.len() > MAX_SCENE_BYTES {
		return Err("Scene JSON exceeds the 32 MiB size limit".into());
	}
	// The flat editor projection is an IPC representation only.
	let stored: StoredScene =
		serde_json::from_str(source).map_err(|error| format!("Invalid scene JSON: {error}"))?;
	let mut data = stored.into_scene()?;
	data.refresh_game_camera_projection()?;
	data.validate()?;
	Ok(ParsedScene {
		source_schema_version: data.schema_version,
		data,
	})
}

impl SceneData {
	pub fn from_json(source: &str) -> Result<Self, String> {
		parse_json(source).map(|parsed| parsed.data)
	}

	pub fn to_json(&self) -> Result<String, String> {
		let writer = self.write_json(Vec::new())?;
		String::from_utf8(writer.output).map_err(|error| format!("Failed to encode scene: {error}"))
	}

	/// Exact pretty-JSON length, with the same validation and size limit as `to_json`.
	pub fn serialized_size(&self) -> Result<usize, String> {
		Ok(self.write_json(std::io::sink())?.bytes)
	}

	fn write_json<W: std::io::Write>(&self, output: W) -> Result<SceneJsonWriter<W>, String> {
		self.validate_scene_contents()?;
		let mut writer = SceneJsonWriter::new(output);
		// Pretty JSON bounds the compact encoding too. Only run the compact
		// check on failure to preserve the original validation diagnostic.
		if let Err(error) = serde_json::to_writer_pretty(&mut writer, &StoredSceneRef(self)) {
			validate_authored_size(self)?;
			return Err(format!("Failed to serialize scene: {error}"));
		}
		Ok(writer)
	}
}

pub(crate) fn validate_authored_size(scene: &SceneData) -> Result<(), String> {
	let mut count = SceneJsonWriter::new(std::io::sink());
	serde_json::to_writer(&mut count, &crate::scene_format::StoredSceneRef(scene))
		.map_err(|error| format!("Scene authored byte validation failed: {error}"))?;
	Ok(())
}

// Stop serialization at the same limit accepted by the loader, instead of
// constructing a potentially huge String and rejecting it after allocation.
struct SceneJsonWriter<W> {
	output: W,
	bytes: usize,
}
impl<W> SceneJsonWriter<W> {
	fn new(output: W) -> Self {
		Self { output, bytes: 0 }
	}
}
impl<W: std::io::Write> std::io::Write for SceneJsonWriter<W> {
	fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
		// Atomic scene saves append one conventional trailing newline.
		if bytes.len() > (MAX_SCENE_BYTES - 1).saturating_sub(self.bytes) {
			return Err(std::io::Error::other(
				"Scene JSON exceeds the 32 MiB size limit",
			));
		}
		let written = self.output.write(bytes)?;
		self.bytes += written;
		Ok(written)
	}
	fn flush(&mut self) -> std::io::Result<()> {
		self.output.flush()
	}
}

#[cfg(test)]
#[path = "../tests/unit/scene_format/serialization_tests.rs"]
mod serialization_tests;
