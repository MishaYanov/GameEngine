use super::{
	Progress, Rules,
	progress::{Change, valid_id},
};
use engine_core::{
	EntityKey,
	game_progress::ProgressAction,
	scene_catalog::SceneId,
	scene_data::MaterialOverrideData,
	simulation_session::{GameplayContext, GameplayStatus, SimulationAction as Action},
	triggers::TriggerPhase,
	world::RuntimeWorld,
};
use engine_script_runtime::{GameReader, GameWriter, MAX_GAME_COMMANDS};

pub(super) fn input(
	rules: &Rules,
	world: &RuntimeWorld,
	state: &Progress,
	tick: Option<&GameplayContext<'_>>,
) -> Result<GameWriter, String> {
	let mut w = GameWriter::default();
	w.byte(tick.is_none().into());
	w.text(rules.scene.as_str());
	w.float(tick.map_or(0., |t| t.step_seconds));
	w.integer(state.values.len() as u32);
	for (k, v) in &state.values {
		w.text(k);
		w.integer(*v as u32);
	}
	w.integer(rules.settings.actions.len() as u32);
	for id in &rules.settings.actions {
		w.text(id);
		w.byte(tick.is_some_and(|t| t.input.action_pressed(id)).into());
		w.byte(tick.is_some_and(|t| t.input.action_held(id)).into());
	}
	let edges = tick.map_or(&[][..], |t| t.triggers);
	w.integer(edges.len() as u32);
	for edge in edges {
		if edge.sensor.as_str().len() > 256 || edge.other.as_str().len() > 256 || w.0.len() > 32768
		{
			return Err("Gameplay trigger packet exceeds limits".into());
		}
		w.text(edge.sensor.as_str());
		w.text(edge.other.as_str());
		w.byte((edge.phase == TriggerPhase::Enter).into());
	}
	let objects: Vec<_> = rules
		.settings
		.objects
		.iter()
		.filter_map(|k| world.entity_index(k).map(|i| &world.data().entities[i]))
		.collect();
	w.integer(objects.len() as u32);
	for object in objects {
		w.text(object.key.as_str());
		w.vector(object.transform.position);
		w.byte(object.material.is_some().into());
		if let Some(mat) = &object.material {
			for v in mat.base_color_factor {
				w.float(v);
			}
		}
	}
	Ok(w)
}

fn progress(change: Change) -> Result<Action, String> {
	ProgressAction::new::<Progress>(change).map(Action::Progress)
}

fn target(rules: &Rules, world: &RuntimeWorld, key: &str) -> Result<EntityKey, String> {
	let key = EntityKey::new(key)?;
	if !rules.settings.objects.contains(&key) {
		return Err(format!("Undeclared gameplay object {}", key.as_str()));
	}
	if world.entity_index(&key).is_none() {
		return Err(format!("Gameplay target is missing: {}", key.as_str()));
	}
	Ok(key)
}

fn label(s: &str) -> Result<String, String> {
	if s.trim().is_empty() || s.chars().any(char::is_control) {
		return Err("Invalid gameplay HUD text".into());
	}
	Ok(s.to_owned())
}

pub(super) fn actions(
	rules: &Rules,
	world: &RuntimeWorld,
	bytes: &[u8],
	entry: bool,
) -> Result<Vec<Action>, String> {
	let mut r = GameReader(bytes);
	if r.byte()? != 0 {
		return Err(r.text(4096)?.into());
	}
	let count = r.integer()?;
	if count > MAX_GAME_COMMANDS {
		return Err("Gameplay command budget exceeded".into());
	}
	let mut out = Vec::with_capacity(count as usize);
	let mut save = false;
	let mut travel = false;
	for _ in 0..count {
		let tag = r.byte()?;
		if entry && !(1..=4).contains(&tag) {
			return Err("Only tint, visibility, position and light are allowed on entry".into());
		}
		let key = r.text(256)?;
		let entity = || target(rules, world, key);
		out.push(match tag {
			0 if valid_id(key) => progress(Change::Set(key.into(), r.integer()? as i32))?,
			0 => return Err("Invalid gameplay value key".into()),
			1 => {
				let rgba = [r.float()?, r.float()?, r.float()?, r.float()?];
				if rgba.iter().any(|x| !(0.0..=1.0).contains(x)) {
					return Err("Gameplay tint outside 0..1".into());
				}
				Action::SetMaterial {
					entity: entity()?,
					material: Some(MaterialOverrideData {
						base_color_factor: rgba,
						binding: None,
						saturation: None,
						source_graph: None,
						pbr: None,
					}),
				}
			}
			2 => Action::SetVisible {
				entity: entity()?,
				visible: r.boolean()?,
			},
			3 => Action::SetLocalPosition {
				entity: entity()?,
				position: r.vector()?,
			},
			4 => Action::SetLight {
				entity: entity()?,
				enabled: r.boolean()?,
				intensity: r.float()?,
				color: r.vector()?,
			},
			5 => {
				if travel {
					return Err("Only one gameplay scene request per step".into());
				}
				travel = true;
				Action::RequestScene {
					scene_id: SceneId::new(key)?,
				}
			}
			6 if key.len() <= GameplayStatus::MAX_TEXT_BYTES => {
				let detail = r.text(GameplayStatus::MAX_TEXT_BYTES)?;
				progress(Change::Hud(GameplayStatus {
					objective: label(key)?,
					detail: (!detail.is_empty()).then(|| label(detail)).transpose()?,
					score: Some(r.integer()? as i32),
					completed: r.boolean()?,
				}))?
			}
			7 if key.is_empty() && !save => {
				save = true;
				continue;
			}
			8 => Action::SetAnimatorBool {
				entity: entity()?,
				parameter: r.text(64)?.into(),
				value: r.boolean()?,
			},
			9 => Action::SetCollisionEnabled {
				entity: entity()?,
				enabled: r.boolean()?,
			},
			_ => return Err(format!("Invalid gameplay command {tag}")),
		});
	}
	if !r.0.is_empty() {
		return Err("Trailing gameplay response bytes".into());
	}
	if save {
		if travel {
			return Err("Save on arrival, separately from a travel request".into());
		}
		let version = rules
			.settings
			.save_version
			.ok_or("Saving requires save_id and save_version")?;
		out.push(progress(Change::Save(rules.scene.clone(), version))?);
	}
	Ok(out)
}
