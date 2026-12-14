//! Setup uses normal controllers, Input Actions and game camera objects.
use super::*;
use crate::{
	CameraProjection,
	character_controller::CharacterControllerSettings,
	components::{
		ComponentData, ComponentId, ComponentRecord, InputActionsRef, PlayerControllerSettings,
		PlayerMovementSpace,
	},
	game_camera::{CameraRig, FirstPersonCameraSettings},
	input::{GameInputBinding, InputActionKind},
};

pub(super) fn foot_offset(player: &EntityData) -> f32 {
	match player.collider {
		Some(ColliderData::Box {
			half_extents,
			offset,
			..
		}) => half_extents[1] - offset[1],
		_ => 0.,
	}
}
pub(super) fn feet(player: &EntityData) -> Vec3 {
	Vec3::from_array(player.transform.position) - Vec3::Y * foot_offset(player)
}

impl EditorSession {
	/// Seed per-step edits from current values rather than resetting unrelated fields.
	pub fn game_builder_current(&self) -> GameBuilderDraft {
		let mut draft = GameBuilderDraft::default();
		let player = self.data.local_player();
		let mut jump = "jump";
		if let Some(player) = player {
			draft.player_key = Some(player.key.clone());
			draft.spawn = feet(player).to_array();
			draft.restore_profile(&self.data, player);
			if let Some(motor) = &player.character_controller {
				let settings = &motor.settings;
				jump = &settings.jump_action;
				draft.walk_speed = settings.walk_speed;
				draft.acceleration = settings.ground_acceleration;
				draft.gravity = settings.gravity;
				draft.jump_speed = settings.jump_speed;
			}
			if let Some(controller) = &player.player_controller
				&& let InputActionsRef::Asset { asset_id } = &controller.settings.input
			{
				draft.input_asset = Some(asset_id.clone());
			}
			if let Some(camera) = &self.data.camera.first_person {
				draft.yaw_degrees = camera.initial_yaw.to_degrees();
				draft.eye_height = camera.eye_offset[1] + foot_offset(player);
				draft.smoothing = camera.step_smoothing_seconds;
				draft.bob = camera.bob_height;
				draft.fov_degrees = self.data.camera.vertical_fov.to_degrees();
			}
		}
		if let Some(profile) = &self.project.input_profile {
			draft.movement = Some(profile.movement);
			if let Some(action) = profile.actions.iter().find(|action| action.id == jump) {
				draft.jump_key = action.key;
			}
		}
		npc::restore(&self.data, &mut draft);
		objective::restore(&self.data, &mut draft);
		draft
	}

	pub(super) fn check_builder_input(
		&self,
		scene: &SceneData,
		project: &ProjectData,
	) -> Result<(), String> {
		let actor = scene.local_player().ok_or("Select a local player")?;
		let jump = &actor
			.character_controller
			.as_ref()
			.ok_or("Add a character controller")?
			.settings
			.jump_action;
		let controller = actor
			.player_controller
			.as_ref()
			.ok_or("Add a player controller")?;
		if let InputActionsRef::Asset { .. } = &controller.settings.input {
			let resolve = self
				.input_actions_resolver
				.as_ref()
				.ok_or("Input Actions cannot be resolved for this project")?;
			let map = resolve(scene)?.ok_or("The Input Actions asset is missing")?;
			map.validate()?;
			map.validate_scenes(&project.scenes)?;
			for (id, kind) in [
				("move", InputActionKind::Vector2),
				("look", InputActionKind::Delta2),
				(jump.as_str(), InputActionKind::Button),
			] {
				if !map
					.actions
					.iter()
					.any(|a| a.id == id && a.value == kind && !a.bindings.is_empty())
				{
					return Err(format!(
						"Bind the {id:?} action before using this Input Actions asset"
					));
				}
			}
		} else {
			check_bindings(
				project
					.input_profile
					.as_ref()
					.ok_or("Configure the project input profile")?,
				jump,
			)?;
		}
		Ok(())
	}
}

pub(super) fn check_bindings(profile: &InputProfile, jump: &str) -> Result<(), String> {
	let m = profile.movement;
	let keys = [m.negative_x, m.positive_x, m.negative_y, m.positive_y];
	if keys
		.iter()
		.enumerate()
		.any(|(i, key)| *key == Key::Escape || keys[..i].contains(key))
	{
		return Err("Movement needs four distinct keys. Escape is reserved".into());
	}
	let action = profile
		.actions
		.iter()
		.find(|a| a.id == jump)
		.ok_or("Bind the player's jump action")?;
	if profile.movement.contains_key(action.key)
		|| profile
			.actions
			.iter()
			.any(|other| other.key == action.key && other.id != jump)
	{
		return Err("Jump conflicts with another assigned key. Choose a free key".into());
	}
	profile.validate()
}

