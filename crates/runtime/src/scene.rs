use engine_core::game_camera::{
	CameraComponent, CameraRig, FirstPersonCameraSettings, FollowCameraSettings,
	OrbitCameraSettings,
};
use std::{
	cell::{Ref, RefCell},
	collections::{BTreeMap, BTreeSet, HashMap, HashSet},
	sync::Arc,
};

use crate::entity_key::EntityKey;
use crate::model_instance::ModelInstance;
use crate::scene_data::{
	CURRENT_SCHEMA_VERSION, CameraData, ColliderData, EntityData, FolderId, FoliageInstance,
	LightData, MaterialOverrideData, SceneEnvironment, SceneOrganization, TransformData,
	resolve_world_matrices,
};
use crate::{Camera, SceneData};

mod effects;
mod limits;
mod mesh_visibility;
mod render;
mod synchronization;

pub use limits::MAX_SCENE_RENDER_OBJECTS;
pub use render::{RenderVisibility, WorldViewDetailSettings, WorldViewDetailState};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntityId(u64);

#[derive(Clone)]
struct SceneEntry {
	id: EntityId,
	key: Option<EntityKey>,
	name: String,
	model_path: Option<String>,
	asset_id: Option<engine_core::asset_catalog::AssetId>,
	active: bool,
	collision_enabled: bool,
	instance: ModelInstance,
	parent: Option<EntityKey>,
	material: Option<MaterialOverrideData>,
	shared_surface: Option<SharedSurface>,
	effect: Option<Arc<engine_core::material::effect::EffectWords>>,
	collider: Option<ColliderData>,
	mesh_index: Option<usize>,
	mesh_id: Option<engine_core::asset_catalog::MeshSubassetId>,
	visibility_assets: Option<Arc<mesh_visibility::MeshVisibilityAssets>>,
	renderable: bool,
	component_ids: BTreeMap<String, engine_core::components::ComponentId>,
	native_behaviors: Vec<engine_core::components::NativeBehaviorComponent>,
	scripts: Vec<engine_core::components::ScriptComponent>,
	linked_prefab: Option<engine_core::linked_prefab::LinkedPrefabInstance>,
	foliage_instance: Option<FoliageInstance>,
	biome_provenance: Option<Box<engine_core::biome::BiomeProvenance>>,
	animation: Option<engine_core::animation::AnimationComponent>,
	animator: Option<Box<engine_core::animation::AnimatorComponent>>,
	interactable: Option<engine_core::components::InteractableComponent>,
	character_controller: Option<engine_core::character_controller::CharacterControllerComponent>,
	camera: Option<Box<CameraComponent>>,
	player_controller: Option<Box<engine_core::components::PlayerControllerComponent>>,
	audio_source: Option<Box<engine_core::components::AudioSourceComponent>>,
	sky: Option<Box<engine_core::components::SkyComponent>>,
	light: Option<Box<engine_core::components::LightComponent>>,
	particle_emitter: Option<engine_core::components::ParticleEmitterComponent>,
	terrain_tile: Option<Box<engine_core::components::TerrainTileComponent>>,
	water_surface: Option<Box<engine_core::components::WaterSurfaceComponent>>,
}

#[derive(Debug, Clone, Copy)]
struct SharedSurface {
	controls: engine_core::material::MaterialOverrides,
	color: [f32; 4],
	saturation: f32,
	mask: f32,
	sphere: Option<[f32; 3]>,
	probe: Option<[f32; 4]>,
	planar: f32,
}

impl SceneEntry {
	fn is_renderable(&self) -> bool {
		self.terrain_tile.as_ref().is_some_and(|tile| tile.enabled)
			|| self.water_surface.as_ref().is_some_and(|water| water.enabled)
			|| self.renderable
	}

	fn matches_asset_source(&self, entity: &EntityData) -> bool {
		self.model_path.as_deref() == Some(entity.model_path.as_str())
			&& self.asset_id == entity.asset_id
			&& self.mesh_index == entity.mesh_index
			&& self.mesh_id == entity.mesh_id
			&& self.animation == entity.animation
			&& self.animator == entity.animator
			&& self.terrain_tile == entity.terrain_tile
			&& self.water_surface == entity.water_surface
			&& self.material.as_ref().and_then(|m| m.binding.as_ref()) == entity.material.as_ref().and_then(|m| m.binding.as_ref())
			&& self.material.as_ref().and_then(|material| material.pbr.as_ref())
				== entity.material.as_ref().and_then(|material| material.pbr.as_ref())
	}

	fn can_reuse_model(&self, entity: &EntityData) -> bool {
		self.matches_asset_source(entity)
			&& (!entity.renderable || self.renderable || !self.instance.model().parts().is_empty())
	}

	fn apply_document_values(&mut self, entity: &EntityData) {
		let transform = self.instance.transform_mut();
		transform.position = entity.transform.position;
		transform.rotation = entity.transform.rotation;
		transform.scale = entity.transform.scale;
		self.name.clone_from(&entity.name);
		self.apply_document_properties(entity);
	}

	fn apply_document_properties(&mut self, entity: &EntityData) {
		self.active = entity.active;
		self.material.clone_from(&entity.material);
		self.collider.clone_from(&entity.collider);
		self.collision_enabled = entity.collision_enabled;
		self.renderable = entity.renderable;
		self.component_ids.clone_from(&entity.component_ids);
		self.native_behaviors.clone_from(&entity.native_behaviors);
		self.scripts.clone_from(&entity.scripts);
		self.linked_prefab.clone_from(&entity.linked_prefab);
		self.foliage_instance = entity.foliage_instance;
		self.biome_provenance.clone_from(&entity.biome_provenance);
		self.animation.clone_from(&entity.animation);
		self.animator.clone_from(&entity.animator);
		self.interactable.clone_from(&entity.interactable);
		self.character_controller
			.clone_from(&entity.character_controller);
		self.camera.clone_from(&entity.camera);
		self.player_controller.clone_from(&entity.player_controller);
		self.audio_source.clone_from(&entity.audio_source);
		self.sky.clone_from(&entity.sky);
		self.light.clone_from(&entity.light);
		self.particle_emitter.clone_from(&entity.particle_emitter);
		self.terrain_tile.clone_from(&entity.terrain_tile);
		self.water_surface.clone_from(&entity.water_surface);
	}
}

