//! Optional one-destination example backed by the ordinary navigation follower.
use super::*;
use crate::{
	character_controller::{CharacterControllerComponent, CharacterControllerSettings},
	components::{ComponentId, NO_MESH_PATH},
	npc_navigation::{
		NAVIGATION_SCHEMA_VERSION, NavigationBake, NavigationFollower, SceneNavigation,
		collision_floor_cells, follower_body,
	},
	rigid_body_scene::ScenePhysics,
	scene_data::{MaterialOverrideData, TransformData, ValidatedScene},
};

const NPC: &str = "game_builder_npc";
const GOAL: &str = "game_builder_destination";
const CELL_PREFIX: &str = "gbnav-";

pub(super) fn ready(scene: &SceneData) -> bool {
	scene.navigation.as_ref().is_some_and(|navigation| {
		navigation.source().followers.iter().any(|follower| {
			scene.entities.iter().any(|actor| {
				actor.key == follower.actor && actor.active && !actor.is_local_player()
			}) && scene
				.entities
				.iter()
				.any(|goal| goal.key == follower.destination && goal.active)
		})
	})
}

pub(super) fn restore(scene: &SceneData, draft: &mut GameBuilderDraft) {
	if let Some(actor) = bound(scene, NPC)
		&& let Some(controller) = &actor.character_controller
	{
		draft.npc_start = actor::feet(actor).to_array();
		draft.npc_speed = controller.settings.walk_speed;
		if let Some(follower) = scene
			.navigation
			.as_ref()
			.and_then(|n| n.source().followers.iter().find(|f| f.actor == actor.key))
		{
			draft.npc_arrival = follower.arrival_radius;
			draft.npc_patrol = follower.patrol;
		}
	}
	if let Some(goal) = bound(scene, GOAL) {
		draft.npc_companion = goal.parent.is_some();
		if !draft.npc_companion {
			draft.npc_destination = goal.transform.position;
		}
	}
}

fn bound<'a>(scene: &'a SceneData, role: &str) -> Option<&'a EntityData> {
	let key = scene.bindings.get(role)?;
	scene.entities.iter().find(|entity| &entity.key == key)
}

pub(super) fn has_generated_navigation(scene: &SceneData) -> bool {
	scene.navigation.as_ref().is_some_and(|nav| {
		nav.source()
			.cells
			.iter()
			.all(|cell| cell.id.as_str().starts_with(CELL_PREFIX))
	})
}

impl GameBuilderDraft {
	fn npc_point(
		&self,
		scene: &SceneData,
		point: [f32; 3],
		marker: &str,
	) -> Result<[f32; 3], String> {
		if !self.includes("map") {
			return Ok(point);
		}
		let root = bound(scene, layout::MAP_BINDING).ok_or("Map root missing")?;
		let marker = scene.entities.iter().find(|part| {
			self.preset == "sketch"
				&& part.parent.as_ref() == Some(&root.key)
				&& part.name == marker
		});
		let local = marker.map_or(point, |item| {
			[item.transform.position[0], 0., item.transform.position[2]]
		});
		Ok(root
			.transform
			.matrix()
			.transform_point3(Vec3::from_array(local))
			.to_array())
	}