impl GameBuilderDraft {
	pub(super) fn validate_actor(&self) -> Result<(), String> {
		CharacterControllerSettings {
			walk_speed: self.walk_speed,
			ground_acceleration: self.acceleration,
			gravity: self.gravity,
			jump_speed: self.jump_speed,
			..Default::default()
		}
		.validate()?;
		if !(0.0..=1.).contains(&self.smoothing)
			|| !(0.0..=0.15).contains(&self.bob)
			|| !(0.01..=100.).contains(&self.eye_height)
			|| !(1.0..=179.).contains(&self.fov_degrees)
		{
			return Err(
				"Check first-person field of view, eye height, smoothing and head bob".into(),
			);
		}
		if self.includes("input") && self.input_asset.is_none() {
			let profile = InputProfile {
				movement: self.movement.unwrap_or_default(),
				actions: vec![GameInputBinding {
					id: "jump".into(),
					key: self.jump_key,
					animation_parameter: None,
				}],
				..Default::default()
			};
			check_bindings(&profile, "jump")?;
		}
		Ok(())
	}

	pub(super) fn configure_actor(
		&self,
		scene: &mut SceneData,
		project: &mut ProjectData,
		review: &mut GameBuilderReview,
	) -> Result<(), String> {
		let before = scene.local_player().map(|actor| actor.key.clone());
		if self.includes("player") {
			let key = match self.player_key.as_ref().or(before.as_ref()) {
				Some(key) => key.clone(),
				None => {
					let mut candidates = scene.entities.iter().filter(|e| {
						e.active && e.player_controller.as_ref().is_some_and(|p| p.enabled)
					});
					match (candidates.next(), candidates.next()) {
						(Some(_), Some(_)) => {
							return Err("Choose which existing player owns local input".into());
						}
						(Some(actor), None) => actor.key.clone(),
						_ => operations::create_player(scene, project)?,
					}
				}
			};
			let actor = scene
				.entities
				.iter_mut()
				.find(|e| e.key == key)
				.ok_or("Choose an existing player in this scene")?;
			self.configure_player(actor)?;
			if before.as_ref().is_some_and(|old| old != &key) {
				review
					.warnings
					.push("Transfer local input away from the previous player".into());
			}
			review.changes.push(format!(
				"Set {} as local player · {:.2} m/s · jump {:.2} m/s",
				actor.name, self.walk_speed, self.jump_speed
			));
			operations::set_local_player(scene, Some(&key))?;
		}
		let owner = scene.local_player().filter(|actor| actor.active);
		if (self.includes("camera")
			|| self.includes("spawn")
			|| self.includes("input") && self.input_asset.is_some())
			&& owner.is_none()
		{
			return Err("Include Player or choose an enabled local player first".into());
		}
		if self.includes("input") || self.includes("player") {
			let jump = owner
				.and_then(|actor| actor.character_controller.as_ref())
				.map_or("jump", |controller| &controller.settings.jump_action);
			let profile = project.input_profile.get_or_insert_with(Default::default);
			if self.includes("input") && self.input_asset.is_none() {
				if let Some(keys) = self.movement {
					profile.movement = keys;
				}
				if let Some(action) = profile.actions.iter_mut().find(|action| action.id == jump) {
					action.key = self.jump_key;
				}
				review.changes.push(format!(
					"Use project movement controls and {:?} for {jump}",
					self.jump_key
				));
			}
			if !profile.actions.iter().any(|a| a.id == jump) {
				profile.actions.push(GameInputBinding {
					id: jump.into(),
					key: self.jump_key,
					animation_parameter: None,
				});
			}
			if self.includes("input") {
				if self.input_asset.is_none() {
					check_bindings(profile, jump)?;
				}
				if let Some(controller) = scene
					.entities
					.iter_mut()
					.find(|e| e.is_local_player())
					.and_then(|actor| actor.player_controller.as_mut())
				{
					controller.settings.input = match &self.input_asset {
						Some(id) => {
							review
								.changes
								.push(format!("Assign Input Actions {}", id.as_str()));
							InputActionsRef::Asset {
								asset_id: id.clone(),
							}
						}
						None => InputActionsRef::ProjectDefault,
					};
				}
			}
		}
		if self.includes("camera") {
			self.configure_camera(scene, review)?;
		} else if self.includes("spawn")
			&& scene.camera.first_person.is_none()
			&& scene.camera.orbit.is_none()
		{
			review.warnings.push(
				"The current camera does not follow the start heading. Include Camera to use it"
					.into(),
			);
		}
		Ok(())
	}

