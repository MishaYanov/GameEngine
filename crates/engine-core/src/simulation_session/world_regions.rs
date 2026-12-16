//! Additive transactions preserve the live world and its existing owners.
mod loop_phase;
mod movement;
mod state;
pub(crate) use movement::RegionMovementGuard;
pub use state::WorldRegionState;
use state::{RegionDelta, RegionObjectState, RegionStateView, region_save_version};

use super::{SimulationSession, input::InputFrame};
use crate::{
	EntityKey, SceneData,
	animation::{AnimationBank, PreparedAnimationBindings},
	collision::CollisionWorld,
	project::WorldRegion,
	runtime_lifecycle::RuntimeLifecycle,
	scene_catalog::SceneId,
	scene_data::EntityData,
	world::{RuntimeWorld, WorldChange},
};
use glam::Vec3;
use loop_phase::LoopPhase;
use std::{
	collections::{BTreeMap, HashSet},
	sync::Arc,
};

pub struct PreparedRegionChange {
	source: Arc<SceneData>,
	world_id: String,
	topology_revision: u64,
	state_revision: u64,
	tick: u64,
	scene_id: SceneId,
	document: Arc<SceneData>,
	world: RuntimeWorld,
	materials: crate::material::definition::MaterialLibrary,
	collisions: CollisionWorld,
	lifecycle: RuntimeLifecycle,
	animation: Option<PreparedRegionAnimation>,
	animation_phase_restarts: Vec<EntityKey>,
	change: RegionChange,
	added_start: usize,
	removed: Vec<EntityKey>,
	visible: Option<HashSet<EntityKey>>,
}

impl PreparedRegionChange {
	pub fn scene_id(&self) -> &SceneId {
		&self.scene_id
	}

	pub fn document(&self) -> &Arc<SceneData> {
		&self.document
	}

	pub fn added_entities(&self) -> &[EntityData] {
		&self.document.entities[self.added_start..]
	}

	pub fn removed_entities(&self) -> &[EntityKey] {
		&self.removed
	}

	/// The staged bank keeps surviving poses and supplies each incoming loop's first pose.
	/// Static changes that leave the bank intact return `None`.
	pub fn animations(&self) -> Option<&AnimationBank> {
		self.animation.as_ref().map(|animation| &animation.bank)
	}

	pub fn animation_bindings(&self) -> Option<&PreparedAnimationBindings> {
		self.animation.as_ref().map(|animation| &animation.bindings)
	}

	/// Saved phases discarded after a loop changes or becomes inactive. A replacement starts at zero.
	pub fn animation_phase_restarts(&self) -> &[EntityKey] {
		&self.animation_phase_restarts
	}

	pub fn retiring_loop_ticks(&self) -> impl Iterator<Item = (&EntityKey, u64)> {
		let phases = match &self.change {
			RegionChange::Attach(_) => None,
			RegionChange::Detach(delta) => Some(&delta.loop_phases),
		};
		phases
			.into_iter()
			.flatten()
			.map(|(key, phase)| (key, phase.elapsed_ticks()))
	}

	pub fn set_visibility_capabilities(
		&mut self,
		mut available: HashSet<EntityKey>,
	) -> Result<(), String> {
		if available
			.iter()
			.any(|key| self.world.entity_index(key).is_none())
		{
			return Err("Region visibility capabilities contain a foreign entity".into());
		}
		let added: HashSet<_> = self
			.added_entities()
			.iter()
			.map(|entity| &entity.key)
			.collect();
		available.retain(|key| added.contains(key));
		self.visible = Some(available);
		Ok(())
	}
}

struct PreparedRegionAnimation {
	bank: AnimationBank,
	bindings: PreparedAnimationBindings,
}

#[derive(Default)]
pub(super) struct WorldRegions {
	resident: BTreeMap<String, ResidentRegion>,
	saved: BTreeMap<String, RegionDelta>,
	state_revision: u64,
	pub(super) requested: HashSet<SceneId>,
}

impl WorldRegions {
	pub(super) fn owns(&self, primary: &SceneId, scene: &SceneId, key: &EntityKey) -> bool {
		if scene == primary {
			!self.resident.values().any(|region| region.originals.contains_key(key))
		} else {
			self.resident.get(scene.as_str()).is_some_and(|region| region.originals.contains_key(key))
		}
	}
}

struct ResidentRegion {
	scene: SceneId,
	originals: BTreeMap<EntityKey, RegionObjectState>,
}