#[derive(Clone)]
pub struct EntitySnapshot {
	entry: SceneEntry,
	index: usize,
	bindings: BTreeMap<String, EntityKey>,
	follow_target_settings: Option<Box<FollowCameraSettings>>,
	orbit_target_settings: Option<Box<OrbitCameraSettings>>,
	first_person_target_settings: Option<Box<FirstPersonCameraSettings>>,
	camera_rig_targets: Vec<(EntityKey, CameraRig)>,
	was_game_camera: bool,
	was_active_sky: bool,
	folder: Option<FolderId>,
}

impl EntitySnapshot {
	pub fn id(&self) -> EntityId {
		self.entry.id
	}
	pub fn key(&self) -> Option<&EntityKey> {
		self.entry.key.as_ref()
	}
	pub fn name(&self) -> &str {
		&self.entry.name
	}
	pub fn instance(&self) -> &ModelInstance {
		&self.entry.instance
	}
}

/// Resource retention does not need the binding/history payload of a snapshot.
#[derive(Clone)]
pub(crate) struct RetainedEntity(SceneEntry);

#[derive(Clone, Default)]
pub struct Scene {
	effects: std::cell::OnceCell<Result<effects::EffectTable, String>>,
	entries: Vec<SceneEntry>,
	bindings: BTreeMap<String, EntityKey>,
	organization: SceneOrganization,
	environment: SceneEnvironment,
	navigation: Option<engine_core::npc_navigation::SceneNavigation>,
	next_id: u64,
	lights: Vec<LightData>,
	light_objects: BTreeSet<EntityId>,
	flowing_water_objects: BTreeSet<EntityId>,
	camera_follow: Option<FollowCameraSettings>,
	camera_orbit: Option<OrbitCameraSettings>,
	camera_first_person: Option<FirstPersonCameraSettings>,
	default_game_camera: Option<EntityKey>,
	id_indices: HashMap<EntityId, usize>,
	key_ids: HashMap<EntityKey, EntityId>,
	world_cache: RefCell<Option<Vec<glam::Mat4>>>,
	presentation_matrices: Arc<BTreeMap<EntityKey, glam::Mat4>>,
	material_overrides: Option<Arc<engine_core::material::MaterialSnapshot>>,
	authored_children: Option<Vec<Vec<usize>>>,
	animation_root: Option<std::path::PathBuf>,
	prepared_mesh_visibility: Option<engine_core::visibility::VisibilitySettings>,
}

impl Scene {
	/// Replace the entire committed Play overlay. It never enters scene serialization.
	pub fn synchronize_materials(
		&mut self,
		snapshot: Option<Arc<engine_core::material::MaterialSnapshot>>,
	) {
		self.material_overrides = snapshot.filter(|values| !values.is_empty());
	}

	/// Resolve once per object, outside the visible and shadow part loops.
	fn surface_controls(&self, entry: &SceneEntry) -> (f32, renderer::vulkan::SurfaceControls) {
		let live = self.material_overrides
			.as_ref()
			.and_then(|values| values.get(entry.key.as_ref()?))
			.copied()
			.unwrap_or_default();
		let saturation = live.saturation
			.or_else(|| entry.material.as_ref()?.saturation)
			.or_else(|| entry.shared_surface.map(|surface| surface.saturation))
			.unwrap_or(engine_core::material::MaterialFloat::Saturation.default_value());
		let shared = entry.shared_surface.map(|s| s.controls).unwrap_or_default();
		let base = renderer::vulkan::SurfaceControls::default();
		let controls = renderer::vulkan::SurfaceControls {
			texture_contribution: live.texture_contribution
				.or(shared.texture_contribution)
				.unwrap_or(base.texture_contribution),
			normal_strength: live.normal_strength
				.or(shared.normal_strength)
				.unwrap_or(base.normal_strength),
			emission_intensity: live.emission_intensity
				.or(shared.emission_intensity)
				.unwrap_or(base.emission_intensity),
			dissolve: live.dissolve.or(shared.dissolve).unwrap_or(base.dissolve),
			transparency: live.transparency.or(shared.transparency).unwrap_or(base.transparency),
			displacement: live.displacement.or(shared.displacement).unwrap_or(base.displacement),
			reflection: live.reflection.or(shared.reflection).unwrap_or(base.reflection),
			planar_reflection: entry.shared_surface.map_or(0., |surface| surface.planar),
		};
		(saturation, controls)
	}

	/// Effective value used for all visible parts of this mesh, including LODs.
	pub fn material_saturation(&self, id: EntityId) -> Option<f32> {
		let entry = &self.entries[*self.id_indices.get(&id)?];
		Some(self.surface_controls(entry).0)
	}

	pub fn has_shared_materials(&self) -> bool {
		self.entries.iter().any(|entry| entry.shared_surface.is_some())
	}

