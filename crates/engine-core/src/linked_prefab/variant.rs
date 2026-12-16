//! Reusable, identity-addressed overrides of a base Prop asset.

mod recovery;
mod structure;

use super::{
	LinkedPrefabOverrideTarget, LinkedPrefabValue, PrefabData, PropAddress, apply_value,
	overrides::supports_source_override,
};
use crate::asset_catalog::AssetId;
pub use recovery::{
	VariantApplyError, VariantRecovery, VariantRecoveryDestination, VariantRecoveryTarget,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
pub use structure::{PrefabVariantComponentOverride, PrefabVariantStructure};

const MAX_OVERRIDES: usize = 4096;

// Keep at most six names, regardless of the number of fields or nested records.
// Present nulls and duplicate keys must still reach the typed document reader.
#[derive(Deserialize, Eq, Hash, PartialEq)]
#[serde(field_identifier, rename_all = "snake_case")]
enum DocumentField {
	Entities,
	BaseAssetId,
	SchemaVersion,
	Camera,
	Bindings,
	#[serde(other)]
	Other,
}

type DocumentFields = HashMap<DocumentField, serde::de::IgnoredAny>;

pub enum PrefabDocument {
	Prefab(PrefabData),
	Variant(PrefabVariant),
}

impl PrefabDocument {
	/// Recognize loose assets during discovery. Validate every candidate with `from_json`.
	pub fn is_candidate_json(source: &str) -> bool {
		use DocumentField::*;
		source.len() <= PrefabData::MAX_JSON_BYTES
			&& serde_json::from_str::<DocumentFields>(source).is_ok_and(|fields| {
				fields.contains_key(&BaseAssetId)
					|| (fields.contains_key(&SchemaVersion)
						&& fields.contains_key(&Entities)
						&& !fields.contains_key(&Camera)
						&& !fields.contains_key(&Bindings))
			})
	}

	pub fn from_json(source: &str) -> Result<Self, String> {
		check_size(source)?;
		let fields: DocumentFields = serde_json::from_str(source)
			.map_err(|error| format!("Invalid prefab JSON: {error}"))?;
		match (
			fields.contains_key(&DocumentField::Entities),
			fields.contains_key(&DocumentField::BaseAssetId),
		) {
			(true, false) => PrefabData::from_json(source).map(Self::Prefab),
			(false, true) => PrefabVariant::from_json(source).map(Self::Variant),
			_ => Err("A prefab must contain exactly one of entities or base_asset_id".into()),
		}
	}

	pub fn to_json(&self) -> Result<String, String> {
		match self {
			Self::Prefab(prefab) => prefab.to_json(),
			Self::Variant(variant) => variant.to_json(),
		}
	}
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrefabVariant {
	schema_version: u32,
	pub base_asset_id: AssetId,
	pub overrides: Vec<PrefabVariantOverride>,
	#[serde(default, skip_serializing_if = "PrefabVariantStructure::is_empty")]
	pub structure: PrefabVariantStructure,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrefabVariantOverride {
	pub target: LinkedPrefabOverrideTarget,
	pub value: LinkedPrefabValue,
}

impl PrefabVariant {
	pub const SCHEMA_VERSION: u32 = PrefabData::SCHEMA_VERSION;

	pub fn new(base_asset_id: AssetId) -> Self {
		Self {
			schema_version: Self::SCHEMA_VERSION,
			base_asset_id,
			overrides: Vec::new(),
			structure: PrefabVariantStructure::default(),
		}
	}

	pub fn from_json(source: &str) -> Result<Self, String> {
		check_size(source)?;
		let variant: Self = serde_json::from_str(source)
			.map_err(|error| format!("Invalid prefab variant JSON: {error}"))?;
		variant.validate()?;
		Ok(variant)
	}

	pub fn to_json(&self) -> Result<String, String> {
		self.validate()?;
		let mut canonical = self.clone();
		canonical
			.overrides
			.sort_by(|left, right| left.target.cmp(&right.target));
		canonical.structure.sort();
		let json = serde_json::to_string_pretty(&canonical).map_err(|error| error.to_string())?;
		check_size(&json)?;
		Ok(json)
	}

	pub fn set_override(
		&mut self,
		target: LinkedPrefabOverrideTarget,
		value: LinkedPrefabValue,
	) -> Result<(), String> {
		validate_override(&target, &value)?;
		if let Some(existing) = self
			.overrides
			.iter_mut()
			.find(|existing| existing.target == target)
		{
			existing.value = value;
		} else {
			if self.overrides.len() >= MAX_OVERRIDES {
				return Err("A prefab variant supports up to 4096 overrides".into());
			}
			self.overrides.push(PrefabVariantOverride { target, value });
		}
		Ok(())
	}

	pub fn revert_override(&mut self, target: &LinkedPrefabOverrideTarget) -> bool {
		let before = self.overrides.len();
		self.overrides.retain(|entry| &entry.target != target);
		self.overrides.len() != before
	}

	pub fn apply(&self, base: &PrefabData) -> Result<PrefabData, String> {
		self.apply_with_diagnostics(base)
			.map_err(VariantApplyError::into_message)
	}

	pub fn apply_with_diagnostics(
		&self,
		base: &PrefabData,
	) -> Result<PrefabData, VariantApplyError> {
		self.validate()?;
		let mut resolved = base.clone();
		let hidden = self.structure.apply_entities(&mut resolved.entities)?;
		let by_key: HashMap<_, _> = resolved
			.entities
			.iter()
			.enumerate()
			.map(|(index, entity)| (entity.key.clone(), index))
			.collect();
		for entry in &self.overrides {
			let key = &entry.target.source_entity;
			if hidden.contains(key) {
				continue;
			}
			let conflict = |message| {
				VariantApplyError::conflict(
					VariantRecoveryTarget::Property {
						target: entry.target.clone(),
					},
					message,
					true,
				)
			};
			let index = *by_key.get(key).ok_or_else(|| {
				conflict(format!(
					"Prefab variant override target {} is no longer inherited",
					key.as_str(),
				))
			})?;
			apply_value(
				&mut resolved.entities[index],
				&entry.target.property,
				entry.value.clone(),
			)
			.map_err(conflict)?;
		}
		self.structure
			.apply_components(base, &mut resolved.entities, &by_key, &hidden)?;
		resolved.validate()?;
		Ok(resolved)
	}

	fn validate(&self) -> Result<(), String> {
		if self.schema_version != Self::SCHEMA_VERSION {
			return Err(format!(
				"Unsupported prefab variant schema version: {}",
				self.schema_version
			));
		}
		if self.overrides.len() > MAX_OVERRIDES {
			return Err("A prefab variant supports up to 4096 overrides".into());
		}
		let mut targets = BTreeSet::new();
		for entry in &self.overrides {
			validate_override(&entry.target, &entry.value)?;
			if !targets.insert(&entry.target) {
				return Err("Prefab variant contains duplicate property overrides".into());
			}
		}
		self.structure.validate()
	}
}

fn check_size(source: &str) -> Result<(), String> {
	if source.len() > PrefabData::MAX_JSON_BYTES {
		return Err("Prefab JSON exceeds the 16 MiB size limit".into());
	}
	Ok(())
}

fn validate_override(
	target: &LinkedPrefabOverrideTarget,
	value: &LinkedPrefabValue,
) -> Result<(), String> {
	use super::LinkedPrefabProperty::*;
	let address = PropAddress::Object {
		placement_path: Vec::new(),
		source_entity: target.source_entity.clone(),
	};
	if !supports_source_override(&address, &target.property) {
		return Err("This inherited property cannot be overridden in a prefab variant".into());
	}
	let matches = match (&target.property, value) {
		(Name, LinkedPrefabValue::Name(_)) => true,
		(
			TransformPosition | TransformRotation | TransformScale,
			LinkedPrefabValue::Vector(vector),
		) => vector.iter().all(|part| part.is_finite()),
		(
			MeshRenderer | Collider | CharacterController | Animation | ParticleEmitter | Light,
			LinkedPrefabValue::Component(_),
		) => true,
		_ => false,
	};
	if !matches {
		return Err("Prefab variant property/value types differ".into());
	}
	Ok(())
}