impl ResidentRegion {
	fn current_delta(
		&self,
		world: &RuntimeWorld,
		animations: &AnimationBank,
	) -> Result<RegionDelta, String> {
		let mut objects = BTreeMap::new();
		let mut loop_phases = BTreeMap::new();
		for (key, original) in &self.originals {
			let index = world
				.entity_index(key)
				.ok_or("Resident region entity is missing")?;
			let entity = &world.data().entities[index];
			let current = RegionObjectState::from_entity(entity);
			if &current != original {
				objects.insert(key.clone(), current);
			}
			if let Some(component) = &entity.animation {
				let pose = animations
					.region_loop_pose(key)
					.ok_or("Resident region animation is missing")?;
				if pose.elapsed_ticks != 0 {
					loop_phases.insert(
						key.clone(),
						LoopPhase::capture(component, &pose.asset, pose.elapsed_ticks)?,
					);
				}
			}
		}
		Ok(RegionDelta {
			scene: self.scene.clone(),
			objects,
			loop_phases,
		})
	}
}

enum RegionChange {
	Attach(ResidentRegion),
	Detach(RegionDelta),
}

impl SimulationSession {
	pub fn requested_regions(&self) -> &HashSet<SceneId> {
		&self.regions.requested
	}

	/// Resolve a scene-qualified reference only while its scene owns a live object.
	pub fn scene_entity_handle(
		&self,
		scene_id: &SceneId,
		key: &EntityKey,
	) -> Option<crate::runtime_lifecycle::RuntimeEntityHandle> {
		self.regions.owns(&self.scene_id, scene_id, key).then(|| self.runtime_handle(key)).flatten()
	}

	pub fn region_streaming_focus(&self) -> Option<[f32; 3]> {
		self.streaming_focus().or_else(|| {
			self.project.regions_for(&self.scene_id)
				.any(|region| self.project.has_region_control(&region.scene))
				.then(|| self.camera().position)
		})
	}

	pub(super) fn stage_region_controls(
		&self,
		input: &InputFrame,
		staged: &mut Option<HashSet<SceneId>>,
	) {
		for control in &self.project.region_controls {
			let unload = input.action_pressed(&control.unload_action);
			let load = input.action_pressed(&control.load_action);
			if !(unload || load) || self.region_spec(&control.scene).is_err() {
				continue;
			}
			let requests = staged.get_or_insert_with(|| self.regions.requested.clone());
			if unload {
				requests.remove(&control.scene);
			} else {
				requests.insert(control.scene.clone());
			}
		}
	}

	pub fn resident_regions(&self) -> Vec<SceneId> {
		self.regions
			.resident
			.values()
			.map(|region| region.scene.clone())
			.collect()
	}

	/// Prefer the possessed actor. Legacy controlled scenes use their first
	/// authored movement target until they configure local possession.
	pub fn streaming_focus(&self) -> Option<[f32; 3]> {
		let key = if self.possession.managed {
			&self.local_player()?.key
		} else {
			self.controlled_targets.first()?
		};
		self.region_entity_position(key)
	}

	pub fn prepare_region_attach(
		&self,
		scene_id: &SceneId,
		region: Arc<SceneData>,
	) -> Result<PreparedRegionChange, String> {
		self.prepare_region_attach_using(scene_id, region, |document| {
			if document
				.entities
				.iter()
				.any(|entity| entity.animation.is_some())
			{
				let resolver = self
					.animation_resolver
					.as_ref()
					.ok_or("Streamed animation assets have no resolver")?;
				resolver(document)
			} else {
				Ok(PreparedAnimationBindings::new())
			}
		})
	}

	/// Use incoming animation assets prepared by the region loader. Live region/revision
	/// ownership and settings are checked again before any pose or residency publication.
	pub fn prepare_region_attach_with_animation_bindings(
		&self,
		scene_id: &SceneId,
		region: Arc<SceneData>,
		mut bindings: PreparedAnimationBindings,
	) -> Result<PreparedRegionChange, String> {
		self.prepare_region_attach_using(scene_id, region, |document| {
			// Projected activation can also deactivate descendants of a disabled parent.
			for entity in &document.entities {
				if !entity.active {
					bindings.remove(&entity.key);
				}
			}
			Ok(bindings)
		})
	}