	pub fn set_animation_root(&mut self, root: std::path::PathBuf) {
		self.animation_root = Some(root);
	}
	pub fn animation_root(&self) -> Option<&std::path::Path> {
		self.animation_root.as_deref()
	}
	pub fn restore_authored_animation(&mut self) {
		if !self.presentation_matrices.is_empty() {
			self.presentation_matrices = Arc::default();
		}
		for entry in &mut self.entries {
			entry.instance.restore_authored_animation();
		}
	}
	pub fn reset_animation_overrides(&mut self) {
		for entry in &mut self.entries {
			entry.instance.reset_animation_override();
		}
	}
	pub fn set_animation_pose(
		&mut self,
		key: &EntityKey,
		pose: Option<&engine_core::animation::AnimationPose>,
	) -> Result<(), String> {
		let id = self
			.entity_by_key(key)
			.ok_or("Animation preview entity no longer exists")?;
		let index = self.id_indices[&id];
		match pose {
			Some(pose) => self.entries[index].instance.set_animation_pose(pose, false),
			None => {
				self.entries[index].instance.reset_animation_override();
				Ok(())
			}
		}
	}
	pub fn synchronize_animation(
		&mut self,
		bank: &engine_core::animation::AnimationBank,
	) -> Result<(), String> {
		for (key, pose) in bank.poses() {
			let id = self
				.entity_by_key(key)
				.ok_or("Animation entity is missing from native scene")?;
			let index = self.id_indices[&id];
			self.entries[index]
				.instance
				.set_animation_pose(pose, true)?;
		}
		self.presentation_matrices = bank.visual_matrices_snapshot();
		Ok(())
	}

	pub fn camera_follow(&self) -> Option<&engine_core::game_camera::FollowCameraSettings> {
		self.camera_follow.as_ref()
	}
	pub fn set_camera_follow(
		&mut self,
		follow: Option<engine_core::game_camera::FollowCameraSettings>,
	) {
		if follow.is_some() {
			self.camera_first_person = None;
			self.camera_orbit = None;
		}
		self.camera_follow = follow;
		self.update_game_camera_rig();
	}
	pub fn camera_orbit(&self) -> Option<&engine_core::game_camera::OrbitCameraSettings> {
		self.camera_orbit.as_ref()
	}
	pub fn set_camera_orbit(
		&mut self,
		orbit: Option<engine_core::game_camera::OrbitCameraSettings>,
	) {
		if orbit.is_some() {
			self.camera_first_person = None;
			self.camera_follow = None;
		}
		self.camera_orbit = orbit;
		self.update_game_camera_rig();
	}
	pub fn camera_first_person(&self) -> Option<&FirstPersonCameraSettings> {
		self.camera_first_person.as_ref()
	}
	pub fn set_camera_first_person(&mut self, settings: Option<FirstPersonCameraSettings>) {
		if settings.is_some() {
			self.camera_follow = None;
			self.camera_orbit = None;
		}
		self.camera_first_person = settings;
		self.update_game_camera_rig();
	}
	fn update_game_camera_rig(&mut self) {
		if let Some(id) = self
			.default_game_camera
			.as_ref()
			.and_then(|key| self.entity_by_key(key))
			&& let Some(camera) = &mut self.entries[self.id_indices[&id]].camera
		{
			camera.settings.rig = if let Some(follow) = &self.camera_follow {
				CameraRig::Follow(follow.clone())
			} else if let Some(orbit) = &self.camera_orbit {
				CameraRig::Orbit(orbit.clone())
			} else if let Some(settings) = &self.camera_first_person {
				CameraRig::FirstPerson(settings.clone())
			} else {
				CameraRig::Fixed
			};
		}
	}
	pub(crate) fn synchronize_camera_settings(
		&mut self,
		camera: &CameraData,
		default: &Option<EntityKey>,
	) {
		self.camera_follow.clone_from(&camera.follow);
		self.camera_orbit.clone_from(&camera.orbit);
		self.camera_first_person.clone_from(&camera.first_person);
		self.default_game_camera.clone_from(default);
	}
	pub(crate) fn retain_entity(&self, id: EntityId) -> Result<RetainedEntity, String> {
		let index = self
			.id_indices
			.get(&id)
			.ok_or("Cannot retain a missing entity")?;
		Ok(RetainedEntity(self.entries[*index].clone()))
	}
	pub fn rename(&mut self, id: EntityId, name: impl Into<String>) -> Result<(), String> {
		let name = name.into();
		if name.trim().is_empty() || name.chars().any(char::is_control) {
			return Err("Entity name must contain visible text and no control characters".into());
		}
		let index = *self
			.id_indices
			.get(&id)
			.ok_or("Cannot rename a missing entity")?;
		self.entries[index].name = name;
		Ok(())
	}

