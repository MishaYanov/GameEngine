//! Reusable, previewed gameplay modules. Existing custom behaviors and
//! imported animation assets stay under their original owners.
use super::*;
use crate::{
	animation::AnimationPlayback,
	collider::ColliderInteraction,
	collision::InteractionMatrix,
	components::{ComponentId, NO_MESH_PATH, NativeBehaviorComponent, NativeBehaviorSpec},
	scene_data::{MaterialOverrideData, TransformData},
};

const SUPPLY: &str = "game_builder_supply";

pub(super) fn supply_ready(scene: &SceneData, player: &EntityData) -> bool {
	scene.entities.iter().any(|e| {
		e.active
			&& scene.bindings.get(SUPPLY) == Some(&e.key)
			&& e.native_behaviors.iter().any(|b| {
				b.enabled
					&& matches!(&b.behavior,NativeBehaviorSpec::Collectible{actor,..} if *actor==player.key)
			})
	})
}
pub(super) fn animation_ready(scene: &SceneData) -> bool {
	scene.entities.iter().any(|e| {
		e.active
			&& e.animation.as_ref().is_some_and(|a| {
				a.enabled && matches!(a.settings.playback, AnimationPlayback::Locomotion3 { .. })
			})
	})
}

impl GameBuilderDraft {
	pub(super) fn validate_modules(&self) -> Result<(), String> {
		if !(1.0..=50.).contains(&self.camera_distance) || !(1.0..=83.).contains(&self.camera_pitch)
		{
			return Err("Use a camera distance of 1–50 m and a downward angle of 1–83°".into());
		}
		if self.animation_clips.iter().any(|v| *v >= 32) {
			return Err("Use animation clip numbers from 0 to 31".into());
		}
		if let Some(key) = &self.animation_target {
			key.validate()?;
			if key.as_str().len() > 256 || key.as_str().chars().any(char::is_control) {
				return Err("Choose a valid animated object".into());
			}
		}
		Ok(())
	}

	pub(super) fn configure_animation(
		&self,
		scene: &mut SceneData,
		review: &mut GameBuilderReview,
	) -> Result<(), String> {
		let key = self.animation_target.as_ref().ok_or(
			"Choose an animated character in this scene before reviewing its movement clips",
		)?;
		let target = scene
			.entities
			.iter_mut()
			.find(|e| &e.key == key && e.active && e.linked_prefab.is_none())
			.ok_or("Select an enabled character in the current scene")?;
		if target
			.character_controller
			.as_ref()
			.is_none_or(|c| !c.enabled)
		{
			return Err("Movement animation needs an enabled Character Controller".into());
		}
		let animation = target.animation.as_mut().ok_or(
			"Attach a skinned model with Animation first. Use Animator to edit existing state machines.",
		)?;
		let [idle, walk, air] = self.animation_clips;
		let character = animation
			.settings
			.source
			.character
			.as_ref()
			.ok_or("Use a Character asset with named clips")?;
		let clips = [idle, walk, air].map(|index| character.clips.get(index as usize));
		let [Some(i), Some(w), Some(a)] = clips else {
			return Err("Select idle, walk and air clips from this Character".into());
		};
		review.changes.push(format!(
			"Map {} locomotion · idle {i} · walk {w} · airborne {a}",
			target.name
		));
		animation.settings.playback = AnimationPlayback::Locomotion3 { idle, walk, air };
		animation.enabled = true;
		animation.settings.validate()
	}
}
impl EditorSession {
	/// Pick a layer accepted by both the player's mask and the project collision matrix.
	pub(super) fn player_interaction(
		&self,
		player: &EntityData,
	) -> Result<ColliderInteraction, String> {
		let body = player
			.collider
			.as_ref()
			.ok_or("The player needs a collider")?
			.interaction();
		let matrix = InteractionMatrix::compile(self.project.physics_layers.as_ref())?;
		(0..u32::BITS)
			.map(|layer| ColliderInteraction {
				layers: 1 << layer,
				..Default::default()
			})
			.find(|candidate| matrix.allows_pair(body, *candidate))
			.ok_or_else(|| "Choose a player collision layer that accepts sensors and walls".into())
	}

