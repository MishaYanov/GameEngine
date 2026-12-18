//! Entry only mutates a private candidate. Failure drops the entire candidate.

use super::{SimulationAction, SimulationSession};
use crate::{EntityKey, character_controller::CharacterRuntime, world::RuntimeWorld};

pub(super) fn apply(
	world: &mut RuntimeWorld,
	actions: Vec<SimulationAction>,
	characters: &CharacterRuntime,
	local_shadow_light: Option<&EntityKey>,
	sun: Option<&EntityKey>,
) -> Result<(), String> {
	if actions.is_empty() {
		return Ok(());
	}
	if actions.len() > SimulationSession::MAX_ACTIONS_PER_TICK {
		return Err("Scene entry action budget exceeded".into());
	}
	let initial = world.matrix_updates();
	for action in actions {
		match action {
			SimulationAction::SetMaterial { entity, material } => {
				world.set_material(&entity, material)?;
			}
			SimulationAction::SetVisible { entity, visible } => {
				world.set_visible(&entity, visible)?;
			}
			SimulationAction::SetLocalPosition { entity, position } => {
				if characters.contains(&entity) {
					return Err("Character controller owns its body transform".into());
				}
				let index = world
					.entity_index(&entity)
					.ok_or("Scene entry position target is missing")?;
				let mut transform = world.data().entities[index].transform.clone();
				transform.position = position;
				world.set_transform(&entity, transform)?;
			}
			SimulationAction::SetLight {
				entity,
				enabled,
				intensity,
				color,
			} => {
				if sun == Some(&entity) {
					return Err("The environment profile controls this sun".into());
				}
				world.set_light(
					&entity,
					enabled,
					intensity,
					color,
					local_shadow_light == Some(&entity),
				)?;
			}
			_ => return Err("Unsupported scene entry action".into()),
		}
		if world.matrix_updates().saturating_sub(initial)
			> SimulationSession::MAX_MATRIX_UPDATES_PER_TICK
		{
			return Err("Scene entry matrix update budget exceeded".into());
		}
	}
	world.data().validate()
}