	/// Compare authored content without allocating a second serialization each frame.
	pub fn matches_data(&self, data: &SceneData, camera: &Camera) -> bool {
		let saved_camera = &data.camera;
		self.bindings == data.bindings
			&& self.organization == data.organization
			&& self.environment == data.environment
			&& self.navigation == data.navigation
			&& self.lights == data.lights
			&& self.default_game_camera == data.default_game_camera
			&& self.camera_follow == data.camera.follow
			&& self.camera_orbit == data.camera.orbit
			&& self.camera_first_person == data.camera.first_person
			&& self.entries.len() == data.entities.len()
			&& self
				.entries
				.iter()
				.zip(&data.entities)
				.all(|(entry, saved)| {
					let transform = entry.instance.transform();
					entry.key.as_ref() == Some(&saved.key)
						&& entry.name == saved.name
						&& entry.asset_id == saved.asset_id
						&& entry.collision_enabled == saved.collision_enabled
						&& entry.model_path.as_deref() == Some(saved.model_path.as_str())
						&& transform.position == saved.transform.position
						&& transform.rotation == saved.transform.rotation
						&& transform.scale == saved.transform.scale
						&& entry.parent == saved.parent
						&& entry.material == saved.material
						&& entry.collider == saved.collider
						&& entry.mesh_index == saved.mesh_index
						&& entry.mesh_id == saved.mesh_id
						&& entry.renderable == saved.renderable
						&& entry.component_ids == saved.component_ids
						&& entry.native_behaviors == saved.native_behaviors
						&& entry.scripts == saved.scripts
						&& entry.linked_prefab == saved.linked_prefab
						&& entry.foliage_instance == saved.foliage_instance
						&& entry.biome_provenance == saved.biome_provenance
						&& entry.animation == saved.animation
						&& entry.animator == saved.animator
						&& entry.character_controller == saved.character_controller
						&& entry.interactable == saved.interactable
						&& entry.camera == saved.camera
						&& entry.player_controller == saved.player_controller
						&& entry.audio_source == saved.audio_source
						&& entry.sky == saved.sky
						&& entry.particle_emitter == saved.particle_emitter
						&& entry.terrain_tile == saved.terrain_tile
					&& entry.water_surface == saved.water_surface
				}) && camera.position == saved_camera.position
			&& camera.yaw == saved_camera.yaw
			&& camera.pitch == saved_camera.pitch
			&& camera.vertical_fov == saved_camera.vertical_fov
			&& camera.projection == saved_camera.projection
			&& camera.near == saved_camera.near_plane
			&& camera.far == saved_camera.far_plane
	}
	pub fn snapshot(&self, id: EntityId) -> Result<EntitySnapshot, String> {
		let index = *self
			.id_indices
			.get(&id)
			.ok_or_else(|| format!("Cannot snapshot missing entity {id:?}"))?;
		let mut entry = self.entries[index].clone();
		entry.visibility_assets = None;
		let bindings = self
			.bindings
			.iter()
			.filter(|(_, key)| entry.key.as_ref() == Some(*key))
			.map(|(name, key)| (name.clone(), key.clone()))
			.collect();
		Ok(EntitySnapshot {
			folder: entry
				.key
				.as_ref()
				.and_then(|key| self.organization.root_membership.get(key).cloned()),
			first_person_target_settings: self
				.camera_first_person
				.as_ref()
				.filter(|rig| Some(&rig.target) == entry.key.as_ref())
				.cloned()
				.map(Box::new),
			orbit_target_settings: self
				.camera_orbit
				.as_ref()
				.filter(|orbit| Some(&orbit.target) == entry.key.as_ref())
				.map(|orbit| Box::new(orbit.clone())),
			follow_target_settings: self
				.camera_follow
				.as_ref()
				.filter(|follow| Some(&follow.target) == entry.key.as_ref())
				.map(|follow| Box::new(follow.clone())),
			camera_rig_targets: entry.key.as_ref().map_or_else(Vec::new, |key| {
				self.entries
					.iter()
					.filter_map(|candidate| {
						let target = candidate.key.as_ref()?;
						let rig = &candidate.camera.as_ref()?.settings.rig;
						(target != key && rig.target() == Some(key))
							.then(|| (target.clone(), rig.clone()))
					})
					.collect()
			}),
			was_game_camera: entry.key.is_some() && entry.key == self.default_game_camera,
			was_active_sky: entry.key.is_some() && entry.key == self.environment.active_sky,
			entry,
			index,
			bindings,
		})
	}

	pub fn restore(&mut self, snapshot: &EntitySnapshot) -> Result<EntityId, String> {
		let entry = &snapshot.entry;
		if entry
			.player_controller
			.as_ref()
			.is_some_and(|controller| controller.enabled && controller.settings.local)
			&& self.entries.iter().any(|entry| {
				entry
					.player_controller
					.as_ref()
					.is_some_and(|controller| controller.enabled && controller.settings.local)
			}) {
			return Err(
				"Cannot restore a local Player while another Player Controller owns input".into(),
			);
		}
		if entry
			.parent
			.as_ref()
			.is_some_and(|parent| self.entity_by_key(parent).is_none())
		{
			return Err("Cannot restore an entity whose parent is missing".into());
		}
		if self.contains(entry.id)
			|| entry
				.key
				.as_ref()
				.is_some_and(|key| self.entity_by_key(key).is_some())
		{
			return Err("Cannot restore an entity whose ID or key is already in use".to_string());
		}
		for (name, key) in &snapshot.bindings {
			if self
				.bindings
				.get(name)
				.is_some_and(|existing| existing != key)
			{
				return Err(format!(
					"Cannot restore entity: binding {name:?} has another target"
				));
			}
		}
		if (snapshot.orbit_target_settings.is_some()
			|| snapshot.follow_target_settings.is_some()
			|| snapshot.first_person_target_settings.is_some())
			&& (self.camera_orbit.is_some()
				|| self.camera_follow.is_some()
				|| self.camera_first_person.is_some())
		{
			return Err("Cannot restore camera target: another camera rig is configured".into());
		}
		if snapshot.was_game_camera && self.default_game_camera.is_some() {
			return Err("Cannot restore Game Camera: another object is assigned".into());
		}
		if snapshot.was_active_sky && self.environment.active_sky.is_some() {
			return Err("Cannot restore Scene Sky: another object is assigned".into());
		}
		let rig_indices = snapshot
			.camera_rig_targets
			.iter()
			.map(|(key, _)| {
				let id = self
					.entity_by_key(key)
					.ok_or("Cannot restore camera rig: its owner is missing")?;
				if self.entries[self.id_indices[&id]]
					.camera
					.as_ref()
					.is_none_or(|camera| camera.settings.rig != CameraRig::Fixed)
				{
					return Err("Cannot restore camera rig: its owner changed");
				}
				Ok(id)
			})
			.collect::<Result<Vec<_>, _>>()?;
		if let Some(folder) = &snapshot.folder
			&& !self
				.organization
				.folders
				.iter()
				.any(|record| &record.id == folder)
		{
			return Err("Cannot restore an entity whose folder is missing".into());
		}
		let next_id = entry
			.id
			.0
			.checked_add(1)
			.ok_or("Scene entity IDs exhausted")?;
		let index = snapshot.index.min(self.entries.len());
		self.effects.take();
		self.entries.insert(index, entry.clone());
		self.prepared_mesh_visibility = None;
		self.track_light(entry.id, entry.light.is_some());
		if entry.instance.model().flowing_water() {
			self.flowing_water_objects.insert(entry.id);
		}
		for (position, entry) in self.entries.iter().enumerate().skip(index) {
			self.id_indices.insert(entry.id, position);
		}
		if let Some(key) = &entry.key {
			self.key_ids.insert(key.clone(), entry.id);
			if let Some(folder) = &snapshot.folder {
				self.organization
					.root_membership
					.insert(key.clone(), folder.clone());
			}
		}
		*self.world_cache.get_mut() = None;
		self.bindings.extend(snapshot.bindings.clone());
		if let Some(settings) = snapshot.first_person_target_settings.as_deref() {
			self.camera_first_person = Some(settings.clone());
		}
		if let Some(orbit) = snapshot.orbit_target_settings.as_deref() {
			self.camera_orbit = Some(orbit.clone());
		}
		if let Some(follow) = snapshot.follow_target_settings.as_deref() {
			self.camera_follow = Some(follow.clone());
		}
		if snapshot.was_game_camera {
			self.default_game_camera.clone_from(&entry.key);
		}
		if snapshot.was_active_sky {
			self.environment.active_sky.clone_from(&entry.key);
		}
		for (id, (_, rig)) in rig_indices.into_iter().zip(&snapshot.camera_rig_targets) {
			self.entries[self.id_indices[&id]]
				.camera
				.as_mut()
				.expect("checked camera owner")
				.settings
				.rig
				.clone_from(rig);
		}
		self.authored_children = None;
		self.next_id = self.next_id.max(next_id);
		Ok(entry.id)
	}

