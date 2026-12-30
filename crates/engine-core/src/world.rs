//! CPU world owned by a running authored project. GPU resources never live here.
mod changes;
mod hierarchy;
mod terrain;
pub(crate) use changes::ChangeAccumulator;
pub use changes::{MAX_CHANGE_KEYS, WorldChange};
pub use hierarchy::RuntimeReparentMode;
pub use terrain::{PreparedTerrainColliders, TerrainColliderResolver};

use crate::game_camera::CameraTargetSnapshot;
use crate::runtime_lifecycle::RuntimeEntityHandle;
use crate::{
	Bounds3, EntityKey,
	scene_data::{ColliderData, MaterialOverrideData, SceneData, TransformData},
};
use glam::Mat4;
use std::{
	collections::{HashMap, HashSet},
	sync::{Arc, OnceLock},
};

pub struct RuntimeWorld {
	// Standalone consumers can distinguish two independently constructed worlds
	// even when both contain the same authored keys. Ordinary edits retain this token.
	instance_token: OnceLock<Arc<()>>,
	document: Arc<SceneData>,
	terrain_colliders: PreparedTerrainColliders,
	indices: HashMap<EntityKey, usize>,
	parents: Vec<Option<usize>>,
	children: Vec<Vec<usize>>,
	matrices: Vec<Mat4>,
	matrix_updates: u64,
}
impl RuntimeWorld {
	pub fn new(document: Arc<SceneData>) -> Result<Self, String> {
		Self::with_prepared_terrain(document, PreparedTerrainColliders::default())
	}

	pub fn with_prepared_terrain(
		mut document: Arc<SceneData>,
		terrain_colliders: PreparedTerrainColliders,
	) -> Result<Self, String> {
		let matrices = document.validated_world_matrices()?;
		terrain_colliders.validate_for_scene(&document)?;
		if let Some(key) = &document.default_game_camera {
			let camera = document.object_camera(key, &matrices)?;
			if camera != document.camera {
				Arc::make_mut(&mut document).camera = camera;
			}
		}
		let indices: HashMap<_, _> = document
			.entities
			.iter()
			.enumerate()
			.map(|(i, e)| (e.key.clone(), i))
			.collect();
		let mut parents = vec![None; document.entities.len()];
		let mut children = vec![Vec::new(); document.entities.len()];
		for (index, entity) in document.entities.iter().enumerate() {
			if let Some(parent) = &entity.parent {
				let parent = *indices.get(parent).ok_or("Missing world parent")?;
				parents[index] = Some(parent);
				children[parent].push(index);
			}
		}
		let matrix_updates = matrices.len() as u64;
		Ok(Self {
			instance_token: OnceLock::new(),
			document,
			terrain_colliders,
			indices,
			parents,
			children,
			matrices,
			matrix_updates,
		})
	}
	pub(crate) fn instance_token(&self) -> &Arc<()> {
		self.instance_token.get_or_init(|| Arc::new(()))
	}

	pub fn data(&self) -> &SceneData {
		&self.document
	}
	pub fn document(&self) -> Arc<SceneData> {
		Arc::clone(&self.document)
	}
	pub fn prepared_terrain_colliders(&self) -> &PreparedTerrainColliders {
		&self.terrain_colliders
	}
	/// Resolve legacy inline geometry or the prepared heightfield. Callers apply
	/// the object's collision-enabled flag for queries that require it.
	pub fn effective_collider(&self, index: usize) -> Option<&ColliderData> {
		self.collider_and_bounds(index).map(|(collider, _)| collider)
	}

