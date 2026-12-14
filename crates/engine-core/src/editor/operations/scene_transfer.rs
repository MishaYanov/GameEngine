use super::{hierarchy, require_manual_foliage, selected_subtree, selection_roots};
use crate::{
	EntityKey, SceneData, animation::AnimatorBinding, components::ScriptReference,
	editor::EditorSession, scene_catalog::SceneId, scene_data::TransformData,
};
use std::collections::HashSet;

impl EditorSession {
	pub(crate) fn move_scene_objects(
		&mut self,
		destination: SceneId,
		keys: &[EntityKey],
	) -> Result<(), String> {
		self.require_edit()?;
		self.require_no_transaction()?;
		if self.active_scene_id == destination || keys.is_empty() {
			return Err("Select objects and choose another scene".into());
		}
		let mut source = (*self.data).clone();
		let mut target = (*self.scene_document(&destination)?).clone();
		let hierarchy = hierarchy(&source)?;
		let roots = selection_roots(&hierarchy, keys)?;
		let indices = selected_subtree(&hierarchy, &roots);
		let moved: HashSet<_> = indices
			.iter()
			.map(|&i| source.entities[i].key.clone())
			.collect();
		check_reference_cut(&source, &moved)?;
		for anchor in &source.entities {
			if let Some(link) = &anchor.linked_prefab {
				let anchor_moves = moved.contains(&anchor.key);
				if link
					.entity_map
					.values()
					.any(|key| moved.contains(key) != anchor_moves)
				{
					return Err("Move the whole linked Prop placement together".into());
				}
			}
		}
		if target
			.entities
			.iter()
			.any(|entity| moved.contains(&entity.key))
		{
			return Err(
				"The destination scene already contains an object with a matching ID".into(),
			);
		}
		self.check_transfer_world_ids(&destination, &moved)?;
		let world = source.world_matrices()?;
		let root_keys = roots
			.iter()
			.map(|&i| source.entities[i].key.clone())
			.collect();
		for index in indices {
			let mut object = source.entities[index].clone();
			require_manual_foliage(&object)?;
			if object
				.parent
				.as_ref()
				.is_some_and(|parent| !moved.contains(parent))
			{
				object.transform = TransformData::from_matrix(world[index])?;
				object.parent = None;
			}
			target.entities.push(object);
		}
		source
			.entities
			.retain(|entity| !moved.contains(&entity.key));
		source
			.organization
			.root_membership
			.retain(|key, _| !moved.contains(key));
		let selection = self
			.selection
			.iter()
			.filter(|key| !moved.contains(*key))
			.cloned()
			.collect();
		self.commit_scene_batch(
			vec![
				(self.active_scene_id.clone(), source, selection),
				(destination, target, root_keys),
			],
			"Move Objects to Scene",
		)
	}

	fn check_transfer_world_ids(
		&self,
		destination: &SceneId,
		moved: &HashSet<EntityKey>,
	) -> Result<(), String> {
		let project = self.project();
		let world = project
			.world_regions
			.iter()
			.find(|region| &region.scene == destination)
			.map(|region| &region.world)
			.or_else(|| project.regions_for(destination).next().map(|_| destination));
		let Some(world) = world else { return Ok(()) };
		for id in
			std::iter::once(world).chain(project.regions_for(world).map(|region| &region.scene))
		{
			// The source objects go away and the destination was checked directly.
			if id == &self.active_scene_id || id == destination {
				continue;
			}
			let data = self.scene_document(id)?;
			if let Some(entity) = data
				.entities
				.iter()
				.find(|entity| moved.contains(&entity.key))
			{
				return Err(format!(
					"Object ID {} is already owned by scene {} in the destination runtime world",
					entity.key.as_str(),
					id.as_str()
				));
			}
		}
		Ok(())
	}
}

/// Same-looking keys in different scene documents identify different objects.
/// Refuse to split a typed relationship in either direction across the move.
fn check_reference_cut(source: &SceneData, moved: &HashSet<EntityKey>) -> Result<(), String> {
	for entity in &source.entities {
		let owner_moves = moved.contains(&entity.key);
		let check = |category: &str, target: &EntityKey| {
			if owner_moves != moved.contains(target) {
				return Err(format!(
					"{category} on {:?} references {}, which would belong to a different scene. Move both objects together or clear the reference.",
					entity.name,
					target.as_str()
				));
			}
			Ok(())
		};
		for script in &entity.scripts {
			for reference in script.settings.references.values() {
				match reference {
					ScriptReference::Entity { entity } => check("Script", entity)?,
					ScriptReference::SceneBinding { scene_binding } => {
						if owner_moves {
							return Err(format!(
								"Script on {:?} uses scene binding {:?}. Clear or replace the scene binding reference before moving it.",
								entity.name, scene_binding
							));
						}
						if let Some(target) = source.bindings.get(scene_binding) {
							check("Script scene binding", target)?;
						}
					}
					ScriptReference::Slot { .. } => (),
				}
			}
		}
		if let Some(target) = entity
			.camera
			.as_ref()
			.and_then(|camera| camera.settings.rig.target())
		{
			check("Camera", target)?;
		}
		if let Some(animator) = &entity.animator
			&& let AnimatorBinding::Visual { targets } = &animator.settings.binding
		{
			for target in targets {
				check("Animator", &target.entity_key)?;
			}
		}
		if let Some(link) = &entity.linked_prefab {
			for target in link.bindings.values() {
				check("Linked Prop slot", target)?;
			}
		}
		for behavior in &entity.native_behaviors {
			for target in behavior.behavior.entity_references() {
				check("Native behavior", target)?;
			}
		}
	}
	Ok(())
}
