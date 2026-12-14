use super::{
	LinkedPrefabValue, PrefabData, PrefabVariant, VariantApplyError, VariantRecoveryTarget,
};
use crate::{
	EntityKey,
	components::{ComponentId, ComponentRecord},
	scene_data::EntityData,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

const MAX_EDITS: usize = 4096;

/// Sparse local children, inherited subtree masks and exact component edits.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrefabVariantStructure {
	#[serde(
		default,
		skip_serializing_if = "Vec::is_empty",
		serialize_with = "crate::scene_format::serialize_entities",
		deserialize_with = "crate::scene_format::deserialize_entities"
	)]
	pub added_entities: Vec<EntityData>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub removed_entities: Vec<EntityKey>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub components: Vec<PrefabVariantComponentOverride>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrefabVariantComponentOverride {
	pub source_entity: EntityKey,
	pub component_id: ComponentId,
	/// A null value masks this exact inherited component ID.
	pub value: Option<ComponentRecord>,
	/// Distinguishes edits to inherited components from local additions.
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	pub target_was_inherited: bool,
}

impl PrefabVariant {
	pub fn add_child(&mut self, entity: EntityData) -> Result<(), String> {
		self.structure.require_room()?;
		validate_child(&entity)?;
		if self
			.structure
			.added_entities
			.iter()
			.any(|child| child.key == entity.key)
		{
			return Err("Prefab variant child key is already in use".into());
		}
		self.structure.added_entities.push(entity);
		Ok(())
	}

	pub fn remove_subtree(&mut self, base: &PrefabData, key: &EntityKey) -> Result<(), String> {
		if self
			.structure
			.added_entities
			.iter()
			.any(|entity| &entity.key == key)
		{
			let keys = subtree_keys(&self.structure.added_entities, [key]);
			self.structure
				.added_entities
				.retain(|entity| !keys.contains(&entity.key));
			self.structure
				.components
				.retain(|entry| !keys.contains(&entry.source_entity));
			self.overrides
				.retain(|entry| !keys.contains(&entry.target.source_entity));
			return Ok(());
		}
		let inherited = base
			.entities
			.iter()
			.find(|entity| &entity.key == key)
			.ok_or("The prefab variant object no longer exists")?;
		if inherited.parent.is_none() {
			return Err("A prefab variant cannot remove an inherited root object".into());
		}
		if !self.structure.removed_entities.contains(key) {
			self.structure.require_room()?;
			self.structure.removed_entities.push(key.clone());
		}
		Ok(())
	}

	pub fn restore_subtree(&mut self, key: &EntityKey) -> bool {
		let before = self.structure.removed_entities.len();
		self.structure
			.removed_entities
			.retain(|removed| removed != key);
		self.structure.removed_entities.len() != before
	}

	pub fn put_component(
		&mut self,
		source_entity: EntityKey,
		component: ComponentRecord,
	) -> Result<(), String> {
		self.record_component(source_entity, component, false)
	}

	pub fn put_component_over_base(
		&mut self,
		base: &PrefabData,
		source_entity: EntityKey,
		component: ComponentRecord,
	) -> Result<(), String> {
		let inherited = base
			.entities
			.iter()
			.find(|entity| entity.key == source_entity)
			.is_some_and(|entity| {
				entity.component_records().iter().any(|record| {
					record.id == component.id && record.type_id() == component.type_id()
				})
			});
		self.record_component(source_entity, component, inherited)
	}

	fn record_component(
		&mut self,
		source_entity: EntityKey,
		component: ComponentRecord,
		target_was_inherited: bool,
	) -> Result<(), String> {
		component.validate()?;
		self.structure
			.set_component(PrefabVariantComponentOverride {
				source_entity,
				component_id: component.id.clone(),
				value: Some(component),
				target_was_inherited,
			})
	}