	pub(super) fn configure_npc(
		&self,
		scene: &mut SceneData,
		cube: Option<AssetId>,
		physics: Option<&ScenePhysics>,
		review: &mut GameBuilderReview,
	) -> Result<(), String> {
		let start = self.npc_point(scene, self.npc_start, "NPC marker")?;
		let owner = scene.local_player().filter(|player| player.active);
		let companion = if self.npc_companion {
			let player = owner.ok_or("A companion needs an active local player")?;
			Some((
				player.key.clone(),
				actor::feet(player).to_array(),
				-actor::foot_offset(player),
			))
		} else {
			None
		};
		let goal = match &companion {
			Some((_, point, _)) => *point,
			None => self.npc_point(scene, self.npc_destination, "Objective marker")?,
		};
		let (actor_key, goal_key) =
			match (bound(scene, NPC), bound(scene, GOAL)) {
				(Some(actor), Some(destination))
					if actor.key.as_str().starts_with("gbnpc-")
						&& destination.key.as_str() == format!("{}-goal", actor.key.as_str())
						&& (destination.parent.is_none()
							|| destination.parent.as_ref() == owner.map(|p| &p.key))
						&& actor.player_controller.is_none()
						&& actor.active && destination.active =>
				{
					(actor.key.clone(), destination.key.clone())
				}
				(None, None) => create_follower(scene, cube)?,
				_ => return Err(
					"Repair the Game Builder NPC and destination bindings or enable both objects"
						.into(),
				),
			};
		let actor = scene
			.entities
			.iter_mut()
			.find(|e| e.key == actor_key)
			.ok_or("NPC missing")?;
		actor
			.character_controller
			.as_mut()
			.ok_or("The NPC needs an enabled Character Controller")?
			.settings
			.walk_speed = self.npc_speed;
		let (agent, offset) =
			follower_body(actor).ok_or("The NPC needs an active box character body")?;

		let mut source = navigation_source(
			scene,
			physics,
			self.includes("map") && self.replace_map,
			review,
		)?;
		if let Some(follower) = source.followers.iter_mut().find(|f| f.actor == actor_key) {
			if follower.destination != goal_key {
				return Err(
					"The NPC follows a different destination. Review it in NPC Navigation".into(),
				);
			}
			follower.arrival_radius = self.npc_arrival;
			follower.patrol = self.npc_patrol;
		} else {
			source.followers.push(NavigationFollower {
				actor: actor_key.clone(),
				destination: goal_key.clone(),
				arrival_radius: self.npc_arrival,
				patrol: self.npc_patrol,
			});
		}
		let navigation = SceneNavigation::new(source)?;
		let activation = ValidatedScene::from_validated(scene).effective_activation();
		let entities: HashMap<_, _> = scene
			.entities
			.iter()
			.enumerate()
			.map(|(i, e)| (&e.key, (i, e)))
			.collect();
		let closed = navigation
			.source()
			.gates
			.iter()
			.filter(|gate| {
				let entry = entities.get(&gate.entity);
				gate.blocks(
					entry.map(|(_, object)| *object),
					entry.is_some_and(|(index, _)| activation.as_ref().is_none_or(|a| a[*index])),
				)
			})
			.map(|gate| gate.entity.clone())
			.collect();
		let path = navigation
			.mesh()
			.find_path(start, goal, agent, &closed)?
			.ok_or(
				"No route from the NPC to its destination. Place both on connected, unobstructed floors",
			)?;
		let origin = *path.waypoints.first().ok_or("NPC route has no start")?;
		let target = *path
			.waypoints
			.last()
			.ok_or("NPC route has no destination")?;
		if Vec3::from_array(origin).distance(Vec3::from_array(target)) < 0.2 {
			return Err("Move the NPC destination farther from its start".into());
		}
		if let Some(player) = scene.local_player()
			&& let Some(ColliderData::Box {
				half_extents,
				offset,
				..
			}) = &player.collider
		{
			let center = Vec3::from_array(player.transform.position) + Vec3::from_array(*offset);
			let delta = (center - Vec3::from_array(origin) - Vec3::Y * (agent.height * 0.5)).abs();
			if delta.x < half_extents[0] + agent.radius
				&& delta.z < half_extents[2] + agent.radius
				&& delta.y < half_extents[1] + agent.height * 0.5
			{
				return Err("Choose separate starting positions for the NPC and player".into());
			}
		}
		for e in &mut scene.entities {
			if e.key == actor_key {
				e.transform.position =
					(Vec3::from_array(origin) - Vec3::from_array(offset)).to_array();
			}
			if e.key == goal_key {
				e.parent = companion.as_ref().map(|(key, _, _)| key.clone());
				e.transform.position = companion.as_ref().map_or(target, |(_, _, y)| [0., *y, 0.]);
			}
		}
		scene.navigation = Some(navigation);
		if let Some(patrol) = self.npc_patrol {
			if Vec3::from_array(origin).distance(Vec3::from_array(target)) <= self.npc_arrival * 2.
			{
				return Err(
					"Move the patrol endpoints farther apart than twice the stopping distance"
						.into(),
				);
			}
			review.changes.push(format!(
				"Patrol both directions · wait {:.1} s at each end · pause within {:.1} m of player",
				patrol.wait_seconds, patrol.pause_distance
			));
		}
		if self.npc_companion {
			review.changes.push(format!(
				"Guide follows the player with {:.2} m arrival distance",
				self.npc_arrival
			));
		}
		review.changes.push(format!(
			"Guide the NPC from {origin:?} to {target:?} at {:.2} m/s",
			self.npc_speed
		));
		Ok(())
	}
}