	pub(crate) fn collider_and_bounds(
		&self,
		index: usize,
	) -> Option<(&ColliderData, Option<Bounds3>)> {
		self.terrain_colliders
			.collider_and_bounds(self.document.entities.get(index)?)
	}
	pub(crate) fn remove_runtime_entities(
		&mut self,
		keys: &HashSet<EntityKey>,
	) -> Result<WorldChange, String> {
		for index in keys.iter().filter_map(|key| self.entity_index(key)) {
			let object = &self.document.entities[index];
			if object.terrain_tile.is_some() {
				return Err("Terrain tiles cannot be removed during Play".into());
			}
			if object.water_surface.is_some() {
				return Err("Water surfaces cannot be removed during Play".into());
			}
		}
		let mut data = self.data().clone();
		data.entities.retain(|entity| !keys.contains(&entity.key));
		data.bindings.retain(|_, key| !keys.contains(key));
		data.remove_camera_targets(keys);
		data.refresh_game_camera_projection()?;
		for entity in &mut data.entities {
			entity.native_behaviors.retain(|component| {
				component
					.behavior
					.entity_references()
					.iter()
					.all(|key| !keys.contains(*key))
			});
		}
		*self = self.rebuild_runtime_document(Arc::new(data))?;
		let mut removed: Vec<_> = keys.iter().cloned().collect();
		removed.sort_by(|a, b| a.as_str().cmp(b.as_str()));
		Ok(WorldChange {
			removed_entities: removed,
			topology_changed: true,
			full_resync: true,
			..WorldChange::default()
		})
	}
	pub fn set_visible(&mut self, key: &EntityKey, visible: bool) -> Result<WorldChange, String> {
		let index = self
			.entity_index(key)
			.ok_or("Visibility target is missing")?;
		if !self.document.entities[index].active
			|| self.document.entities[index].renderable == visible
		{
			return Ok(WorldChange::default());
		}
		if self.document.entities[index].terrain_tile.is_some() {
			return Err("Terrain tile visibility is fixed during Play".into());
		}
		if self.document.entities[index].water_surface.is_some() {
			return Err("Water surface visibility is fixed during Play".into());
		}
		Arc::make_mut(&mut self.document).entities[index].renderable = visible;
		Ok(WorldChange {
			changed_entities: vec![key.clone()],
			topology_changed: true,
			..WorldChange::default()
		})
	}
	pub(crate) fn set_light(
		&mut self,
		key: &EntityKey,
		enabled: bool,
		intensity: f32,
		color: [f32; 3],
		casts_shadows: bool,
	) -> Result<WorldChange, String> {
		let index = self.entity_index(key).ok_or("Light target is missing")?;
		let entity = &self.document.entities[index];
		let light = entity.light.as_deref().filter(|_| entity.active)
			.ok_or("Light action requires an active object with a light")?;
		let settings = crate::components::LightSettings { intensity, color, ..light.settings };
		settings.validate()?;
		if light.enabled == enabled && light.settings == settings {
			return Ok(WorldChange::default());
		}
		// A scene may only select an enabled Point or Spot as its local shadow caster.
		let environment_changed = casts_shadows && light.enabled != enabled;
		let document = Arc::make_mut(&mut self.document);
		if environment_changed {
			let lighting = document.environment.lighting.as_mut()
				.ok_or("Local shadow settings are missing")?;
			lighting.local_shadow_light = enabled.then(|| key.clone());
		}
		let light = document.entities[index].light.as_deref_mut().ok_or("Light is missing")?;
		light.enabled = enabled;
		light.settings = settings;
		Ok(WorldChange {
			changed_entities: vec![key.clone()],
			lights_changed: true,
			environment_changed,
			..WorldChange::default()
		})
	}
	pub(crate) fn resize_character_box(
		&mut self,
		key: &EntityKey,
		half_height: f32,
		offset_y: f32,
	) -> Result<WorldChange, String> {
		let index = self.entity_index(key).ok_or("Missing character")?;
		let Some(ColliderData::Box {
			half_extents,
			offset,
			..
		}) = &mut Arc::make_mut(&mut self.document).entities[index].collider
		else {
			return Err("Character body requires a box collider".into());
		};
		half_extents[1] = half_height;
		offset[1] = offset_y;
		Ok(WorldChange {
			changed_entities: vec![key.clone()],
			..WorldChange::default()
		})
	}