	pub fn remove_component(
		&mut self,
		base: &PrefabData,
		source_entity: &EntityKey,
		component_id: &ComponentId,
	) -> Result<(), String> {
		let effective = self.apply(base)?;
		let object = effective
			.entities
			.iter()
			.find(|entity| &entity.key == source_entity)
			.ok_or("The prefab variant object no longer exists")?;
		if !has_component(object, component_id) {
			return Err("The component no longer exists or cannot be removed".into());
		}
		let from_base = base
			.entities
			.iter()
			.chain(&self.structure.added_entities)
			.find(|entity| &entity.key == source_entity)
			.is_some_and(|entity| has_component(entity, component_id));
		let from_property = self.overrides.iter().any(|entry| {
			&entry.target.source_entity == source_entity
				&& matches!(&entry.value, LinkedPrefabValue::Component(Some(record)) if &record.id == component_id)
		});
		if !from_base && !from_property {
			self.revert_component(source_entity, component_id);
			return Ok(());
		}
		self.structure
			.set_component(PrefabVariantComponentOverride {
				source_entity: source_entity.clone(),
				component_id: component_id.clone(),
				value: None,
				target_was_inherited: false,
			})
	}

	pub fn revert_component(
		&mut self,
		source_entity: &EntityKey,
		component_id: &ComponentId,
	) -> bool {
		let before = self.structure.components.len();
		self.structure.components.retain(|entry| {
			&entry.source_entity != source_entity || &entry.component_id != component_id
		});
		self.structure.components.len() != before
	}
}

impl PrefabVariantStructure {
	pub fn is_empty(&self) -> bool {
		self.edit_count() == 0
	}

	fn edit_count(&self) -> usize {
		self.added_entities.len() + self.removed_entities.len() + self.components.len()
	}

	fn require_room(&self) -> Result<(), String> {
		if self.edit_count() >= MAX_EDITS {
			return Err("A prefab variant supports up to 4096 structural edits".into());
		}
		Ok(())
	}

	fn set_component(&mut self, next: PrefabVariantComponentOverride) -> Result<(), String> {
		if let Some(entry) = self.components.iter_mut().find(|entry| {
			entry.source_entity == next.source_entity && entry.component_id == next.component_id
		}) {
			if let Some((previous, next)) = entry.value.as_ref().zip(next.value.as_ref())
				&& previous.type_id() != next.type_id()
			{
				return Err("A prefab variant component ID cannot change its type".into());
			}
			*entry = next;
		} else {
			self.require_room()?;
			self.components.push(next);
		}
		Ok(())
	}

	pub(super) fn sort(&mut self) {
		self.removed_entities.sort();
		self.components.sort_by(|left, right| {
			(&left.source_entity, &left.component_id)
				.cmp(&(&right.source_entity, &right.component_id))
		});
	}

	pub(super) fn validate(&self) -> Result<(), String> {
		if self.edit_count() > MAX_EDITS {
			return Err("A prefab variant supports up to 4096 structural edits".into());
		}
		let mut added = HashSet::new();
		for child in &self.added_entities {
			validate_child(child)?;
			if !added.insert(&child.key) {
				return Err("Prefab variant contains duplicate child keys".into());
			}
		}
		let mut removed = HashSet::new();
		for key in &self.removed_entities {
			key.validate()?;
			if added.contains(key) || !removed.insert(key) {
				return Err("Prefab variant subtree masks must use unique inherited keys".into());
			}
		}
		let mut components = HashSet::new();
		for edit in &self.components {
			edit.source_entity.validate()?;
			ComponentId::new(edit.component_id.as_str())?;
			if !components.insert((&edit.source_entity, &edit.component_id)) {
				return Err("Prefab variant contains duplicate component overrides".into());
			}
			if let Some(component) = &edit.value {
				if component.id != edit.component_id {
					return Err("Prefab variant component payload changes the addressed ID".into());
				}
				component.validate()?;
			}
		}
		Ok(())
	}

