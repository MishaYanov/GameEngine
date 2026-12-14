//! Wire the optional pickup to the same KeyDoor behavior used by First Playable.
//! Progress, visibility, and opening the gate remain isolated in the Play copy.
use super::*;
use crate::{
	collider::ColliderInteraction,
	collision::InteractionMatrix,
	components::{ComponentId, NO_MESH_PATH, NativeBehaviorComponent, NativeBehaviorSpec},
	scene_data::{MaterialOverrideData, TransformData},
};

const PICKUP: &str = "game_builder_key";
const GATE: &str = "game_builder_door";
const HALF_HEIGHT: f32 = 1.18;

pub(super) fn ready(scene: &SceneData, player: &EntityData) -> bool {
	scene.entities.iter().any(|object| {
		object.active
			&& object.native_behaviors.iter().any(|behavior| {
				behavior.enabled
					&& matches!(&behavior.behavior,NativeBehaviorSpec::KeyDoor{actor,..} if actor==&player.key)
			})
	})
}

pub(super) fn restore(scene: &SceneData, draft: &mut GameBuilderDraft) {
	for object in &scene.entities {
		if scene.bindings.get(PICKUP) == Some(&object.key) {
			draft.key_position = object.transform.position;
		}
		if scene.bindings.get(GATE) == Some(&object.key) {
			draft.door_position = object.transform.position;
			draft.door_position[1] -= HALF_HEIGHT;
		}
	}
}