	pub fn set_collision_enabled(
		&mut self,
		key: &EntityKey,
		enabled: bool,
	) -> Result<WorldChange, String> {
		let index = self
			.entity_index(key)
			.ok_or("Collision target is missing")?;
		if !self.document.entities[index].active
			|| self.document.entities[index].collision_enabled == enabled
		{
			return Ok(WorldChange::default());
		}
		if self.document.entities[index].terrain_tile.is_some() {
			return Err("Terrain tile collision is fixed during Play".into());
		}
		if self.document.entities[index].water_surface.is_some() {
			return Err("Water surfaces cannot acquire collision during Play".into());
		}
		Arc::make_mut(&mut self.document).entities[index].collision_enabled = enabled;
		Ok(WorldChange {
			changed_entities: vec![key.clone()],
			..WorldChange::default()
		})
	}
	pub fn set_material(
		&mut self,
		key: &EntityKey,
		mut material: Option<MaterialOverrideData>,
	) -> Result<WorldChange, String> {
		let index = self.entity_index(key).ok_or("Material target is missing")?;
		if material.as_ref().is_some_and(|value| {
			value
				.base_color_factor
				.iter()
				.any(|channel| !channel.is_finite() || !(0.0..=1.0).contains(channel))
		}) {
			return Err("Runtime material channels must be finite and within 0..=1".into());
		}
		let current = &self.document.entities[index].material;
		let binding = current.as_ref().and_then(|value| value.binding.as_ref());
		let requested_binding = material.as_ref().and_then(|value| value.binding.as_ref());
		if requested_binding.is_some() && requested_binding != binding {
			return Err("Material bindings are fixed during Play".into());
		}
		let authored_pbr = current.as_ref().and_then(|value| value.pbr.as_ref());
		let requested_pbr = material.as_ref().and_then(|value| value.pbr.as_ref());
		if requested_pbr.is_some() && requested_pbr != authored_pbr {
			return Err("Physically based material settings are fixed during Play".into());
		}
		// SetMaterial changes tint. Live saturation belongs to the simulation's
		// parameter state, so a tint change or reset must keep its authored base.
		let saturation = current.as_ref().and_then(|value| value.saturation);
		if let Some(requested) = material.as_ref().and_then(|value| value.saturation)
			&& Some(requested) != saturation
		{
			return Err("Use a material float action to change saturation during Play".into());
		}
		if authored_pbr.is_some() || saturation.is_some() || binding.is_some() {
			let updated = material.get_or_insert(MaterialOverrideData {
				base_color_factor: [1.0; 4],
				binding: None,
				saturation: None,
				source_graph: None,
				pbr: None,
			});
			updated.pbr = authored_pbr.cloned();
			updated.binding = binding.cloned();
			updated.saturation = saturation;
		}
		if *current == material {
			return Ok(WorldChange::default());
		}
		if self.document.entities[index].terrain_tile.is_some() {
			return Err("Terrain tile material is fixed during Play".into());
		}
		if self.document.entities[index].water_surface.is_some() {
			return Err("Water surface material is fixed during Play".into());
		}
		Arc::make_mut(&mut self.document).entities[index].material = material;
		Ok(WorldChange {
			changed_entities: vec![key.clone()],
			..WorldChange::default()
		})
	}
	/// Read the stable object key for a named binding in the current world.
	pub fn binding_key(&self, name: &str) -> Option<&EntityKey> {
		self.document.bindings.get(name)
	}