	pub(super) fn apply_entities(
		&self,
		entities: &mut Vec<EntityData>,
	) -> Result<HashSet<EntityKey>, VariantApplyError> {
		if self.added_entities.is_empty() && self.removed_entities.is_empty() {
			return Ok(HashSet::new());
		}
		let mut keys: HashSet<_> = entities.iter().map(|entity| &entity.key).collect();
		let roots: HashSet<_> = entities
			.iter()
			.filter(|entity| entity.parent.is_none())
			.map(|entity| &entity.key)
			.collect();
		if let Some(source_entity) = self.removed_entities.iter().find(|key| roots.contains(key)) {
			return Err(VariantApplyError::conflict(
				VariantRecoveryTarget::RemovedChild {
					source_entity: source_entity.clone(),
				},
				"The removed child is now an inherited root object".into(),
				true,
			));
		}
		for child in &self.added_entities {
			if !keys.insert(&child.key) {
				return Err(VariantApplyError::conflict(
					VariantRecoveryTarget::AddedChild {
						source_entity: child.key.clone(),
					},
					format!(
						"Prefab variant child key {} conflicts with an inherited object",
						child.key.as_str()
					),
					false,
				));
			}
		}
		for child in &self.added_entities {
			if !child
				.parent
				.as_ref()
				.is_some_and(|parent| keys.contains(parent))
			{
				return Err(VariantApplyError::conflict(
					VariantRecoveryTarget::AddedChild {
						source_entity: child.key.clone(),
					},
					format!(
						"Prefab variant child {} has a missing parent",
						child.key.as_str()
					),
					true,
				));
			}
		}
		entities.extend(self.added_entities.iter().cloned());
		let hidden = subtree_keys(entities, &self.removed_entities);
		entities.retain(|entity| !hidden.contains(&entity.key));
		Ok(hidden)
	}

	pub(super) fn apply_components(
		&self,
		base: &PrefabData,
		entities: &mut [EntityData],
		by_key: &HashMap<EntityKey, usize>,
		hidden: &HashSet<EntityKey>,
	) -> Result<(), VariantApplyError> {
		let inherited: HashMap<_, _> =
			if self.components.iter().any(|edit| edit.target_was_inherited) {
				base.entities
					.iter()
					.map(|entity| (&entity.key, entity))
					.collect()
			} else {
				HashMap::new()
			};
		for edit in self.components.iter().filter(|edit| edit.value.is_none()) {
			if let Some(&index) = by_key.get(&edit.source_entity)
				&& has_component(&entities[index], &edit.component_id)
			{
				entities[index].remove_component(&edit.component_id)?;
			}
		}
		for edit in &self.components {
			let Some(component) = &edit.value else {
				continue;
			};
			if hidden.contains(&edit.source_entity) {
				continue;
			}
			let conflict = |message| {
				VariantApplyError::conflict(
					VariantRecoveryTarget::Component {
						source_entity: edit.source_entity.clone(),
						component_id: edit.component_id.clone(),
					},
					message,
					true,
				)
			};
			let index = *by_key.get(&edit.source_entity).ok_or_else(|| {
				conflict(format!(
					"Prefab variant component object {} is no longer inherited",
					edit.source_entity.as_str()
				))
			})?;
			let entity = &mut entities[index];
			if edit.target_was_inherited
				&& !inherited.get(&edit.source_entity).is_some_and(|entity| {
					entity.component_records().iter().any(|record| {
						record.id == component.id && record.type_id() == component.type_id()
					})
				}) {
				return Err(conflict(format!(
					"Inherited component {} on {} was removed or replaced",
					component.id.as_str(),
					edit.source_entity.as_str()
				)));
			}
			let replace = has_component(entity, &component.id);
			entity
				.put_component(component.clone(), replace)
				.map_err(conflict)?;
		}
		Ok(())
	}
}

fn validate_child(child: &EntityData) -> Result<(), String> {
	child.key.validate()?;
	child
		.parent
		.as_ref()
		.filter(|parent| *parent != &child.key)
		.ok_or("A prefab variant child requires a different parent object")?
		.validate()?;
	if child.linked_prefab.is_some()
		|| child.terrain_tile.is_some()
		|| child.water_surface.is_some()
		|| child.biome_provenance.is_some()
	{
		return Err("A prefab variant child must be a local Prop object".into());
	}
	child.validate_components()
}

fn has_component(entity: &EntityData, id: &ComponentId) -> bool {
	entity
		.component_records()
		.iter()
		.any(|record| &record.id == id)
}

fn subtree_keys<'a>(
	entities: &'a [EntityData],
	roots: impl IntoIterator<Item = &'a EntityKey>,
) -> HashSet<EntityKey> {
	let mut children: HashMap<_, Vec<_>> = HashMap::new();
	for entity in entities {
		if let Some(parent) = &entity.parent {
			children.entry(parent).or_default().push(&entity.key);
		}
	}
	let mut keys = HashSet::new();
	let mut pending: Vec<_> = roots.into_iter().collect();
	while let Some(key) = pending.pop() {
		if keys.insert(key.clone())
			&& let Some(children) = children.get(key)
		{
			pending.extend(children.iter().copied());
		}
	}
	keys
}
