//! Recover a single addressed edit without flattening or rewriting its base.

use super::{
	LinkedPrefabOverrideTarget, LinkedPrefabValue, PrefabData, PrefabVariant, apply_value,
};
use crate::{
	EntityKey,
	components::{ComponentId, ComponentRecord},
	linked_prefab,
	scene_data::EntityData,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum VariantRecoveryTarget {
	Property {
		target: LinkedPrefabOverrideTarget,
	},
	Component {
		source_entity: EntityKey,
		component_id: ComponentId,
	},
	AddedChild {
		source_entity: EntityKey,
	},
	RemovedChild {
		source_entity: EntityKey,
	},
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VariantRecoveryDestination {
	pub source_entity: EntityKey,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub component_id: Option<ComponentId>,
}

#[derive(Debug, Serialize)]
pub struct VariantRecoveryChoice {
	pub label: String,
	pub destination: VariantRecoveryDestination,
}

#[derive(Debug, Serialize)]
pub struct VariantRecovery {
	pub target: VariantRecoveryTarget,
	pub reason: String,
	pub choices: Vec<VariantRecoveryChoice>,
}

#[derive(Debug)]
pub enum VariantApplyError {
	Conflict {
		target: VariantRecoveryTarget,
		reason: String,
		reassignable: bool,
	},
	Invalid(String),
}

impl From<String> for VariantApplyError {
	fn from(error: String) -> Self {
		Self::Invalid(error)
	}
}

impl VariantApplyError {
	pub(super) fn conflict(
		target: VariantRecoveryTarget,
		reason: String,
		reassignable: bool,
	) -> Self {
		Self::Conflict {
			target,
			reason,
			reassignable,
		}
	}
	pub fn into_message(self) -> String {
		match self {
			Self::Conflict { reason, .. } | Self::Invalid(reason) => reason,
		}
	}
}

impl PrefabVariant {
	/// A conflicted draft can show its inherited hierarchy to choose a repair.
	/// The fallback is for the authoring DTO only; `apply` remains strict.
	pub fn review_recovery(
		&self,
		base: &PrefabData,
	) -> Result<(PrefabData, Option<VariantRecovery>), String> {
		match self.apply_with_diagnostics(base) {
			Ok(prefab) => Ok((prefab, None)),
			Err(VariantApplyError::Conflict {
				target,
				reason,
				reassignable,
			}) => {
				let choices = if reassignable {
					self.recovery_choices(base, &target)
				} else {
					Vec::new()
				};
				Ok((
					base.clone(),
					Some(VariantRecovery {
						target,
						reason,
						choices,
					}),
				))
			}
			Err(error) => Err(error.into_message()),
		}
	}

	pub fn resolve_conflict(
		&mut self,
		base: &PrefabData,
		target: &VariantRecoveryTarget,
		replacement: Option<&VariantRecoveryDestination>,
	) -> Result<(), String> {
		let (_, review) = self.review_recovery(base)?;
		let review = review
			.filter(|review| &review.target == target)
			.ok_or("The reviewed variant conflict changed; review it again")?;
		if let Some(destination) = replacement
			&& !review
				.choices
				.iter()
				.any(|choice| &choice.destination == destination)
		{
			return Err("Choose a compatible replacement without an existing override".into());
		}

		let mut next = self.clone();
		let updated = next.repair_edit(base, target, replacement)?;
		match next.apply_with_diagnostics(base) {
			Ok(_) => (),
			Err(VariantApplyError::Conflict {
				target: remaining, ..
			}) if &remaining != target && Some(&remaining) != updated.as_ref() => (),
			Err(error) => return Err(error.into_message()),
		}
		*self = next;
		Ok(())
	}

	fn repair_edit(
		&mut self,
		base: &PrefabData,
		target: &VariantRecoveryTarget,
		replacement: Option<&VariantRecoveryDestination>,
	) -> Result<Option<VariantRecoveryTarget>, String> {
		use VariantRecoveryTarget::*;
		match target {
			Property { target } => {
				let index = self
					.overrides
					.iter()
					.position(|entry| &entry.target == target)
					.ok_or("Property override no longer exists")?;
				let Some(destination) = replacement else {
					self.overrides.remove(index);
					return Ok(None);
				};
				let entry = &mut self.overrides[index];
				entry
					.target
					.source_entity
					.clone_from(&destination.source_entity);
				if let (LinkedPrefabValue::Component(Some(component)), Some(id)) =
					(&mut entry.value, &destination.component_id)
				{
					component.id.clone_from(id);
				}
				Ok(Some(Property {
					target: entry.target.clone(),
				}))
			}
			Component {
				source_entity,
				component_id,
			} => {
				let index = self
					.structure
					.components
					.iter()
					.position(|entry| {
						&entry.source_entity == source_entity && &entry.component_id == component_id
					})
					.ok_or("Component override no longer exists")?;
				let Some(destination) = replacement else {
					self.structure.components.remove(index);
					return Ok(None);
				};
				let entry = &mut self.structure.components[index];
				entry.source_entity.clone_from(&destination.source_entity);
				entry.target_was_inherited = destination.component_id.is_some();
				if let Some(id) = &destination.component_id {
					entry.component_id.clone_from(id);
					if let Some(component) = &mut entry.value {
						component.id.clone_from(id);
					}
				}
				Ok(Some(Component {
					source_entity: entry.source_entity.clone(),
					component_id: entry.component_id.clone(),
				}))
			}
			AddedChild { source_entity } => {
				if let Some(destination) = replacement {
					let child = self
						.structure
						.added_entities
						.iter_mut()
						.find(|child| &child.key == source_entity)
						.ok_or("Variant child no longer exists")?;
					child.parent = Some(destination.source_entity.clone());
					Ok(Some(target.clone()))
				} else {
					self.remove_subtree(base, source_entity)?;
					Ok(None)
				}
			}
			RemovedChild { source_entity } => {
				self.restore_subtree(source_entity);
				if let Some(destination) = replacement {
					self.remove_subtree(base, &destination.source_entity)?;
					Ok(Some(RemovedChild {
						source_entity: destination.source_entity.clone(),
					}))
				} else {
					Ok(None)
				}
			}
		}
	}

	fn recovery_choices(
		&self,
		base: &PrefabData,
		target: &VariantRecoveryTarget,
	) -> Vec<VariantRecoveryChoice> {
		use VariantRecoveryTarget::*;
		let inherited: HashMap<_, _> = base
			.entities
			.iter()
			.map(|entity| (&entity.key, entity))
			.collect();
		let hidden: HashSet<_> = self.structure.removed_entities.iter().collect();
		let mut choices = Vec::new();
		// Only direct inherited objects can serve as a replacement. Their parent
		// chain is already validated and cannot cycle through a local orphan.
		for entity in &base.entities {
			let mut parent = Some(entity);
			let mut visible = true;
			for _ in 0..=base.entities.len() {
				let Some(next) = parent else { break };
				if hidden.contains(&next.key) {
					visible = false;
					break;
				}
				parent = next
					.parent
					.as_ref()
					.and_then(|key| inherited.get(key).copied());
			}
			if !visible || parent.is_some() {
				continue;
			}
			let component_id = match target {
				Property { target } => self.property_replacement(target, entity),
				Component {
					source_entity,
					component_id,
				} => self.component_replacement(source_entity, component_id, entity),
				AddedChild { .. } => Some(None),
				RemovedChild { .. } => entity.parent.as_ref().map(|_| None),
			};
			if let Some(component_id) = component_id {
				let label = if let Some(id) = &component_id {
					format!(
						"{} · {} · {}",
						entity.name,
						entity.key.as_str(),
						id.as_str()
					)
				} else {
					format!("{} · {}", entity.name, entity.key.as_str())
				};
				choices.push(VariantRecoveryChoice {
					label,
					destination: VariantRecoveryDestination {
						source_entity: entity.key.clone(),
						component_id,
					},
				});
			}
		}
		choices
	}

	fn property_replacement(
		&self,
		target: &LinkedPrefabOverrideTarget,
		entity: &EntityData,
	) -> Option<Option<ComponentId>> {
		if self.overrides.iter().any(|entry| {
			entry.target.source_entity == entity.key && entry.target.property == target.property
		}) {
			return None;
		}
		let entry = self
			.overrides
			.iter()
			.find(|entry| &entry.target == target)?;
		let mut value = entry.value.clone();
		let component_id =
			if let LinkedPrefabValue::Component(component) = &mut value {
				let LinkedPrefabValue::Component(Some(current)) =
					linked_prefab::value(entity, &target.property)
				else {
					return None;
				};
				if self.structure.components.iter().any(|entry| {
					entry.source_entity == entity.key && entry.component_id == current.id
				}) {
					return None;
				}
				if let Some(component) = component {
					component.id.clone_from(&current.id);
				}
				Some(current.id)
			} else {
				None
			};
		apply_value(&mut entity.clone(), &target.property, value).ok()?;
		Some(component_id)
	}

	fn component_replacement(
		&self,
		source_entity: &EntityKey,
		component_id: &ComponentId,
		entity: &EntityData,
	) -> Option<Option<ComponentId>> {
		let edit = self.structure.components.iter().find(|edit| {
			&edit.source_entity == source_entity && &edit.component_id == component_id
		})?;
		let mut value = edit.value.clone()?;
		let records = entity.component_records();
		let mut matches = records
			.iter()
			.filter(|record| record.type_id() == value.type_id());
		let first = matches.next();
		let existing = records
			.iter()
			.find(|record| record.id == value.id && record.type_id() == value.type_id())
			.or_else(|| first.filter(|_| matches.next().is_none()));
		if first.is_some() && existing.is_none() {
			return None;
		}
		if edit.target_was_inherited && existing.is_none() {
			return None;
		}
		if let Some(record) = existing {
			value.id.clone_from(&record.id);
		}
		let already_overridden = self.overrides.iter().any(|entry| {
			if entry.target.source_entity != entity.key {
				return false;
			}
			match &entry.value {
				LinkedPrefabValue::Component(Some(current)) => current.type_id() == value.type_id(),
				LinkedPrefabValue::Component(None) => {
					matches!(linked_prefab::value(entity, &entry.target.property),
					LinkedPrefabValue::Component(Some(current)) if current.id == value.id)
				}
				_ => false,
			}
		});
		if already_overridden
			|| self
				.structure
				.components
				.iter()
				.any(|entry| entry.source_entity == entity.key && entry.component_id == value.id)
		{
			return None;
		}
		let id = value.id.clone();
		entity
			.clone()
			.put_component(value, existing.is_some())
			.ok()?;
		Some(existing.map(|_: &ComponentRecord| id))
	}
}