	pub fn entity_index(&self, key: &EntityKey) -> Option<usize> {
		self.indices.get(key).copied()
	}
	pub(crate) fn is_root_leaf(&self, index: usize) -> bool {
		self.parents[index].is_none() && self.children[index].is_empty()
	}
	pub(crate) fn has_children(&self, index: usize) -> bool {
		!self.children[index].is_empty()
	}
	pub fn world_matrices(&self) -> &[Mat4] {
		&self.matrices
	}
	pub fn matrix_updates(&self) -> u64 {
		self.matrix_updates
	}
	pub fn parent_matrix(&self, index: usize) -> Result<Mat4, String> {
		let parent = self
			.parents
			.get(index)
			.ok_or("World entity index is out of bounds")?;
		Ok(parent.map_or(Mat4::IDENTITY, |index| self.matrices[index]))
	}
	pub fn subtree_indices(&self, index: usize) -> Result<Vec<usize>, String> {
		if index >= self.children.len() {
			return Err("World entity index is out of bounds".into());
		}
		let mut stack = vec![index];
		let mut result = Vec::new();
		while let Some(index) = stack.pop() {
			result.push(index);
			stack.extend(self.children[index].iter().rev().copied());
		}
		Ok(result)
	}
	/// Set a solid's total height without moving its lower face. The scene keeps
	/// its existing navigation graph unless an affected walkable floor moves.
	pub fn set_surface_height(
		&mut self,
		key: &EntityKey,
		height: f32,
	) -> Result<WorldChange, String> {
		let index = self.entity_index(key).ok_or("Surface target is missing")?;
		let entity = &self.document.entities[index];
		let next = crate::surface_deformation::resized(entity, height)?;
		if entity.transform == next {
			return Ok(WorldChange::default());
		}
		if self.has_children(index)
			&& self.subtree_indices(index)?.into_iter().skip(1).any(|child| {
				let entity = &self.document.entities[child];
				entity.collider.is_some()
					|| entity.character_controller.is_some()
					|| entity.terrain_tile.is_some()
					|| entity.water_surface.is_some()
			})
		{
			return Err("Surface height cannot move a dependent collider or controller".into());
		}
		let navigation = match &self.document.navigation {
			Some(nav) => crate::surface_deformation::updated_navigation(nav, entity, &next)?,
			None => None,
		};
		let mut change = self.set_transform(key, next)?;
		if let Some(navigation) = navigation {
			Arc::make_mut(&mut self.document).navigation = Some(navigation);
			change.navigation_changed = true;
		}
		Ok(change)
	}

	/// Stage the affected subtree before committing, preserving atomic failure.
	pub fn set_transform(
		&mut self,
		key: &EntityKey,
		transform: TransformData,
	) -> Result<WorldChange, String> {
		let index = self
			.entity_index(key)
			.ok_or("World entity does not exist")?;
		if self.document.entities[index].transform == transform {
			return Ok(WorldChange::default());
		}
		if self.document.entities[index].terrain_tile.is_some() {
			return Err("Terrain tile transforms are fixed during Play".into());
		}
		if self.document.entities[index].water_surface.is_some() {
			return Err("Water surface transforms are fixed during Play".into());
		}
		let local = transform.matrix();
		if !transform
			.position
			.iter()
			.chain(transform.rotation.iter())
			.chain(transform.scale.iter())
			.all(|v| v.is_finite())
			|| !local.is_finite()
		{
			return Err("World transform must remain finite".into());
		}
		let root = self.parent_matrix(index)? * local;
		let mut pending = vec![(index, root)];
		let mut staged = Vec::new();
		while let Some((current, matrix)) = pending.pop() {
			if !matrix.is_finite() {
				return Err("World transform overflows the supported finite range".into());
			}
			staged.push((current, matrix));
			for &child in self.children[current].iter().rev() {
				pending.push((
					child,
					matrix * self.document.entities[child].transform.matrix(),
				));
			}
		}
		let mut change = WorldChange::default();
		if staged.len() > MAX_CHANGE_KEYS {
			change.full_resync = true;
		} else {
			change.changed_entities = staged
				.iter()
				.map(|(i, _)| self.document.entities[*i].key.clone())
				.collect();
		}
		Arc::make_mut(&mut self.document).entities[index].transform = transform;
		self.matrix_updates = self.matrix_updates.saturating_add(staged.len() as u64);
		for (index, matrix) in staged {
			self.matrices[index] = matrix;
		}
		Ok(change)
	}
	pub(crate) fn entity_world_position(&self, key: &EntityKey) -> Option<[f32; 3]> {
		let index = self.entity_index(key)?;
		Some(self.matrices[index].w_axis.truncate().to_array())
	}

	/// Sample world-space translation after the caller has validated the lifecycle handle.
	pub fn camera_target_snapshot(
		&self,
		handle: &RuntimeEntityHandle,
	) -> Result<CameraTargetSnapshot, String> {
		let world_position = self
			.entity_world_position(&handle.key)
			.ok_or("Camera target is absent from the current world")?;
		if !world_position.iter().all(|v| v.is_finite()) {
			return Err("Camera target world position is not finite".into());
		}
		Ok(CameraTargetSnapshot {
			handle: handle.clone(),
			world_position,
		})
	}
}

#[cfg(test)]
#[path = "../tests/unit/world.rs"]
mod tests;