	pub fn spawn(&mut self, instance: ModelInstance) -> EntityId {
		self.spawn_named("entity", instance)
	}

	pub fn name(&self, id: EntityId) -> Option<&str> {
		let name = self.entries.get(*self.id_indices.get(&id)?)?.name.as_str();
		Some(name)
	}

	pub fn spawn_named(&mut self, name: impl Into<String>, instance: ModelInstance) -> EntityId {
		self.spawn_entry(None, name.into(), None, instance)
	}

	pub fn spawn_model(
		&mut self,
		name: impl Into<String>,
		model_path: impl Into<String>,
		instance: ModelInstance,
	) -> EntityId {
		self.spawn_entry(None, name.into(), Some(model_path.into()), instance)
	}

	pub fn spawn_keyed_model(
		&mut self,
		key: EntityKey,
		name: impl Into<String>,
		model_path: impl Into<String>,
		instance: ModelInstance,
	) -> Result<EntityId, String> {
		key.validate()?;
		if self.entity_by_key(&key).is_some() {
			return Err(format!("Duplicate entity key {:?}", key.as_str()));
		}
		Ok(self.spawn_entry(Some(key), name.into(), Some(model_path.into()), instance))
	}

	pub fn key(&self, id: EntityId) -> Option<&EntityKey> {
		self.entries.get(*self.id_indices.get(&id)?)?.key.as_ref()
	}

	pub fn entity_by_key(&self, key: &EntityKey) -> Option<EntityId> {
		self.key_ids.get(key).copied()
	}

	pub fn set_binding(&mut self, name: impl Into<String>, id: EntityId) -> Result<(), String> {
		let name = name.into();
		if name.trim().is_empty() {
			return Err("Binding name cannot be empty or whitespace".to_string());
		}
		let key = self
			.key(id)
			.ok_or_else(|| {
				format!("Cannot bind {name:?}: entity {id:?} is missing or has no persistent key")
			})?
			.clone();
		self.bindings.insert(name, key);
		Ok(())
	}

	pub fn binding(&self, name: &str) -> Option<EntityId> {
		self.entity_by_key(self.bindings.get(name)?)
	}

	fn spawn_entry(
		&mut self,
		key: Option<EntityKey>,
		name: String,
		model_path: Option<String>,
		instance: ModelInstance,
	) -> EntityId {
		let id = EntityId(self.next_id);

		self.next_id = self
			.next_id
			.checked_add(1)
			.expect("scene entity IDs exhausted");

		self.id_indices.insert(id, self.entries.len());
		if let Some(key) = &key {
			self.key_ids.insert(key.clone(), id);
		}
		*self.world_cache.get_mut() = None;
		self.prepared_mesh_visibility = None;
		if instance.model().flowing_water() {
			self.flowing_water_objects.insert(id);
		}
		self.effects.take();
		self.entries.push(SceneEntry {
			id,
			key,
			name,
			model_path,
			asset_id: None,
			active: true,
			collision_enabled: true,
			instance,
			parent: None,
			material: None,
			shared_surface: None,
			effect: None,
			collider: None,
			mesh_index: None,
			mesh_id: None,
			visibility_assets: None,
			renderable: true,
			component_ids: BTreeMap::new(),
			native_behaviors: Vec::new(),
			scripts: Vec::new(),
			linked_prefab: None,
			foliage_instance: None,
			biome_provenance: None,
			animation: None,
			animator: None,
			interactable: None,
			character_controller: None,
			camera: None,
			player_controller: None,
			audio_source: None,
			sky: None,
			light: None,
			particle_emitter: None,
			terrain_tile: None,
		water_surface: None,
		});
		self.authored_children = None;

		id
	}

	pub fn get_mut(&mut self, id: EntityId) -> Option<&mut ModelInstance> {
		let index = *self.id_indices.get(&id)?;
		*self.world_cache.get_mut() = None;
		self.entries.get_mut(index).map(|entry| &mut entry.instance)
	}