fn navigation_source(
	scene: &SceneData,
	physics: Option<&ScenePhysics>,
	replace: bool,
	review: &mut GameBuilderReview,
) -> Result<NavigationBake, String> {
	if let Some(navigation) = &scene.navigation {
		let current = navigation.source();
		if !replace || !has_generated_navigation(scene) {
			review
				.changes
				.push("Reuse the current navigation bake".into());
			return Ok(current.clone());
		}
		if !current.gates.is_empty()
			|| current
				.followers
				.iter()
				.any(|f| scene.bindings.get(NPC) != Some(&f.actor))
		{
			return Err("This bake contains custom gates or followers. Review navigation before replacing the layout".into());
		}
		review
			.warnings
			.push("Rebuild the generated navigation cells for the replacement map".into());
	}
	let map = bound(scene, layout::MAP_BINDING)
		.ok_or("Create a map or bake walkable surfaces in NPC Navigation first")?;
	let floors = scene
		.entities
		.iter()
		.filter(|e| e.name == "Floor" && e.parent.as_ref() == Some(&map.key))
		.map(|e| e.key.clone())
		.collect::<Vec<_>>();
	if floors.is_empty() {
		return Err(
			"Bake navigation in NPC Navigation or include a map with generated floors".into(),
		);
	}
	let mut cells = collision_floor_cells(scene, &floors, 3., physics)?;
	for cell in &mut cells {
		cell.id = EntityKey::new(format!("{CELL_PREFIX}{}", cell.id.as_str()))?;
	}
	review.changes.push(format!(
		"Bake {} navigation cells from {} floors",
		cells.len(),
		floors.len()
	));
	Ok(NavigationBake {
		schema_version: NAVIGATION_SCHEMA_VERSION,
		cells,
		gates: vec![],
		followers: vec![],
	})
}

fn create_follower(
	scene: &mut SceneData,
	cube: Option<AssetId>,
) -> Result<(EntityKey, EntityKey), String> {
	let actor_key = EntityKey::new(format!("gbnpc-{}", uuid::Uuid::new_v4()))?;
	let destination = EntityKey::new(format!("{}-goal", actor_key.as_str()))?;
	let mut actor = EntityData::new(actor_key.clone(), "Guide", NO_MESH_PATH)
		.with_renderable(false)
		.with_collider(Some(ColliderData::Box {
			half_extents: [0.32, 0.8, 0.32],
			offset: [0.; 3],
			interaction: Default::default(),
		}));
	actor.character_controller = Some(CharacterControllerComponent {
		id: ComponentId::new("character")?,
		enabled: true,
		settings: CharacterControllerSettings::default(),
	});
	scene.entities.push(actor);
	scene.entities.push(
		EntityData::new(destination.clone(), "Guide Destination", NO_MESH_PATH)
			.with_renderable(false),
	);
	let teal = [0.05, 0.62, 0.58, 1.];
	let navy = [0.05, 0.12, 0.17, 1.];
	let amber = [1., 0.59, 0.08, 1.];
	for (name, position, scale, color) in [
		("Guide torso", [0., 0., 0.], [0.46, 0.64, 0.36], teal),
		("Guide head", [0., 0.56, 0.], [0.58, 0.44, 0.48], navy),
		("Guide visor", [0., 0.55, -0.247], [0.43, 0.14, 0.03], amber),
		("Left foot", [-0.14, -0.57, 0.], [0.18, 0.46, 0.22], navy),
		("Right foot", [0.14, -0.57, 0.], [0.18, 0.46, 0.22], navy),
	] {
		scene.entities.push(
			EntityData::new(EntityKey::generate(), name, BUILDER_CUBE_PATH)
				.with_asset_id(cube.clone())
				.with_mesh_index(Some(0))
				.with_parent(Some(actor_key.clone()))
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
	scene.bindings.insert(NPC.into(), actor_key.clone());
	scene.bindings.insert(GOAL.into(), destination.clone());
	Ok((actor_key, destination))
}