impl EditorSession {
	pub(super) fn configure_objective(
		&self,
		document: &mut Arc<SceneData>,
		draft: &GameBuilderDraft,
		cube: Option<AssetId>,
		review: &mut GameBuilderReview,
	) -> Result<(), String> {
		let actor = document
			.local_player()
			.filter(|actor| actor.active)
			.ok_or("A Key & Door objective needs an enabled local player")?;
		let actor_key = actor.key.clone();
		let body = actor
			.collider
			.as_ref()
			.ok_or("The player needs a collider")?
			.interaction();
		let matrix = InteractionMatrix::compile(self.project.physics_layers.as_ref())?;
		let interaction = (0..32)
			.map(|i| ColliderInteraction {
				layers: 1 << i,
				..Default::default()
			})
			.find(|candidate| matrix.allows_pair(body, *candidate))
			.ok_or("Choose a player collision layer that accepts sensors and walls")?;
		let (trigger, door, create) = match (
			document.bindings.get(PICKUP),
			document.bindings.get(GATE),
		) {
			(None, None) => {
				if ready(document, actor) {
					return Err("This player already has a Key & Door objective. Edit it in the Inspector or skip Objective".into());
				}
				let key = EntityKey::new(format!("gbkey-{}", uuid::Uuid::new_v4()))?;
				let door = EntityKey::new(format!("{}-door", key.as_str()))?;
				(key, door, true)
			}
			(Some(key), Some(gate))
				if key.as_str().starts_with("gbkey-")
					&& gate.as_str() == format!("{}-door", key.as_str()) =>
			{
				(key.clone(), gate.clone(), false)
			}
			_ => {
				return Err(
					"Repair both Game Builder objective bindings before reconfiguring".into(),
				);
			}
		};
		let visual = EntityKey::new(format!("{}-visual", trigger.as_str()))?;
		if !create {
			// Probe the floor at the previous gate without colliding with its own body.
			let gate = Arc::make_mut(document)
				.entities
				.iter_mut()
				.find(|e| e.key == door)
				.ok_or("Game Builder gate missing")?;
			if !gate.collision_enabled || gate.parent.is_some() || !gate.active {
				return Err("Keep the gate active, collidable and at the scene root".into());
			}
			gate.collision_enabled = false;
		}
		let map = document
			.bindings
			.get(layout::MAP_BINDING)
			.filter(|_| draft.includes("map"))
			.and_then(|root| document.entities.iter().find(|e| &e.key == root));
		let rotation = map.map_or(0., |e| e.transform.rotation[1]);
		let anchor = |point: [f32; 3]| -> Result<Vec3, String> {
			let point = Vec3::from_array(point);
			let world = map.map_or(point, |root| {
				root.transform.matrix().transform_point3(point)
			});
			let probe = self.probe_player_ground(&self.active_scene_id, document, world)?;
			Ok(Vec3::new(
				world.x,
				(probe.position.y * 1000.).round() / 1000.,
				world.z,
			))
		};
		// Ground probes return the player's centre, while authored positions use feet.
		let height = actor::foot_offset(document.local_player().ok_or("Missing player")?);
		let key_point = anchor(draft.key_position)? - Vec3::Y * height;
		let door_point = anchor(draft.door_position)? - Vec3::Y * height;
		if key_point.distance(door_point) < 1.2 {
			return Err("Keep at least 1.2 m between the key and door".into());
		}
		let scene = Arc::make_mut(document);
		let rule = NativeBehaviorSpec::KeyDoor {
			actor: actor_key,
			key_trigger: trigger.clone(),
			door: door.clone(),
			key_visual: Some(visual.clone()),
		};
		if create {
			let mut sensor = EntityData::new(trigger.clone(), "Key pickup", NO_MESH_PATH)
				.with_renderable(false)
				.with_collider(Some(ColliderData::Box {
					half_extents: [0.56, 0.75, 0.56],
					offset: [0., 0.8, 0.],
					interaction: ColliderInteraction {
						sensor: true,
						..interaction
					},
				}));
			sensor.native_behaviors.push(NativeBehaviorComponent {
				id: ComponentId::new("key-door")?,
				enabled: true,
				behavior: rule.clone(),
			});
			scene.entities.push(sensor);
			scene.entities.push(
				EntityData::new(visual.clone(), "Golden key", BUILDER_CUBE_PATH)
					.with_asset_id(cube.clone())
					.with_mesh_index(Some(0))
					.with_parent(Some(trigger.clone()))
					.with_transform(TransformData {
						position: [0., 1., 0.],
						rotation: [0., 0., std::f32::consts::FRAC_PI_4],
						scale: [0.36, 0.36, 0.15],
					})
					.with_material(Some(tint([1., 0.64, 0.08, 1.]))),
			);
			scene.entities.push(
				EntityData::new(door.clone(), "Locked gate", BUILDER_CUBE_PATH)
					.with_asset_id(cube)
					.with_mesh_index(Some(0))
					.with_transform(TransformData {
						scale: [2.6, HALF_HEIGHT * 2., 0.25],
						..Default::default()
					})
					.with_material(Some(tint([0.8, 0.14, 0.06, 1.])))
					.with_collider(Some(ColliderData::OrientedBox {
						half_extents: [0.5; 3],
						offset: [0.; 3],
						interaction,
					})),
			);
			scene.bindings.insert(PICKUP.into(), trigger.clone());
			scene.bindings.insert(GATE.into(), door.clone());
		}
		let sensor = scene
			.entities
			.iter_mut()
			.find(|e| e.key == trigger)
			.ok_or("The objective pickup is missing")?;
		if !sensor.active || sensor.parent.is_some() || !sensor.collision_enabled {
			return Err("Keep the pickup active, collidable and at the scene root".into());
		}
		let behavior = sensor
			.native_behaviors
			.iter_mut()
			.find(|b| b.id.as_str() == "key-door" && b.enabled)
			.ok_or("Restore the Key & Door behavior on the pickup")?;
		if !matches!(&behavior.behavior,NativeBehaviorSpec::KeyDoor{key_trigger,door:gate,key_visual:Some(key),..} if *key_trigger==trigger && *gate==door && *key==visual)
		{
			return Err(
				"The existing objective has custom references. Review it in the Inspector".into(),
			);
		}
		behavior.behavior = rule;
		sensor.transform.position = key_point.to_array();
		let gate = scene
			.entities
			.iter_mut()
			.find(|e| e.key == door)
			.ok_or("The objective gate is missing")?;
		gate.collision_enabled = true;
		gate.transform.position = (door_point + Vec3::Y * HALF_HEIGHT).to_array();
		if draft.includes("map") {
			gate.transform.rotation[1] = rotation;
		}
		review.changes.push(format!(
			"Collect the gold key at {:?} to unlock the gate at {:?}",
			key_point.to_array(),
			door_point.to_array()
		));
		Ok(())
	}
}

fn tint(base_color_factor: [f32; 4]) -> MaterialOverrideData {
	MaterialOverrideData {
		base_color_factor,
		source_graph: None,
		pbr: None,
	}
}