	pub fn remove(&mut self, id: EntityId) -> Option<ModelInstance> {
		let index = *self.id_indices.get(&id)?;
		// The legacy single-entity operation cannot orphan children. The document
		// command facade owns atomic subtree deletion and its undo record.
		if let Some(key) = &self.entries[index].key
			&& self
				.entries
				.iter()
				.any(|entry| entry.parent.as_ref() == Some(key))
		{
			return None;
		}
		self.effects.take();
		let entry = self.entries.remove(index);
		self.light_objects.remove(&id);
		self.flowing_water_objects.remove(&id);
		self.authored_children = None;
		self.id_indices.remove(&id);
		for (position, entry) in self.entries.iter().enumerate().skip(index) {
			self.id_indices.insert(entry.id, position);
		}
		*self.world_cache.get_mut() = None;
		if let Some(key) = entry.key.as_ref() {
			self.key_ids.remove(key);
			self.bindings.retain(|_, target| target != key);
			self.organization.root_membership.remove(key);
			if self
				.camera_first_person
				.as_ref()
				.is_some_and(|rig| &rig.target == key)
			{
				self.camera_first_person = None;
			}
			if self
				.camera_orbit
				.as_ref()
				.is_some_and(|orbit| &orbit.target == key)
			{
				self.camera_orbit = None;
			}
			if self
				.camera_follow
				.as_ref()
				.is_some_and(|follow| &follow.target == key)
			{
				self.camera_follow = None;
			}
			if self.default_game_camera.as_ref() == Some(key) {
				self.default_game_camera = None;
			}
			if self.environment.active_sky.as_ref() == Some(key) {
				self.environment.active_sky = None;
			}
			for camera in self
				.entries
				.iter_mut()
				.filter_map(|entry| entry.camera.as_mut())
			{
				if camera.settings.rig.target() == Some(key) {
					camera.settings.rig = CameraRig::Fixed;
				}
			}
		}

		Some(entry.instance)
	}

	pub fn instances(&self) -> impl Iterator<Item = &ModelInstance> {
		self.entries.iter().map(|entry| &entry.instance)
	}

	pub fn to_data(&self, camera: &Camera) -> Result<SceneData, String> {
		let mut entities = Vec::with_capacity(self.entries.len());

		for (index, entry) in self.entries.iter().enumerate() {
			let model_path = entry.model_path.as_ref().ok_or_else(|| {
				format!(
					"entity {index} ({:?}): cannot save without a source model path",
					entry.name
				)
			})?;
			let transform = entry.instance.transform();

			let key = entry.key.as_ref().ok_or_else(|| {
				format!(
					"entity {index} ({:?}): cannot save without a persistent key",
					entry.name
				)
			})?;

			entities.push(EntityData {
				key: key.clone(),
				name: entry.name.clone(),
				active: entry.active,
				model_path: model_path.clone(),
				asset_id: entry.asset_id.clone(),
				collision_enabled: entry.collision_enabled,
				transform: TransformData {
					position: transform.position,
					rotation: transform.rotation,
					scale: transform.scale,
				},
				parent: entry.parent.clone(),
				material: entry.material.clone(),
				collider: entry.collider.clone(),
				mesh_index: entry.mesh_index,
				mesh_id: entry.mesh_id.clone(),
				renderable: entry.renderable,
				component_ids: entry.component_ids.clone(),
				native_behaviors: entry.native_behaviors.clone(),
				scripts: entry.scripts.clone(),
				linked_prefab: entry.linked_prefab.clone(),
				foliage_instance: entry.foliage_instance,
				biome_provenance: entry.biome_provenance.clone(),
				animation: entry.animation.clone(),
				animator: entry.animator.clone(),
				interactable: entry.interactable.clone(),
				character_controller: entry.character_controller.clone(),
				camera: entry.camera.clone(),
				player_controller: entry.player_controller.clone(),
				audio_source: entry.audio_source.clone(),
				sky: entry.sky.clone(),
				light: entry.light.clone(),
				particle_emitter: entry.particle_emitter.clone(),
				terrain_tile: entry.terrain_tile.clone(),
				water_surface: entry.water_surface.clone(),
			});
		}

		let mut data = SceneData {
			schema_version: CURRENT_SCHEMA_VERSION,
			organization: self.organization.clone(),
			environment: self.environment.clone(),
			navigation: self.navigation.clone(),
			default_game_camera: self.default_game_camera.clone(),
			bindings: self.bindings.clone(),
			entities,
			camera: CameraData {
				follow: self.camera_follow.clone(),
				orbit: self.camera_orbit.clone(),
				first_person: self.camera_first_person.clone(),
				position: camera.position,
				yaw: camera.yaw,
				pitch: camera.pitch,
				vertical_fov: camera.vertical_fov,
				projection: camera.projection,
				near_plane: camera.near,
				far_plane: camera.far,
			},
			lights: self.lights.clone(),
		};
		data.validate()?;
		data.camera = data.authored_game_camera()?;
		Ok(data)
	}

	pub fn get(&self, id: EntityId) -> Option<&ModelInstance> {
		self.entries
			.get(*self.id_indices.get(&id)?)
			.map(|entry| &entry.instance)
	}

	pub fn contains(&self, id: EntityId) -> bool {
		self.id_indices.contains_key(&id)
	}

	/// Editor picking must use the same authored visibility as scene submission.
	pub fn is_renderable(&self, id: EntityId) -> bool {
		self.id_indices
			.get(&id)
			.is_some_and(|&index| self.entries[index].is_renderable())
	}

	/// Prepared native model resources available to runtime visibility actions.
	/// Missing invisible authoring markers are deliberately excluded.
	pub fn visibility_capabilities(&self) -> HashSet<EntityKey> {
		self.entries
			.iter()
			.filter(|entry| !entry.instance.model().parts().is_empty())
			.filter_map(|entry| entry.key.clone())
			.collect()
	}

