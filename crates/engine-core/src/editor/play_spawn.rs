//! Prepare a one-off Play start from a validated point in the scene.
use super::*;
use crate::{
	character_controller::validate_character_body,
	collision::{CollisionWorld, InteractionMatrix},
	game_camera::CameraRig,
	scene_data::ColliderData,
	world::RuntimeWorld,
};
use glam::Vec3;

const PROBE_ABOVE_GROUND_METRES: f32 = 0.12;
const PROBE_DEPTH_METRES: f32 = 2.25;
const MAX_SPAWN_CELL_DOCUMENTS: usize = 8;

pub(super) struct GroundedPlayer {
	pub(super) position: Vec3,
	regions: Vec<(SceneId, Arc<SceneData>)>,
}

impl EditorSession {
	pub(crate) fn start_play_from_here(
		&mut self,
		world: SceneId,
		position: [f32; 3],
		heading_radians: Option<f32>,
	) -> Result<(), String> {
		self.require_edit()?;
		self.require_no_transaction()?;
		if self.playtest_is_armed() {
			return Err("Playtest recording starts from the authored entry. Clear the recording to Play From Here.".into());
		}
		self.ensure_revision_capacity()?;
		let point = Vec3::from_array(position);
		if !point.is_finite() || heading_radians.is_some_and(|heading| !heading.is_finite()) {
			return Err("The Play start point and heading must be finite".into());
		}
		let expected_world = self
			.project
			.world_regions
			.iter()
			.find(|region| region.scene == self.active_scene_id)
			.map_or(&self.active_scene_id, |region| &region.world);
		if &world != expected_world {
			return Err("Choose a point in the open scene or its persistent world".into());
		}
		let mut document = self.scene_document(&world)?;
		let regions = self.place_player_on_ground(&world, &mut document, point, heading_radians)?;
		let mut run = self.prepare_play(world, document)?;
		for (id, region) in regions {
			let prepared = run.active().prepare_region_attach(&id, region)?;
			run.active_mut().commit_region_change(prepared)?;
		}
		self.install_play(run);
		Ok(())
	}

	/// Position the player in a detached document. Both persistent setup and one-off
	/// Play starts must check the same collision, terrain and streamed region data.
	pub(super) fn place_player_on_ground(
		&self,
		world: &SceneId,
		document: &mut Arc<SceneData>,
		point: Vec3,
		heading_radians: Option<f32>,
	) -> Result<Vec<(SceneId, Arc<SceneData>)>, String> {
		let grounded = self.probe_player_ground(world, document, point)?;
		let document_mut = Arc::make_mut(document);
		let player = document_mut
			.entities
			.iter_mut()
			.find(|entity| entity.is_local_player())
			.ok_or("The local player disappeared")?;
		player.transform.position = grounded.position.to_array();
		apply_spawn_heading(document_mut, heading_radians);
		Ok(grounded.regions)
	}

	/// Readiness checks do not need to clone or modify a whole scene to test its start.
	pub(super) fn probe_player_ground(
		&self,
		world: &SceneId,
		document: &Arc<SceneData>,
		point: Vec3,
	) -> Result<GroundedPlayer, String> {
		let player = document
			.local_player()
			.filter(|entity| entity.active)
			.ok_or("Play From Here requires an enabled local Player Controller")?;
		let controller = player
			.character_controller
			.as_ref()
			.filter(|controller| controller.enabled)
			.ok_or("Play From Here requires an enabled Character Controller")?;
		validate_character_body(player, &controller.settings)?;
		let Some(ColliderData::Box {
			half_extents,
			offset,
			..
		}) = player.collider
		else {
			return Err("Play From Here requires a player box collider".into());
		};
		let original = Vec3::from_array(player.transform.position);
		let regions = self.spawn_region_documents(world, point, half_extents, offset)?;
		let mut collision_document = Arc::clone(document);
		for (_, region) in &regions {
			Arc::make_mut(&mut collision_document)
				.entities
				.extend(region.entities.iter().cloned());
		}
		if crate::linked_prefab::needs_runtime_projection(&collision_document) {
			collision_document = Arc::new(crate::linked_prefab::resolve_scene(&collision_document));
		}
		if collision_document.entities.iter().any(|e| !e.active) {
			Arc::make_mut(&mut collision_document).project_runtime_activation();
		}
		let terrain = self.prepare_terrain_colliders(world, document)?;
		let collision_world = RuntimeWorld::with_prepared_terrain(collision_document, terrain)?;
		let matrix = InteractionMatrix::compile(self.project.physics_layers.as_ref())?;
		let collisions = CollisionWorld::with_matrix(&collision_world, matrix)?;
		let top = point + Vec3::Y * (half_extents[1] - offset[1] + PROBE_ABOVE_GROUND_METRES);
		let mut remaining =
			crate::simulation_session::SimulationSession::MAX_COLLISION_CANDIDATES_PER_TICK;
		let cast = collisions
			.cast_body(
				&collision_world,
				&player.key,
				top - original,
				-Vec3::Y * PROBE_DEPTH_METRES,
				&mut remaining,
			)
			.map_err(|error| format!("The player cannot fit at the chosen start: {error}"))?;
		if !cast.flat_support || cast.contact.is_none() {
			return Err("Choose a point with solid, flat ground for the player".into());
		}
		Ok(GroundedPlayer {
			position: top + cast.applied,
			regions,
		})
	}

	fn spawn_region_documents(
		&self,
		world: &SceneId,
		point: Vec3,
		half_extents: [f32; 3],
		offset: [f32; 3],
	) -> Result<Vec<(SceneId, Arc<SceneData>)>, String> {
		let mut regions = Vec::new();
		let mut any_regions = false;
		let mut inside_world = false;
		for region in self.project.proximity_regions_for(world) {
			any_regions = true;
			let bounds = region.bounds;
			if point.y < bounds.min[1] - PROBE_ABOVE_GROUND_METRES
				|| point.y > bounds.max[1] + PROBE_DEPTH_METRES
			{
				continue;
			}
			inside_world |= [0, 2]
				.into_iter()
				.all(|axis| (bounds.min[axis]..=bounds.max[axis]).contains(&point[axis]));
			if ![0, 2].into_iter().all(|axis| {
				let center = point[axis] + offset[axis];
				center + half_extents[axis] >= bounds.min[axis]
					&& center - half_extents[axis] <= bounds.max[axis]
			}) {
				continue;
			}
			if regions.len() >= MAX_SPAWN_CELL_DOCUMENTS {
				return Err("The Play start overlaps too many world cells".into());
			}
			let document = self.scene_document(&region.scene)?;
			region.validate_content(&document)?;
			regions.push((region.scene.clone(), document));
		}
		if any_regions && !inside_world {
			return Err("Choose a start point inside the streamed world".into());
		}
		Ok(regions)
	}
}

fn apply_spawn_heading(document: &mut SceneData, heading_radians: Option<f32>) {
	let (Some(heading), Some(key)) = (heading_radians, &document.default_game_camera) else {
		return;
	};
	let Some(camera) = document
		.entities
		.iter_mut()
		.find(|entity| &entity.key == key)
		.and_then(|entity| entity.camera.as_mut())
	else {
		return;
	};
	let yaw =
		(heading + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
	match &mut camera.settings.rig {
		CameraRig::Orbit(settings) => settings.initial_yaw = yaw,
		CameraRig::FirstPerson(settings) => settings.initial_yaw = yaw,
		CameraRig::Fixed | CameraRig::Follow(_) => {}
	}
}
