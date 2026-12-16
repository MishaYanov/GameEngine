//! Shared defaults for the desktop and MCP. A saved draft carries resolved settings.
use super::*;
use crate::{
	CameraProjection,
	game_camera::{
		CameraRig, CameraSettings, FollowCameraSettings, OrbitCameraSettings, required_probe_radius,
	},
	scene_data::{MaterialOverrideData, TransformData},
};

pub const GAME_BUILDER_PROFILES: [&str; 5] =
	["fps", "adventure", "survival", "platformer", "top_down"];
const AVATAR: &str = "game_builder_avatar";
// Only the two first-person profiles share a rig. Other profiles can be
// recovered from the current game camera without extra scene metadata.
const SURVIVAL_PLAYER: &str = "game_builder_profile_survival";

impl GameBuilderDraft {
	pub fn for_profile(profile: &str) -> Result<Self, String> {
		let mut draft = Self {
			profile: profile.into(),
			..Self::default()
		};
		match profile {
			"fps" => {}
			"adventure" => {
				draft.preset = "courtyard".into();
				draft.fov_degrees = 62.;
				draft.steps.push("objective".into());
			}
			"survival" => {
				draft.preset = "platform".into();
				draft.width = 32.;
				draft.depth = 32.;
				draft.walk_speed = 3.5;
				draft.supply_position = [0., 0., -2.];
				draft.steps.push("supplies".into());
			}
			"platformer" => {
				draft.preset = "course".into();
				draft.jump_speed = 9.;
				draft.walk_speed = 5.5;
				draft.camera_distance = 7.;
				draft.camera_pitch = 34.;
				draft.wall_height = 1.;
				draft.spawn = [0., 0., 5.];
				draft.supply_position = [0., 0., -6.];
				draft.steps.push("supplies".into());
			}
			"top_down" => {
				draft.preset = "courtyard".into();
				draft.camera_distance = 13.;
				draft.camera_pitch = 68.;
				draft.walk_speed = 3.;
				draft.npc_companion = true;
				draft.npc_arrival = 1.4;
				draft.steps.push("npc".into());
			}
			_ => return Err("Unknown Game Builder profile".into()),
		}
		Ok(draft)
	}

	pub(super) fn external_camera(&self) -> bool {
		matches!(
			self.profile.as_str(),
			"adventure" | "top_down" | "platformer"
		)
	}

	pub(super) fn restore_profile(&mut self, scene: &SceneData, actor: &EntityData) {
		if scene.bindings.get(SURVIVAL_PLAYER) == Some(&actor.key) {
			self.profile = "survival".into();
		}
		if let Some(camera) = scene
			.camera
			.orbit
			.as_ref()
			.filter(|r| r.target == actor.key)
		{
			self.profile = "adventure".into();
			self.camera_pitch = (-camera.initial_pitch.to_degrees()).clamp(1., 83.);
			self.camera_distance = camera.initial_distance.clamp(1., 50.);
			self.yaw_degrees = camera.initial_yaw.to_degrees();
			self.smoothing = camera.follow_seconds.min(1.);
			self.fov_degrees = scene.camera.vertical_fov.to_degrees();
		} else if let Some(camera) = scene
			.camera
			.follow
			.as_ref()
			.filter(|r| r.target == actor.key)
		{
			self.profile = if scene.camera.projection.is_perspective() {
				"platformer"
			} else {
				"top_down"
			}
			.into();
			let offset = Vec3::from_array(camera.offset) - Vec3::from_array(camera.look_offset);
			self.camera_pitch = offset
				.y
				.atan2(offset.x.hypot(offset.z))
				.to_degrees()
				.clamp(1., 83.);
			self.camera_distance = offset.length().clamp(1., 50.);
			self.smoothing = camera.smoothing_seconds.min(1.);
			self.fov_degrees = scene.camera.vertical_fov.to_degrees();
		}
		if let Some(key) = scene.bindings.get("game_builder_supply")
			&& let Some(supply) = scene.entities.iter().find(|e| e.key == *key)
		{
			self.supply_position = supply.transform.position;
		}
	}