	fn configure_player(&self, actor: &mut EntityData) -> Result<(), String> {
		if actor.parent.is_some()
			|| !actor.active
			|| actor.linked_prefab.is_some()
			|| actor.camera.is_some()
			|| actor.light.is_some()
			|| actor.biome_provenance.is_some()
			|| actor.terrain_tile.is_some()
			|| actor.water_surface.is_some()
		{
			return Err("Choose an active, independent character root in this scene".into());
		}
		if actor.collider.is_none() {
			add(
				actor,
				"body",
				ComponentData::Collider {
					collider: ColliderData::Box {
						half_extents: [0.35, 0.9, 0.35],
						offset: [0.; 3],
						interaction: Default::default(),
					},
				},
			)?;
		}
		if actor.character_controller.is_none() {
			add(
				actor,
				"character",
				ComponentData::CharacterController {
					settings: CharacterControllerSettings::default(),
				},
			)?;
		}
		if actor.player_controller.is_none() {
			add(
				actor,
				"player",
				ComponentData::PlayerController {
					settings: PlayerControllerSettings::default(),
				},
			)?;
		}
		let motor = actor
			.character_controller
			.as_mut()
			.ok_or("Could not add character")?;
		motor.enabled = true;
		motor.settings.walk_speed = self.walk_speed;
		motor.settings.ground_acceleration = self.acceleration;
		motor.settings.gravity = self.gravity;
		motor.settings.jump_speed = self.jump_speed;
		let input = actor
			.player_controller
			.as_mut()
			.ok_or("Could not add controller")?;
		input.enabled = true;
		input.settings.space = PlayerMovementSpace::CameraRelative;
		actor.validate_player_controller()
	}

	fn configure_camera(
		&self,
		scene: &mut SceneData,
		review: &mut GameBuilderReview,
	) -> Result<(), String> {
		let player = scene.local_player().ok_or("A game camera needs a player")?;
		let target = player.key.clone();
		let offset = self.eye_height - foot_offset(player);
		let key = match &scene.default_game_camera {
			Some(key) => key.clone(),
			None => operations::create_camera(scene)?,
		};
		let index = scene.camera_index(&key)?;
		let object = &mut scene.entities[index];
		if !object.active {
			return Err("Enable the game camera before attaching it to the player".into());
		}
		let settings = &mut object
			.camera
			.as_mut()
			.ok_or("Camera component missing")?
			.settings;
		if self.external_camera() {
			settings.lens.vertical_fov = self.fov_degrees.to_radians();
			self.external_rig(settings, target)?;
			let label = match self.profile.as_str() {
				"adventure" => "orbit",
				"top_down" => "orthographic follow",
				_ => "follow",
			};
			review.changes.push(format!(
				"Attach {label} camera · {:.1} m · {:.1}° down",
				self.camera_distance, self.camera_pitch
			));
			return Ok(());
		}
		let mut rig = match &settings.rig {
			CameraRig::FirstPerson(existing) => existing.clone(),
			CameraRig::Orbit(existing) if existing.target == target => FirstPersonCameraSettings {
				initial_yaw: existing.initial_yaw,
				..FirstPersonCameraSettings::for_target(target.clone())
			},
			_ => FirstPersonCameraSettings::for_target(target.clone()),
		};
		rig.target = target;
		rig.eye_offset[1] = offset;
		rig.step_smoothing_seconds = self.smoothing;
		rig.bob_height = self.bob;
		if self.bob == 0. {
			rig.bob_sway = 0.;
		}
		settings.rig = CameraRig::FirstPerson(rig);
		settings.lens.projection = CameraProjection::Perspective;
		settings.lens.vertical_fov = self.fov_degrees.to_radians();
		settings.validate()?;
		review.changes.push(format!(
			"Attach {} to the player · {:.1}° vertical field of view",
			object.name, self.fov_degrees
		));
		Ok(())
	}
}

fn add(actor: &mut EntityData, id: &str, data: ComponentData) -> Result<(), String> {
	actor.put_component(
		ComponentRecord {
			id: ComponentId::new(id)?,
			schema_version: 1,
			enabled: true,
			data,
		},
		false,
	)
}
