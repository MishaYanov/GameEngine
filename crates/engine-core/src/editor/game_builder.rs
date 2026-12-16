//! Renderer-independent Game Builder planning. The editor and MCP preview the
//! same detached documents and commit through the normal scene/project history.
mod actor;
mod capture;
mod layout;
mod modules;
mod npc;
mod objective;
mod profiles;
pub use profiles::GAME_BUILDER_PROFILES;
#[cfg(test)]
mod tests;

use super::{EditorSession, operations};
use crate::{
	EntityKey, Key,
	asset_catalog::AssetId,
	input::{InputProfile, MovementBindings},
	project::ProjectData,
	scene_data::{ColliderData, EntityData, LightData, LightKind, SceneData},
};
pub use capture::CapturedObject;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::Arc};

pub const GAME_BUILDER_ESSENTIALS: [&str; 6] =
	["player", "camera", "input", "spawn", "map", "lighting"];
pub const GAME_BUILDER_STEPS: [&str; 10] = [
	"player",
	"camera",
	"input",
	"spawn",
	"map",
	"lighting",
	"npc",
	"objective",
	"supplies",
	"animation",
];
pub const BUILDER_CUBE_PATH: &str = "models/primitives/v1/cube.glb";

// The Guide and key pickup each own a pair of independently deletable objects.
// Reapplying a step can reconstruct one missing half from its surviving binding.
fn generated_pair(
	scene: &SceneData,
	first: &str,
	second: &str,
	prefix: &str,
	suffix: &str,
) -> Result<(EntityKey, EntityKey), String> {
	let primary = scene.bindings.get(first);
	let companion = scene.bindings.get(second);
	let invalid = || format!("Review the Game Builder bindings for {first} and {second}");
	let key = match (primary, companion) {
		(Some(key), _) => key.clone(),
		(None, Some(key)) => {
			EntityKey::new(key.as_str().strip_suffix(suffix).ok_or_else(invalid)?)?
		}
		(None, None) => EntityKey::new(format!("{prefix}{}", uuid::Uuid::new_v4()))?,
	};
	let other = EntityKey::new(format!("{}{suffix}", key.as_str()))?;
	if !key.as_str().starts_with(prefix)
		|| companion.is_some_and(|existing| *existing != other)
		|| scene.entities.iter().any(|object| {
			(primary.is_none() && object.key == key) || (companion.is_none() && object.key == other)
		}) {
		return Err(invalid());
	}
	Ok((key, other))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GameBuilderDraft {
	pub profile: String,
	pub steps: Vec<String>,
	pub player_key: Option<EntityKey>,
	pub walk_speed: f32,
	pub acceleration: f32,
	pub gravity: f32,
	pub jump_speed: f32,
	pub fov_degrees: f32,
	pub eye_height: f32,
	pub smoothing: f32,
	pub bob: f32,
	pub camera_distance: f32,
	pub camera_pitch: f32,
	pub jump_key: Key,
	pub movement: Option<MovementBindings>,
	pub input_asset: Option<AssetId>,
	pub spawn: [f32; 3],
	pub yaw_degrees: f32,
	pub preset: String,
	pub width: f32,
	pub depth: f32,
	pub wall_height: f32,
	pub cell_size: f32,
	pub grid: Vec<String>,
	pub origin: [f32; 3],
	pub rotation_degrees: f32,
	pub scale: f32,
	pub objects: Vec<CapturedObject>,
	pub replace_map: bool,
	pub npc_start: [f32; 3],
	pub npc_destination: [f32; 3],
	pub npc_speed: f32,
	pub npc_arrival: f32,
	pub npc_companion: bool,
	pub npc_patrol: Option<crate::npc_navigation::NavigationPatrol>,
	pub supply_position: [f32; 3],
	pub animation_target: Option<EntityKey>,
	pub animation_clips: [u32; 3],
	pub key_position: [f32; 3],
	pub door_position: [f32; 3],
}

impl Default for GameBuilderDraft {
	fn default() -> Self {
		let motor = crate::character_controller::CharacterControllerSettings::default();
		Self {
			profile: "fps".into(),
			steps: GAME_BUILDER_ESSENTIALS.map(str::to_owned).into(),
			player_key: None,
			walk_speed: motor.walk_speed,
			acceleration: motor.ground_acceleration,
			gravity: motor.gravity,
			jump_speed: motor.jump_speed,
			fov_degrees: 70.,
			eye_height: 1.62,
			smoothing: 0.08,
			bob: 0.025,
			camera_distance: 5.,
			camera_pitch: 18.,
			jump_key: Key::Space,
			movement: None,
			input_asset: None,
			spawn: [0.; 3],
			yaw_degrees: 0.,
			preset: "room".into(),
			width: 16.,
			depth: 16.,
			wall_height: 3.,
			cell_size: 2.,
			grid: Vec::new(),
			origin: [0.; 3],
			rotation_degrees: 0.,
			scale: 1.,
			objects: Vec::new(),
			replace_map: false,
			npc_start: [-2., 0., -2.],
			npc_destination: [2., 0., -2.],
			npc_speed: 2.,
			npc_arrival: 0.15,
			npc_companion: false,
			npc_patrol: None,
			supply_position: [2., 0., 1.],
			animation_target: None,
			animation_clips: [0, 1, 2],
			key_position: [0., 0., -2.],
			door_position: [0., 0., -5.],
		}
	}
}

impl GameBuilderDraft {
	pub fn includes(&self, step: &str) -> bool {
		self.steps.iter().any(|entry| entry == step)
	}

	pub fn needs_cube(&self) -> bool {
		self.includes("npc")
			|| self.includes("supplies")
			|| self.includes("camera") && self.external_camera()
			|| self.includes("objective")
			|| self.includes("map")
				&& (self.preset != "selection"
					|| self
						.objects
						.iter()
						.any(|item| item.model_path == BUILDER_CUBE_PATH))
	}

	/// Check an imported recipe before resolving project-specific references.
	pub fn validate(&self) -> Result<(), String> {
		if !GAME_BUILDER_PROFILES.contains(&self.profile.as_str())
			|| self.steps.is_empty()
			|| self.steps.len() > GAME_BUILDER_STEPS.len()
			|| self.steps.iter().enumerate().any(|(i, step)| {
				!GAME_BUILDER_STEPS.contains(&step.as_str()) || self.steps[..i].contains(step)
			}) {
			return Err(
				"Choose a supported profile and at least one setup step without duplicates".into(),
			);
		}
		if let Some(key) = &self.player_key {
			key.validate()?;
			if key.as_str().len() > 256 || key.as_str().chars().any(char::is_control) {
				return Err("Choose a valid player object".into());
			}
		}
		if self
			.spawn
			.iter()
			.chain(&self.origin)
			.chain(&self.npc_start)
			.chain(&self.npc_destination)
			.chain(&self.supply_position)
			.chain(&self.key_position)
			.chain(&self.door_position)
			.any(|v| !v.is_finite() || v.abs() > 1_000_000.)
			|| !self.rotation_degrees.is_finite()
			|| !self.yaw_degrees.is_finite()
		{
			return Err("Positions and angles must be finite, within one million metres".into());
		}
		if !(0.1..=20.).contains(&self.npc_speed) {
			return Err("NPC speed must be between 0.1 and 20 metres per second".into());
		}
		self.validate_modules()?;
		crate::npc_navigation::NavigationFollower::validate_arrival(self.npc_arrival)?;
		if let Some(patrol) = self.npc_patrol {
			patrol.validate()?;
			if self.npc_companion {
				return Err("Choose either patrol or follow player".into());
			}
		}
		self.validate_actor()?;
		self.validate_layout()
	}
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameBuilderStatus {
	pub player: bool,
	pub camera: bool,
	pub input: bool,
	pub spawn: bool,
	pub map: bool,
	pub lighting: bool,
	pub npc: bool,
	pub objective: bool,
	pub supplies: bool,
	pub animation: bool,
	pub player_key: Option<EntityKey>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameBuilderReview {
	pub changes: Vec<String>,
	pub warnings: Vec<String>,
	pub created: usize,
	pub updated: usize,
	pub removed: usize,
	pub status: GameBuilderStatus,
}

struct Plan {
	scene: SceneData,
	project: ProjectData,
	review: GameBuilderReview,
}

impl EditorSession {
	pub fn game_builder_status(&self) -> GameBuilderStatus {
		self.builder_readiness(&self.data, &self.project, false)
	}

	fn builder_readiness(
		&self,
		scene: &Arc<SceneData>,
		project: &ProjectData,
		spawn_checked: bool,
	) -> GameBuilderStatus {
		let actor = scene.local_player().filter(|player| player.active);
		let npc = npc::ready(scene);
		let animation = modules::animation_ready(scene);
		let activation =
			crate::scene_data::ValidatedScene::from_validated(scene).effective_activation();
		let is_active = |i: usize| activation.as_ref().is_none_or(|flags| flags[i]);
		let lighting = scene.lights.iter().any(|light| light.intensity > 0.)
			|| scene.entities.iter().enumerate().any(|(i, entity)| {
				is_active(i)
					&& entity
						.light
						.as_ref()
						.is_some_and(|light| light.enabled && light.settings.intensity > 0.)
			});
		let map = scene.entities.iter().enumerate().any(|(i, e)| {
			is_active(i)
				&& e.character_controller.is_none()
				&& e.collision_enabled
				&& (e.terrain_tile.is_some()
					|| e.collider.as_ref().is_some_and(|body| {
						!body.interaction().sensor
							&& body.interaction().layers != 0
							&& body.interaction().mask != 0
					}))
		});
		let Some(player) = actor else {
			return GameBuilderStatus {
				map,
				npc,
				animation,
				input: project
					.input_profile
					.as_ref()
					.is_some_and(|profile| actor::check_bindings(profile, "jump").is_ok()),
				lighting,
				..Default::default()
			};
		};
		let spawn = spawn_checked
			|| self
				.probe_player_ground(&self.active_scene_id, scene, actor::feet(player))
				.is_ok_and(|ground| {
					ground
						.position
						.distance(Vec3::from_array(player.transform.position))
						< 0.02
				});
		GameBuilderStatus {
			player: true,
			npc,
			animation,
			supplies: modules::supply_ready(scene, player),
			objective: objective::ready(scene, player),
			player_key: Some(player.key.clone()),
			camera: (scene
				.camera
				.first_person
				.as_ref()
				.is_some_and(|rig| rig.target == player.key)
				|| scene
					.camera
					.follow
					.as_ref()
					.is_some_and(|rig| rig.target == player.key)
				|| scene
					.camera
					.orbit
					.as_ref()
					.is_some_and(|rig| rig.target == player.key))
				&& scene
					.default_game_camera
					.as_ref()
					.is_none_or(|key| scene.camera_index(key).is_ok_and(is_active)),
			input: self.check_builder_input(scene, project).is_ok(),
			spawn,
			map: map || spawn,
			lighting,
		}
	}

	pub fn preview_game_builder(
		&self,
		expected_revision: u64,
		draft: &GameBuilderDraft,
	) -> Result<GameBuilderReview, String> {
		Ok(self
			.plan_game_builder(expected_revision, draft, None)?
			.review)
	}

	pub(crate) fn apply_game_builder(
		&mut self,
		expected_revision: u64,
		draft: &GameBuilderDraft,
		cube_asset: Option<AssetId>,
	) -> Result<(), String> {
		if draft.needs_cube() && cube_asset.is_none() {
			return Err("Prepare the built-in cube before applying a map".into());
		}
		let plan = self.plan_game_builder(expected_revision, draft, cube_asset)?;
		let retained: std::collections::HashSet<_> =
			plan.scene.entities.iter().map(|e| &e.key).collect();
		let selection = self
			.selection
			.iter()
			.filter(|key| retained.contains(key))
			.cloned()
			.collect();
		self.commit_project(plan.scene, plan.project, selection, "Game Builder")
	}

	fn plan_game_builder(
		&self,
		expected_revision: u64,
		draft: &GameBuilderDraft,
		cube: Option<AssetId>,
	) -> Result<Plan, String> {
		self.require_edit()?;
		self.require_no_transaction()?;
		if self.revision() != expected_revision {
			return Err("The project changed. Review Game Builder again".into());
		}
		draft.validate()?;
		let mut review = GameBuilderReview::default();
		let mut scene = (*self.data).clone();
		let mut project = (*self.project).clone();
		let mut point = Vec3::from_array(draft.spawn);
		let mut heading = draft.yaw_degrees;
		if draft.includes("map") {
			point = draft.build_map(&mut scene, cube.clone(), &mut review)?;
			heading -= draft.rotation_degrees;
		}
		draft.configure_actor(&mut scene, &mut project, &mut review)?;
		if draft.includes("camera") {
			draft.configure_avatar(&mut scene, cube.clone(), &mut review)?;
		}
		if draft.includes("animation") {
			draft.configure_animation(&mut scene, &mut review)?;
		}
		if draft.includes("input") && scene.local_player().is_some() {
			self.check_builder_input(&scene, &project)?;
		}
		// Validate before constructing the collision world, including imported hierarchy data.
		scene.refresh_game_camera_projection()?;
		self.validate_project_documents(&project, &self.active_scene_id, &scene)?;
		let mut document = Arc::new(scene);
		if draft.includes("supplies") {
			self.configure_supply(&mut document, draft, cube.clone(), &mut review)?;
			self.validate_project_documents(&project, &self.active_scene_id, &document)?;
		}
		if draft.includes("objective") {
			self.configure_objective(&mut document, draft, cube.clone(), &mut review)?;
			self.validate_project_documents(&project, &self.active_scene_id, &document)?;
		}
		if draft.includes("spawn") {
			self.place_player_on_ground(
				&self.active_scene_id,
				&mut document,
				point,
				Some(heading.to_radians()),
			)?;
			let [x, y, z] = actor::feet(
				document
					.local_player()
					.ok_or("Set up a player before selecting a spawn")?,
			)
			.to_array();
			review.changes.push(format!(
				"Set start on solid ground at ({x:.2}, {y:.2}, {z:.2}) m"
			));
			let next = Arc::make_mut(&mut document);
			next.refresh_game_camera_projection()?;
			self.validate_project_documents(&project, &self.active_scene_id, next)?;
		}
		if draft.includes("npc") {
			let next = Arc::make_mut(&mut document);
			draft.configure_npc(
				next,
				cube,
				crate::rigid_body_scene::find_scene(&project, &self.active_scene_id),
				&mut review,
			)?;
			self.validate_project_documents(&project, &self.active_scene_id, next)?;
		}
		review.status = self.builder_readiness(&document, &project, draft.includes("spawn"));
		if draft.includes("lighting") {
			if review.status.lighting {
				review.changes.push("Keep existing lighting".into());
			} else {
				let next = Arc::make_mut(&mut document);
				next.entities.push(
					LightData::new(EntityKey::generate(), "Daylight", LightKind::Directional)
						.to_object()?,
				);
				self.validate_project_documents(&project, &self.active_scene_id, next)?;
				review.status.lighting = true;
				review.changes.push("Add directional daylight".into());
			}
		}
		let before: HashMap<_, _> = self
			.data
			.entities
			.iter()
			.map(|entity| (&entity.key, entity))
			.collect();
		for entity in &document.entities {
			match before.get(&entity.key) {
				None => review.created += 1,
				Some(old) if *old != entity => review.updated += 1,
				_ => {}
			}
		}
		review.removed = before.len() + review.created - document.entities.len();
		if review
			.status
			.player_key
			.as_ref()
			.is_some_and(|key| !before.contains_key(key))
		{
			review.status.player_key = None;
		}
		if review.status.player && !review.status.spawn {
			review
				.warnings
				.push("Choose a supported, unobstructed spawn before playing".into());
		}
		Ok(Plan {
			scene: Arc::unwrap_or_clone(document),
			project,
			review,
		})
	}
}