	pub(super) fn configure_supply(
		&self,
		doc: &mut Arc<SceneData>,
		draft: &GameBuilderDraft,
		cube: Option<AssetId>,
		review: &mut GameBuilderReview,
	) -> Result<(), String> {
		let actor = doc
			.local_player()
			.filter(|a| a.active)
			.ok_or("Supplies need an active local player")?;
		let point = Vec3::from_array(draft.supply_position);
		let root = doc
			.bindings
			.get(layout::MAP_BINDING)
			.filter(|_| draft.includes("map"))
			.and_then(|root| doc.entities.iter().find(|e| &e.key == root));
		let world = root.map_or(point, |e| e.transform.matrix().transform_point3(point));
		let ground = self
			.probe_player_ground(&self.active_scene_id, doc, world)?
			.position;
		let position = [
			world.x,
			((ground.y - actor::foot_offset(actor)) * 1000.).round() / 1000.,
			world.z,
		];
		let interaction = ColliderInteraction {
			sensor: true,
			..self.player_interaction(actor)?
		};
		let actor = actor.key.clone();
		let scene = Arc::make_mut(doc);
		if let Some(key) = scene.bindings.get(SUPPLY) {
			// Restore the generated interaction when a deleted player is rebuilt.
			let pack = scene
				.entities
				.iter()
				.find(|part| {
					part.parent.as_ref() == Some(key)
						&& part.name == "Supply pack"
						&& part.model_path == BUILDER_CUBE_PATH
				})
				.map(|part| part.key.clone());
			let e = scene
				.entities
				.iter_mut()
				.find(|e| {
					e.key == *key
						&& e.key.as_str().starts_with("gbsupply-")
						&& e.active && e.parent.is_none()
						&& e.collision_enabled
				})
				.ok_or("Repair the existing supply pickup before applying")?;
			if let Some(reference) = e
				.native_behaviors
				.iter_mut()
				.find(|b| b.id.as_str() == "supply")
			{
				if let NativeBehaviorSpec::Collectible {
					actor: player,
					trigger,
					..
				} = &mut reference.behavior
					&& reference.enabled
					&& *trigger == *key
				{
					*player = actor;
				} else {
					return Err("Review the custom pickup in the Inspector".into());
				}
			} else {
				e.native_behaviors
					.push(supply_behavior(actor, key.clone(), pack)?);
			}
			e.transform.position = position;
		} else {
			let trigger = EntityKey::new(format!("gbsupply-{}", uuid::Uuid::new_v4()))?;
			let visual = EntityKey::generate();
			let mut sensor = EntityData::new(trigger.clone(), "Supply pickup", NO_MESH_PATH)
				.with_renderable(false)
				.with_transform(TransformData {
					position,
					..Default::default()
				})
				.with_collider(Some(ColliderData::Box {
					half_extents: [0.48, 0.5, 0.48],
					offset: [0., 0.52, 0.],
					interaction,
				}));
			sensor.native_behaviors.push(supply_behavior(
				actor,
				trigger.clone(),
				Some(visual.clone()),
			)?);
			scene.entities.push(sensor);
			scene.entities.push(
				EntityData::new(visual, "Supply pack", BUILDER_CUBE_PATH)
					.with_asset_id(cube)
					.with_mesh_index(Some(0))
					.with_parent(Some(trigger.clone()))
					.with_transform(TransformData {
						position: [0., 0.22, 0.],
						scale: [0.6, 0.44, 0.38],
						..Default::default()
					})
					.with_material(Some(MaterialOverrideData {
						base_color_factor: [0.05, 0.88, 0.42, 1.],
						binding: None,
						saturation: None,
						source_graph: None,
						pbr: None,
					})),
			);
			scene.bindings.insert(SUPPLY.into(), trigger);
		}
		review.changes.push(format!(
			"Collect the green supply pack on contact at {position:?}"
		));
		Ok(())
	}
}

fn supply_behavior(
	actor: EntityKey,
	trigger: EntityKey,
	visual: Option<EntityKey>,
) -> Result<NativeBehaviorComponent, String> {
	Ok(NativeBehaviorComponent {
		id: ComponentId::new("supply")?,
		enabled: true,
		behavior: NativeBehaviorSpec::Collectible {
			actor,
			trigger,
			visual,
			despawn_owner: false,
		},
	})
}
