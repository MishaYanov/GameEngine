//! Versioned effects of visiting cells, independent of runtime ownership.

use crate::{
	EntityKey,
	project::WorldRegion,
	scene_catalog::SceneId,
	scene_data::{EntityData, TransformData},
};
use serde::{Deserialize, Deserializer, Serialize, de};
use std::{
	collections::{BTreeMap, HashSet},
	io::{self, Write},
	marker::PhantomData,
};

use super::loop_phase::LoopPhase;

const MAX_CHANGED_OBJECTS: usize = 4_096;
const MAX_REGION_SAVE_BYTES: usize = 1024 * 1024;
const STATIC_REGION_SAVE_VERSION: u32 = 1;
const ANIMATED_REGION_SAVE_VERSION: u32 = 2;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldRegionState {
	pub(super) version: u32,
	pub(super) world: SceneId,
	pub(super) regions: Vec<RegionDelta>,
}

impl WorldRegionState {
	pub(crate) fn is_empty(&self) -> bool {
		self.regions.is_empty()
	}

	pub fn from_json(source: &str) -> Result<Self, String> {
		if source.len() > MAX_REGION_SAVE_BYTES {
			return Err("Region state exceeds its byte limit".into());
		}
		let state: Self = serde_json::from_str(source).map_err(|error| error.to_string())?;
		state.check_budget()?;
		Ok(state)
	}

	pub fn to_json(&self) -> Result<String, String> {
		self.check_budget()?;
		let json = serde_json::to_string(self).map_err(|error| error.to_string())?;
		if json.len() > MAX_REGION_SAVE_BYTES {
			return Err("Region state exceeds its byte limit".into());
		}
		Ok(json)
	}

	pub(super) fn check_budget(&self) -> Result<(), String> {
		if !matches!(
			self.version,
			STATIC_REGION_SAVE_VERSION | ANIMATED_REGION_SAVE_VERSION
		) {
			return Err("Unsupported region state version".into());
		}
		if self.regions.len() > 256 {
			return Err("Region state exceeds its region limit".into());
		}
		let mut count = 0;
		let mut ids = HashSet::new();
		for delta in &self.regions {
			if !ids.insert(&delta.scene) {
				return Err("Region state contains a duplicate region".into());
			}
			count += delta.changed_object_count();
			if count > MAX_CHANGED_OBJECTS {
				return Err("Region state exceeds its changed object limit".into());
			}
			for (key, value) in &delta.objects {
				WorldRegion::validate_entity_key(key)?;
				if !value.transform.matrix().is_finite() {
					return Err("Region state transform must be finite".into());
				}
			}
			if self.version == STATIC_REGION_SAVE_VERSION && !delta.loop_phases.is_empty() {
				return Err("Region animation phases require version 2 state".into());
			}
			for (key, phase) in &delta.loop_phases {
				WorldRegion::validate_entity_key(key)?;
				phase.validate()?;
			}
		}
		Ok(())
	}
}

#[derive(Serialize)]
pub(super) struct RegionStateView<'a> {
	version: u32,
	world: &'a SceneId,
	regions: Vec<&'a RegionDelta>,
}

impl<'a> RegionStateView<'a> {
	pub(super) fn new(world: &'a SceneId, regions: impl Iterator<Item = &'a RegionDelta>) -> Self {
		let regions: Vec<_> = regions.filter(|delta| !delta.is_empty()).collect();
		Self {
			version: region_save_version(regions.iter().copied()),
			world,
			regions,
		}
	}

	pub(super) fn check_serialized_budget(&self) -> Result<(), String> {
		if self.regions.is_empty() {
			return Ok(());
		}
		if self
			.regions
			.iter()
			.map(|delta| delta.changed_object_count())
			.sum::<usize>()
			> MAX_CHANGED_OBJECTS
		{
			return Err("Region state exceeds its changed object limit".into());
		}
		serde_json::to_writer(RegionByteBudget(MAX_REGION_SAVE_BYTES), self)
			.map_err(|error| error.to_string())
	}
}

struct RegionByteBudget(usize);

impl Write for RegionByteBudget {
	fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
		self.0 = self
			.0
			.checked_sub(bytes.len())
			.ok_or_else(|| io::Error::other("Region state exceeds its byte limit"))?;
		Ok(bytes.len())
	}

	fn flush(&mut self) -> io::Result<()> {
		Ok(())
	}
}

pub(super) fn region_save_version<'a>(mut deltas: impl Iterator<Item = &'a RegionDelta>) -> u32 {
	if deltas.any(|delta| !delta.loop_phases.is_empty()) {
		ANIMATED_REGION_SAVE_VERSION
	} else {
		STATIC_REGION_SAVE_VERSION
	}
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RegionDelta {
	pub(super) scene: SceneId,
	#[serde(deserialize_with = "unique_region_keys")]
	pub(super) objects: BTreeMap<EntityKey, RegionObjectState>,
	#[serde(
		default,
		skip_serializing_if = "BTreeMap::is_empty",
		deserialize_with = "unique_region_keys"
	)]
	pub(super) loop_phases: BTreeMap<EntityKey, LoopPhase>,
}

impl RegionDelta {
	pub(super) fn is_empty(&self) -> bool {
		self.objects.is_empty() && self.loop_phases.is_empty()
	}

	fn changed_object_count(&self) -> usize {
		self.objects.len()
			+ self
				.loop_phases
				.keys()
				.filter(|key| !self.objects.contains_key(*key))
				.count()
	}
}

fn unique_region_keys<'de, D, Value>(
	deserializer: D,
) -> Result<BTreeMap<EntityKey, Value>, D::Error>
where
	D: Deserializer<'de>,
	Value: Deserialize<'de>,
{
	struct UniqueKeys<Value>(PhantomData<Value>);
	impl<'de, Value: Deserialize<'de>> de::Visitor<'de> for UniqueKeys<Value> {
		type Value = BTreeMap<EntityKey, Value>;

		fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
			formatter.write_str("a bounded map of unique region entity keys")
		}

		fn visit_map<M: de::MapAccess<'de>>(self, mut entries: M) -> Result<Self::Value, M::Error> {
			let mut map = BTreeMap::new();
			while let Some((key, value)) = entries.next_entry()? {
				if map.len() == MAX_CHANGED_OBJECTS {
					return Err(de::Error::custom(
						"Region state exceeds its changed object limit",
					));
				}
				if map.insert(key, value).is_some() {
					return Err(de::Error::custom("Region state repeats an entity key"));
				}
			}
			Ok(map)
		}
	}
	deserializer.deserialize_map(UniqueKeys(PhantomData))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RegionObjectState {
	transform: TransformData,
	renderable: bool,
	collision_enabled: bool,
}

impl RegionObjectState {
	pub(super) fn from_entity(entity: &EntityData) -> Self {
		Self {
			transform: entity.transform.clone(),
			renderable: entity.renderable,
			collision_enabled: entity.collision_enabled,
		}
	}

	pub(super) fn apply(&self, entity: &mut EntityData) {
		entity.transform = self.transform.clone();
		entity.renderable = entity.active && self.renderable;
		entity.collision_enabled = entity.active && self.collision_enabled;
	}
}