	pub(super) fn external_rig(
		&self,
		settings: &mut CameraSettings,
		target: EntityKey,
	) -> Result<(), String> {
		let pitch = self.camera_pitch.to_radians();
		let distance = self.camera_distance;
		settings.lens.projection = CameraProjection::Perspective;
		settings.rig = if self.profile == "adventure" {
			// Only the Spawn step changes an existing player's start heading.
			let initial_yaw = match &settings.rig {
				CameraRig::Orbit(rig) if rig.target == target => rig.initial_yaw,
				CameraRig::FirstPerson(rig) if rig.target == target => rig.initial_yaw,
				_ => 0.,
			};
			CameraRig::Orbit(OrbitCameraSettings {
				target,
				pivot_offset: [0., 0.5, 0.],
				initial_yaw,
				initial_pitch: -pitch,
				initial_distance: distance,
				min_distance: 0.5,
				max_distance: distance.max(15.),
				min_pitch: -85_f32.to_radians(),
				max_pitch: 75_f32.to_radians(),
				follow_seconds: self.smoothing,
				recovery_seconds: 0.22,
				teleport_distance: 25.,
				probe_radius: required_probe_radius(
					settings.lens.near_plane,
					settings.lens.vertical_fov,
				)?
				.max(0.15),
				obstruction_mask: u32::MAX,
			})
		} else {
			if self.profile == "top_down" {
				settings.lens.projection = CameraProjection::Orthographic {
					vertical_height: distance,
				};
			}
			CameraRig::Follow(FollowCameraSettings {
				target,
				offset: [0., pitch.sin() * distance, pitch.cos() * distance],
				look_offset: [0.; 3],
				smoothing_seconds: self.smoothing,
			})
		};
		settings.validate()
	}

	pub(super) fn configure_avatar(
		&self,
		scene: &mut SceneData,
		cube: Option<AssetId>,
		review: &mut GameBuilderReview,
	) -> Result<(), String> {
		let player = scene.local_player().ok_or("Camera needs a player")?;
		let key = player.key.clone();
		let external = self.external_camera();
		let needs_body = external
			&& !player.has_mesh_component()
			&& player.animation.is_none()
			&& player.animator.is_none()
			&& !scene.entities.iter().any(|e| {
				e.parent.as_ref() == Some(&key)
					&& e.active && e.renderable
					&& e.has_mesh_component()
			});
		// Preserve artist-authored children. Only switch the visibility of a generated model.
		if let Some(root) = scene.bindings.get(AVATAR) {
			let avatar = scene
				.entities
				.iter_mut()
				.find(|e| &e.key == root && root.as_str().starts_with("gbavatar-"))
				.ok_or("Repair the Game Builder avatar binding before applying a new camera")?;
			if avatar.parent.as_ref() != Some(&key) {
				return Err("Detach the old avatar binding before switching characters".into());
			}
			avatar.active = needs_body;
		} else if needs_body {
			let root = EntityKey::new(format!("gbavatar-{}", uuid::Uuid::new_v4()))?;
			scene.entities.push(
				EntityData::new(
					root.clone(),
					"Player model",
					crate::components::NO_MESH_PATH,
				)
				.with_renderable(false)
				.with_parent(Some(key.clone())),
			);
			scene.bindings.insert(AVATAR.into(), root.clone());
			let coat = [0.16, 0.30, 0.66, 1.];
			let dark = [0.05, 0.09, 0.18, 1.];
			for (name, position, scale, color) in [
				("Jacket", [0., 0.03, 0.], [0.56, 0.76, 0.36], coat),
				("Helmet", [0., 0.64, 0.], [0.45, 0.43, 0.44], dark),
				(
					"Visor",
					[0., 0.65, -0.223],
					[0.36, 0.11, 0.04],
					[1., 0.62, 0.12, 1.],
				),
				("Left boot", [-0.15, -0.62, 0.], [0.21, 0.55, 0.31], dark),
				("Right boot", [0.15, -0.62, 0.], [0.21, 0.55, 0.31], dark),
			] {
				scene.entities.push(
					EntityData::new(EntityKey::generate(), name, BUILDER_CUBE_PATH)
						.with_asset_id(cube.clone())
						.with_mesh_index(Some(0))
						.with_parent(Some(root.clone()))
						.with_transform(TransformData {
							position,
							scale,
							..Default::default()
						})
						.with_material(Some(MaterialOverrideData {
							base_color_factor: color,
							binding: None,
							saturation: None,
							source_graph: None,
							pbr: None,
						})),
				);
			}
			review
				.changes
				.push("Add a visible player model for the external camera".into());
		}
		if self.profile == "survival" {
			if scene
				.bindings
				.get(SURVIVAL_PLAYER)
				.is_some_and(|bound| *bound != key)
			{
				return Err(
					"Review the existing survival player binding before replacing it".into(),
				);
			}
			scene.bindings.insert(SURVIVAL_PLAYER.into(), key);
		} else if scene.bindings.get(SURVIVAL_PLAYER) == Some(&key) {
			scene.bindings.remove(SURVIVAL_PLAYER);
		}
		Ok(())
	}
}