	fn prepare_region_attach_using(
		&self,
		scene_id: &SceneId,
		mut region: Arc<SceneData>,
		resolve: impl FnOnce(&SceneData) -> Result<PreparedAnimationBindings, String>,
	) -> Result<PreparedRegionChange, String> {
		self.region_spec(scene_id)?.validate_content(&region)?;
		if self.project.has_region_control(scene_id) && !self.regions.requested.contains(scene_id) {
			return Err("This additive scene has no active load request".into());
		}
		if self.regions.resident.contains_key(scene_id.as_str()) {
			return Err("Region is already resident".into());
		}
		if self.regions.resident.len()
			>= self.project.residency_for(&self.scene_id).resident_cells()
		{
			return Err("Resident region budget exceeded".into());
		}
		region.validate()?;
		if region.entities.iter().any(|entity| !entity.active) {
			Arc::make_mut(&mut region).project_runtime_activation();
		}

		let mut incoming = region.entities.clone();
		let mut originals = BTreeMap::new();
		for entity in &incoming {
			if self.world.entity_index(&entity.key).is_some() {
				return Err(format!(
					"Region entity {:?} already exists in the world",
					entity.key.as_str()
				));
			}
			originals.insert(entity.key.clone(), RegionObjectState::from_entity(entity));
		}
		if let Some(delta) = self.regions.saved.get(scene_id.as_str()) {
			if delta
				.objects
				.keys()
				.chain(delta.loop_phases.keys())
				.any(|key| !originals.contains_key(key))
			{
				return Err(
					"Saved region state refers to an entity missing from its authored region"
						.into(),
				);
			}
			for entity in &mut incoming {
				if let Some(value) = delta.objects.get(&entity.key) {
					value.apply(entity);
				}
			}
		}

		let bindings = resolve(&region)?;
		let mut document = self.world.data().clone();
		let added_start = document.entities.len();
		document.entities.extend(incoming);
		self.prepare_region_change(
			scene_id,
			document,
			added_start,
			Vec::new(),
			RegionChange::Attach(ResidentRegion {
				scene: scene_id.clone(),
				originals,
			}),
			bindings,
		)
	}

	/// Check whether any live actor or foreign child is keeping a resident region loaded.
	/// Preparation checks the same conditions before building the detach transaction.
	pub fn can_detach_region(&self, scene_id: &SceneId) -> bool {
		self.region_spec(scene_id)
			.is_ok_and(|spec| self.region_for_detach(spec).is_ok())
	}

	pub fn can_reclaim_region(&self, scene_id: &SceneId) -> bool {
		self.project.residency_for(&self.scene_id).is_configured()
			&& !self.project.has_region_control(scene_id)
			&& self
				.region_spec(scene_id)
				.is_ok_and(|spec| self.region_for_reclaim(spec).is_ok())
	}

	pub fn prepare_region_detach(
		&self,
		scene_id: &SceneId,
	) -> Result<PreparedRegionChange, String> {
		let spec = self.region_spec(scene_id)?;
		let region = self.region_for_detach(spec)?;
		self.prepare_region_retirement(spec, region)
	}

	/// Retire only a safely optional cell, outside the current preload distance,
	/// in a world with an explicit authored residency policy.
	pub fn prepare_region_reclaim(
		&self,
		scene_id: &SceneId,
	) -> Result<PreparedRegionChange, String> {
		if !self.project.residency_for(&self.scene_id).is_configured() {
			return Err("Early region retirement requires configured residency limits".into());
		}
		if self.project.has_region_control(scene_id) {
			return Err("An explicitly loaded region must be explicitly unloaded".into());
		}
		let spec = self.region_spec(scene_id)?;
		let region = self.region_for_reclaim(spec)?;
		self.prepare_region_retirement(spec, region)
	}

	fn prepare_region_retirement(
		&self,
		spec: &WorldRegion,
		region: &ResidentRegion,
	) -> Result<PreparedRegionChange, String> {
		let scene_id = &spec.scene;
		let keys: HashSet<_> = region.originals.keys().collect();
		let delta = region.current_delta(&self.world, &self.animations)?;
		let changes = self
			.regions
			.saved
			.values()
			.filter(|saved| &saved.scene != scene_id);
		RegionStateView::new(&self.scene_id, changes.chain(std::iter::once(&delta)))
			.check_serialized_budget()?;
		let mut document = self.world.data().clone();
		document
			.entities
			.retain(|entity| !keys.contains(&entity.key));
		document
			.organization
			.root_membership
			.retain(|key, _| !keys.contains(key));
		let added_start = document.entities.len();
		let removed = region.originals.keys().cloned().collect();
		self.prepare_region_change(
			scene_id,
			document,
			added_start,
			removed,
			RegionChange::Detach(delta),
			PreparedAnimationBindings::new(),
		)
	}