	pub fn entity_ids(&self) -> impl ExactSizeIterator<Item = EntityId> + DoubleEndedIterator + '_ {
		self.entries.iter().map(|entry| entry.id)
	}

	pub fn model_path(&self, id: EntityId) -> Option<&str> {
		self.entries
			.get(*self.id_indices.get(&id)?)?
			.model_path
			.as_deref()
	}

	pub fn spawn_persistent_model(
		&mut self,
		name: impl Into<String>,
		model_path: impl Into<String>,
		instance: ModelInstance,
	) -> Result<EntityId, String> {
		instance.transform().validate()?;
		let key = loop {
			let key = EntityKey::generate();
			if self.entity_by_key(&key).is_none() {
				break key;
			}
		};
		self.spawn_keyed_model(key, name, model_path, instance)
	}

	pub fn duplicate(&mut self, source: EntityId, offset: [f32; 3]) -> Result<EntityId, String> {
		let mut instance = self
			.get(source)
			.cloned()
			.ok_or_else(|| format!("Cannot duplicate {source:?}: entity is missing"))?;

		let source_name = self
			.name(source)
			.ok_or_else(|| format!("Cannot duplicate {source:?}: entity is missing"))?;
		let name = format!("{source_name} Copy");

		let model_path = self
			.model_path(source)
			.ok_or_else(|| format!("Cannot duplicate {source:?}: source has no model path"))?
			.to_owned();

		{
			let transform = instance.transform_mut();

			for (position, amount) in transform.position.iter_mut().zip(offset) {
				*position += amount;
			}

			transform.validate()?;
		}

		let source_metadata = self
			.entries
			.get(
				*self
					.id_indices
					.get(&source)
					.ok_or("Source entity is missing")?,
			)
			.cloned()
			.ok_or("Source entity is missing")?;
		if source_metadata.linked_prefab.is_some()
			|| source_metadata.key.as_ref().is_some_and(|key| {
				self.entries
					.iter()
					.filter_map(|entry| entry.linked_prefab.as_ref())
					.any(|link| link.entity_map.values().any(|member| member == key))
			}) {
			return Err("Duplicate linked assemblies through EditorSession or Unpack first".into());
		}
		let id = self.spawn_persistent_model(name, model_path, instance)?;
		let entry = self
			.entries
			.get_mut(*self.id_indices.get(&id).ok_or("New entity is missing")?)
			.ok_or("New entity is missing")?;
		entry.asset_id = source_metadata.asset_id;
		entry.collision_enabled = source_metadata.collision_enabled;
		entry.parent = source_metadata.parent;
		entry.material = source_metadata.material;
		entry.shared_surface = source_metadata.shared_surface;
		entry.effect = source_metadata.effect;
		entry.collider = source_metadata.collider;
		entry.mesh_index = source_metadata.mesh_index;
		entry.mesh_id = source_metadata.mesh_id;
		entry.renderable = source_metadata.renderable;
		entry.component_ids = source_metadata.component_ids;
		entry.native_behaviors = source_metadata.native_behaviors;
		entry.scripts = source_metadata.scripts;
		if let (Some(old), Some(new)) = (source_metadata.key, entry.key.clone()) {
			let remap = HashMap::from([(old, new)]);
			for component in &mut entry.native_behaviors {
				component.behavior.remap_entity_references(&remap);
			}
			for component in &mut entry.scripts {
				component.settings.remap_entities(&remap);
			}
		}
		entry.linked_prefab = source_metadata.linked_prefab;
		entry.foliage_instance = source_metadata.foliage_instance;
		entry.biome_provenance = source_metadata.biome_provenance;
		entry.animation = source_metadata.animation;
		entry.animator = source_metadata.animator;
		entry.character_controller = source_metadata.character_controller;
		entry.interactable = source_metadata.interactable;
		entry.camera = source_metadata.camera;
		entry.player_controller = source_metadata.player_controller;
		entry.audio_source = source_metadata.audio_source;
		entry.sky = source_metadata.sky;
		entry.light = source_metadata.light;
		entry.particle_emitter = source_metadata.particle_emitter;
		if let Some(controller) = &mut entry.player_controller {
			controller.settings.local = false;
		}
		let has_light = entry.light.is_some();
		self.track_light(id, has_light);
		Ok(id)
	}

	/// Install already-validated document metadata while assembling a scene.
	pub(crate) fn prepare_surface(&mut self, id: EntityId, library: &engine_core::material::definition::MaterialLibrary) -> Result<(), String> {
		let entry = &mut self.entries[*self.id_indices.get(&id).ok_or("Entity is missing")?];
		if let Some(binding) = entry.material.as_ref().and_then(|material| material.binding.as_ref()) {
			let definition = library.get(&binding.asset_id).ok_or("Missing material asset")?;
			use engine_core::material::definition::{MaterialValue, SATURATION_MASK, SATURATION_SPHERE, apply_surface};
			let (parameters, program) = definition.resolve_surface(binding)?;
			let (color, saturation) = apply_surface(&parameters, [1.0; 4], None);
			let mask = match parameters.get(SATURATION_MASK) {
				Some(MaterialValue::Float(weight)) => *weight,
				_ => 0.0,
			};
			let sphere = match parameters.get(SATURATION_SPHERE) {
				Some(MaterialValue::Vector3(values)) => Some(*values),
				_ => None,
			};
			use engine_core::material::definition::{REFLECTION_PROBE, PLANAR_REFLECTION};
			let probe = match parameters.get(REFLECTION_PROBE) {
				Some(MaterialValue::Vector4(v)) if v[3] > 0. => Some(*v),
				_ => None,
			};
			let planar = match parameters.get(PLANAR_REFLECTION) {
				Some(MaterialValue::Float(value)) => *value,
				_ => 0.,
			};
			entry.effect = program.map(|compiled| Arc::new(compiled.words()));
			self.effects.take();
			entry.shared_surface = Some(SharedSurface {
				controls: engine_core::material::MaterialOverrides::from_parameters(&parameters),
				color, saturation, mask, sphere, probe, planar,
			});
		}
		Ok(())
	}

	pub fn set_entity_metadata(&mut self, id: EntityId, data: &EntityData) -> Result<(), String> {
		let entry = self
			.entries
			.get_mut(*self.id_indices.get(&id).ok_or("Entity is missing")?)
			.ok_or("Entity is missing")?;
		if entry.key.as_ref() != Some(&data.key) {
			return Err("Entity metadata key does not match its persistent identity".into());
		}
		entry.asset_id.clone_from(&data.asset_id);
		entry.parent.clone_from(&data.parent);
		if data.parent.is_some() {
			self.organization.root_membership.remove(&data.key);
		}
		entry.mesh_index = data.mesh_index;
		entry.mesh_id.clone_from(&data.mesh_id);
		self.prepared_mesh_visibility = None;
		entry.apply_document_properties(data);
		self.track_light(id, data.light.is_some());
		self.authored_children = None;
		*self.world_cache.get_mut() = None;
		Ok(())
	}

	pub fn asset_ref(&self, id: EntityId) -> Option<engine_core::asset_registry::AssetRef> {
		let entry = self.entries.get(*self.id_indices.get(&id)?)?;
		Some(engine_core::asset_registry::AssetRef {
			path: entry.model_path.clone()?,
			asset_id: entry.asset_id.clone(),
			mesh_index: entry.mesh_index,
			mesh_id: entry.mesh_id.clone(),
		})
	}

	fn track_light(&mut self, id: EntityId, present: bool) {
		if present {
			self.light_objects.insert(id);
		} else {
			self.light_objects.remove(&id);
		}
	}

	pub fn has_light_objects(&self) -> bool {
		!self.light_objects.is_empty()
	}

	/// Whether this native scene presents any active water with nonzero flow.
	pub fn has_flowing_water(&self) -> bool {
		self.flowing_water_objects.iter().any(|id| {
			self.id_indices.get(id).is_some_and(|&index| {
				let entry = &self.entries[index];
				entry.active && entry.water_surface.as_ref().is_some_and(|water| water.enabled)
			})
		})
	}

	pub fn lights(&self) -> &[LightData] {
		&self.lights
	}
	pub fn set_lights(&mut self, lights: Vec<LightData>) {
		self.lights = lights;
	}

	pub(crate) fn set_organization(&mut self, organization: &SceneOrganization) {
		self.organization.clone_from(organization);
	}

	pub(crate) fn set_environment(&mut self, environment: &SceneEnvironment) {
		self.environment.clone_from(environment);
	}

	pub(crate) fn set_navigation(
		&mut self,
		navigation: &Option<engine_core::npc_navigation::SceneNavigation>,
	) {
		self.navigation.clone_from(navigation);
	}

	pub fn world_matrices(&self) -> Result<Vec<glam::Mat4>, String> {
		Ok(self.cached_world_matrices()?.clone())
	}

	fn cached_world_matrices(&self) -> Result<Ref<'_, Vec<glam::Mat4>>, String> {
		if self.world_cache.borrow().is_none() {
			let local: Vec<_> = self
				.entries
				.iter()
				.map(|entry| entry.instance.transform().matrix())
				.collect();
			let keys: Vec<_> = self
				.entries
				.iter()
				.map(|entry| entry.key.as_ref())
				.collect();
			let parents: Vec<_> = self
				.entries
				.iter()
				.map(|entry| entry.parent.as_ref())
				.collect();
			*self.world_cache.borrow_mut() = Some(resolve_world_matrices(&local, &keys, &parents)?);
		}
		Ok(Ref::map(self.world_cache.borrow(), |cache| {
			cache.as_ref().expect("World cache was initialized")
		}))
	}

	pub fn world_matrix(&self, id: EntityId) -> Result<glam::Mat4, String> {
		let index = *self.id_indices.get(&id).ok_or("Entity is missing")?;
		Ok(self.cached_world_matrices()?[index])
	}

	pub fn world_bounds(&self, id: EntityId) -> Result<Option<crate::Bounds3>, String> {
		let instance = self.get(id).ok_or("Entity is missing")?;
		instance
			.animation_bounds()
			.or_else(|| instance.model().bounds())
			.map(|bounds| bounds.transformed(self.world_matrix(id)?))
			.transpose()
	}

	pub fn parent(&self, id: EntityId) -> Option<&EntityKey> {
		self.entries
			.get(*self.id_indices.get(&id)?)?
			.parent
			.as_ref()
	}

	pub fn collider(&self, id: EntityId) -> Option<&ColliderData> {
		self.entries
			.get(*self.id_indices.get(&id)?)?
			.collider
			.as_ref()
	}
}

pub(crate) fn validate_animation_placements(
	data: &SceneData,
	matrices: &[glam::Mat4],
) -> Result<(), String> {
	for (entity, matrix) in data.entities.iter().zip(matrices) {
		if entity.animation.is_some() {
			validate_animation_placement(&entity.name, *matrix)?;
		}
	}
	Ok(())
}
fn validate_animation_placement(name: &str, matrix: glam::Mat4) -> Result<(), String> {
	engine_core::animation::checked_similarity_inverse(matrix)
		.map(|_| ())
		.map_err(|error| {
			format!(
				"Animated entity {name:?} needs positive uniform world scale and no reflection/shear: {error}"
			)
		})
}

#[cfg(test)]
#[path = "../tests/unit/scene.rs"]
mod tests;