	pub fn commit_region_change(
		&mut self,
		prepared: PreparedRegionChange,
	) -> Result<WorldChange, String> {
		if prepared.world_id != self.lifecycle.world_id()
			|| prepared.topology_revision != self.lifecycle.topology_revision
			|| prepared.state_revision != self.regions.state_revision
			|| prepared.tick != self.tick
			|| !Arc::ptr_eq(&prepared.source, &self.world.document())
		{
			return Err("Prepared region belongs to a stale world, tick, or topology".into());
		}
		let added = prepared.added_entities();
		if self.visibility_capabilities.is_some()
			&& added.iter().any(|entity| {
				entity.active
					&& entity.renderable
					&& entity.has_mesh_component()
					&& prepared
						.visible
						.as_ref()
						.is_none_or(|available| !available.contains(&entity.key))
			}) {
			return Err("Prepare native render resources before admitting a region".into());
		}
		let changed_entities = added.iter().map(|entity| entity.key.clone()).collect();
		let removed_keys: HashSet<_> = prepared.removed.iter().cloned().collect();
		let id = prepared.scene_id.as_str().to_owned();
		match prepared.change {
			RegionChange::Attach(region) => {
				self.regions.resident.insert(id, region);
			}
			RegionChange::Detach(delta) => {
				self.regions.resident.remove(&id);
				if delta.is_empty() {
					self.regions.saved.remove(&id);
				} else {
					self.regions.saved.insert(id, delta);
				}
			}
		}
		if let Some(available) = &mut self.visibility_capabilities {
			available.retain(|key| !removed_keys.contains(key));
			available.extend(prepared.visible.into_iter().flatten());
		}
		self.triggers.remove_pairs_for(&removed_keys);
		self.materials.remove(&removed_keys, self.tick);
		self.materials.library = prepared.materials;
		self.world = prepared.world;
		self.collisions = prepared.collisions;
		self.lifecycle = prepared.lifecycle;
		if let Some(animation) = prepared.animation {
			self.animations = animation.bank;
			self.animation_bindings = animation.bindings;
		}
		self.camera_exclusions = None;
		self.triggers.structural_change(&self.world);
		Ok(WorldChange {
			changed_entities,
			removed_entities: prepared.removed,
			topology_changed: true,
			full_resync: true,
			..WorldChange::default()
		})
	}

	pub fn capture_region_state(&self) -> Result<WorldRegionState, String> {
		let mut deltas = self.regions.saved.clone();
		for (id, resident) in &self.regions.resident {
			deltas.insert(
				id.clone(),
				resident.current_delta(&self.world, &self.animations)?,
			);
		}
		let version = region_save_version(deltas.values());
		let state = WorldRegionState {
			version,
			world: self.scene_id.clone(),
			regions: deltas
				.into_values()
				.filter(|delta| !delta.is_empty())
				.collect(),
		};
		state.check_budget()?;
		Ok(state)
	}

	/// Restore saved changes before admitting any region in this world.
	pub fn restore_region_state(&mut self, state: WorldRegionState) -> Result<(), String> {
		if state.world != self.scene_id || !self.regions.resident.is_empty() {
			return Err(
				"Restore region state into its matching world before streaming starts".into(),
			);
		}
		state.check_budget()?;
		RegionStateView::new(&state.world, state.regions.iter()).check_serialized_budget()?;
		for delta in &state.regions {
			self.region_spec(&delta.scene)?;
		}
		let revision = self
			.regions
			.state_revision
			.checked_add(1)
			.ok_or("Region state counter exhausted")?;
		self.regions.saved = state
			.regions
			.into_iter()
			.map(|delta| (delta.scene.as_str().to_owned(), delta))
			.collect();
		self.regions.state_revision = revision;
		Ok(())
	}

	fn region_spec(&self, scene_id: &SceneId) -> Result<&WorldRegion, String> {
		self.project
			.regions_for(&self.scene_id)
			.find(|region| &region.scene == scene_id)
			.ok_or_else(|| {
				format!(
					"Region {:?} is not registered for this world",
					scene_id.as_str()
				)
			})
	}

	fn region_for_retirement(
		&self,
		spec: &WorldRegion,
		distance: f32,
	) -> Result<&ResidentRegion, &'static str> {
		let region = self
			.regions
			.resident
			.get(spec.scene.as_str())
			.ok_or("Region is not resident")?;
		if self
			.streaming_focus()
			.is_some_and(|position| spec.bounds.distance_to(position) <= distance)
			|| self
				.characters
				.keys()
				.filter_map(|key| self.region_entity_position(key))
				.any(|position| spec.bounds.distance_to(position) == 0.0)
		{
			return Err("Cannot retire a region while a gameplay actor needs it");
		}
		if self.world.data().entities.iter().any(|entity| {
			entity.parent.as_ref().is_some_and(|parent| {
				region.originals.contains_key(parent) && !region.originals.contains_key(&entity.key)
			})
		}) {
			return Err("Cannot retire a region that owns a foreign runtime child");
		}
		Ok(region)
	}

	fn region_for_reclaim(&self, spec: &WorldRegion) -> Result<&ResidentRegion, &'static str> {
		let region = self.region_for_retirement(spec, spec.preload_distance)?;
		self.require_unoccupied_region(spec)?;
		Ok(region)
	}

	fn region_for_detach(&self, spec: &WorldRegion) -> Result<&ResidentRegion, &'static str> {
		if self.project.has_region_control(&spec.scene) {
			if self.regions.requested.contains(&spec.scene) {
				return Err("This additive scene is still requested");
			}
			let region = self.region_for_retirement(spec, 0.0)?;
			self.require_unoccupied_region(spec)?;
			return Ok(region);
		}
		self.region_for_retirement(spec, spec.release_distance)
	}

	fn require_unoccupied_region(&self, spec: &WorldRegion) -> Result<(), &'static str> {
		let overlaps = |key: &EntityKey| {
			self.collisions.body_bounds(key).is_ok_and(|body| {
				(0..3).all(|axis| {
					body.min()[axis] <= spec.bounds.max[axis]
						&& body.max()[axis] >= spec.bounds.min[axis]
				})
			})
		};
		if self.characters.keys().any(overlaps) || self.controlled_targets.iter().any(overlaps) {
			return Err("Cannot retire a region while a gameplay collider overlaps it");
		}
		Ok(())
	}

	fn region_entity_position(&self, key: &EntityKey) -> Option<[f32; 3]> {
		let index = self.world.entity_index(key)?;
		let position = self.world.world_matrices()[index].transform_point3(Vec3::ZERO);
		(self.world.data().entities[index].active && position.is_finite())
			.then(|| position.to_array())
	}

	fn prepare_region_change(
		&self,
		scene_id: &SceneId,
		document: SceneData,
		added_start: usize,
		removed: Vec<EntityKey>,
		change: RegionChange,
		incoming_bindings: PreparedAnimationBindings,
	) -> Result<PreparedRegionChange, String> {
		if self.project.physics_layers.is_some() {
			crate::project::validate_required_physics_contacts(
				&document,
				&self.collisions.matrix(),
			)?;
		}
		let world = self.world.rebuild_runtime_document(Arc::new(document))?;
		let collisions = CollisionWorld::with_matrix(&world, self.collisions.matrix())?;
		let mut lifecycle = self.lifecycle.clone();
		let added = &world.data().entities[added_start..];
		match &change {
			RegionChange::Attach(_) => lifecycle.admit_region_entities(added)?,
			RegionChange::Detach(_) => lifecycle.removed(&removed.iter().cloned().collect())?,
		}
		let (animation, restarted) = self.prepare_region_animation(
			scene_id,
			&world,
			&lifecycle,
			added_start,
			&removed,
			incoming_bindings,
		)?;
		let materials = self.materials.resolver.as_ref()
			.map(|resolve| resolve(world.data())).transpose()?.unwrap_or_default();
		Ok(PreparedRegionChange {
			materials,
			source: self.world.document(),
			world_id: self.lifecycle.world_id().to_owned(),
			topology_revision: self.lifecycle.topology_revision,
			state_revision: self.regions.state_revision,
			tick: self.tick,
			scene_id: scene_id.clone(),
			document: world.document(),
			world,
			collisions,
			lifecycle,
			animation,
			animation_phase_restarts: restarted,
			change,
			added_start,
			removed,
			visible: None,
		})
	}
}
