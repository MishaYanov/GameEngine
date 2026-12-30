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

#[derive(Clone, serde::Serialize)]
pub struct TargetRay {
	pub origin: [f32; 3],
	pub end: [f32; 3],
	pub normal: Option<[f32; 3]>,
	pub entity: Option<EntityKey>,
	pub distance: f32,
}

fn routed<'a>(rules: &'a Rules, state: &Progress, id: &'a str) -> &'a str {
	state
		.overlays()
		.next()
		.and_then(|(name, _)| rules.settings.screen_actions.get(name))
		.and_then(|bindings| bindings.get(id))
		.map_or(id, String::as_str)
}

pub(super) fn input(
	rules: &Rules,
	world: &RuntimeWorld,
	state: &Progress,
	tick: Option<&GameplayContext<'_>>,
	version: i32,
) -> Result<(GameWriter, Option<TargetRay>), String> {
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
		w.byte(
			tick.is_some_and(|t| t.input.action_pressed(routed(rules, state, id)))
				.into(),
		);
		w.byte(
			tick.is_some_and(|t| t.input.action_held(routed(rules, state, id)))
				.into(),
		);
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
	let ray = if version >= 2 {
		extension(&mut w, rules, state, tick)?
	} else {
		None
	};
	Ok((w, ray))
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
	tick: Option<&GameplayContext<'_>>,
	version: i32,
	clear_events: bool,
) -> Result<Vec<Action>, String> {
	let entry = tick.is_none();
	let mut r = GameReader(bytes);
	if r.byte()? != 0 {
		return Err(r.text(4096)?.into());
	}
	let count = r.integer()?;
	if count > MAX_GAME_COMMANDS {
		return Err("Gameplay command budget exceeded".into());
	}
	let mut out = Vec::with_capacity(count as usize);
	let mut events = Vec::new();
	let mut save = false;
	let mut travel = false;
	for _ in 0..count {
		let tag = r.byte()?;
		if entry && !(1..=4).contains(&tag) {
			return Err("Only tint, visibility, position and light are allowed on entry".into());
		}
		let key = r.text(256)?;
		let entity = || target(rules, world, key);
		let handle = || {
			let key = entity()?;
			tick.and_then(|t| t.runtime_handle(&key))
				.ok_or_else(|| format!("Missing live gameplay object {key:?}"))
		};
		let command = match tag {
			26 if version >= 2 && key.is_empty() && count == 1 => {
				let scene_id = tick
					.and_then(|ctx| ctx.progress.get::<Progress>())
					.and_then(Progress::retry_scene)
					.ok_or("No checkpoint to retry")?
					.clone();
				out.push(progress(Change::Retry)?);
				if scene_id == rules.scene {
					Action::ReloadScene
				} else {
					Action::RequestScene { scene_id }
				}
			}
			19 | 23 if version >= 2 => {
				let asset = rules
					.settings
					.screens
					.get(key)
					.ok_or_else(|| format!("Undeclared gameplay screen {key}"))?
					.clone();
				let priority = if tag == 23 { r.byte()? } else { 0 };
				let capture = r.boolean()?;
				let scale = r.float()?;
				if !(0.05..=1.).contains(&scale) {
					return Err("Gameplay screen time scale must be between 0.05 and 1".into());
				}
				progress(Change::Screen(Some(super::progress::Screen {
					name: key.into(),
					priority,
					asset,
					capture,
					scale,
				})))?
			}
			24 if version >= 2 && rules.settings.screens.contains_key(key) => {
				progress(Change::ReleaseScreen(key.into()))?
			}
			20 if version >= 2 && key.is_empty() => progress(Change::Screen(None))?,
			21 if version >= 2 => {
				let value = super::Value::read(&mut r)?;
				let persist = super::variables::persistent(&rules.settings.variables, key, &value)?;
				progress(Change::Variable(key.into(), value, persist))?
			}
			12 if version >= 2 => Action::DriveCharacter {
				target: handle()?,
				movement_xz: [r.float()?, r.float()?],
				jump_held: r.boolean()?,
			},
			13 | 25 if version >= 2 => {
				let blend = if tag == 25 {
					let ctx = tick.ok_or("Camera blend requires a live scene")?;
					Some(super::camera_blend::Blend::start(ctx.camera, r.integer()?)?)
				} else {
					None
				};
				out.push(progress(Change::Blend(blend))?);
				Action::SelectCamera {
					entity: if key.is_empty() {
						None
					} else {
						Some(entity()?)
					},
				}
			}
			14 if version >= 2 => Action::AttachToView { entity: entity()? },
			15 if version >= 2 => Action::PlayAnimation {
				entity: entity()?,
				clip_index: r.integer()?,
				looping: r.boolean()?,
			},
			16 if version >= 2 => {
				let parameter = *engine_core::material::MaterialFloat::ALL
					.get(r.byte()? as usize)
					.ok_or("Invalid material parameter")?;
				Action::SetMaterialFloat {
					target: handle()?,
					parameter,
					value: r.float()?,
					duration_ticks: r.integer()?,
				}
			}
			17 if version >= 2 => Action::SetLocalYaw {
				entity: entity()?,
				radians: r.float()?,
			},
			18 if version >= 2 => Action::ApplyRigidBodyImpulse {
				target: handle()?,
				impulse: r.vector()?,
			},
			10 if version >= 2
				&& events.len() < 24
				&& rules.settings.events.iter().any(|id| id == key) =>
			{
				events.push(super::SpatialEvent {
					name: key.into(),
					position: r.vector()?,
					value: r.integer()? as i32,
				});
				continue;
			}
			11 if version >= 2 && rules.settings.runtime.iter().any(|id| id == key) => {
				progress(Change::Runtime(key.into(), r.integer()? as i32))?
			}
			0 if valid_id(key)
				&& !rules.settings.variables.contains_key(key)
				&& !rules.settings.runtime.iter().any(|id| id == key) =>
			{
				progress(Change::Set(key.into(), r.integer()? as i32))?
			}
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
			5 | 22 if tag == 5 || version >= 2 => {
				if travel {
					return Err("Only one gameplay scene request per step".into());
				}
				travel = true;
				let scene_id = SceneId::new(key)?;
				if version >= 2 {
					let arrival = if tag == 22 {
						let a = super::arrivals::Arrival {
							scene: scene_id.clone(),
							name: r.text(64)?.into(),
						};
						a.resolve(&rules.settings)?;
						Some(a)
					} else {
						None
					};
					out.push(progress(Change::Arrival(arrival))?);
				}
				Action::RequestScene { scene_id }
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
		};
		out.push(command);
	}
	if !r.0.is_empty() {
		return Err("Trailing gameplay response bytes".into());
	}
	if !entry && (clear_events || !events.is_empty()) {
		out.push(progress(Change::Events(rules.scene.clone(), events))?);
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

fn extension(
	w: &mut GameWriter,
	rules: &Rules,
	state: &Progress,
	tick: Option<&GameplayContext<'_>>,
) -> Result<Option<TargetRay>, String> {
	w.integer((state.variables().len() + state.temporary.len()) as u32);
	for (id, value) in state.variables().iter().chain(&state.temporary) {
		w.text(id);
		value.write(w);
	}
	w.integer(state.runtime.len() as u32);
	for (key, value) in &state.runtime {
		w.text(key);
		w.integer(*value as u32);
	}
	let events = if tick.is_some() {
		state.events_for(&rules.scene)
	} else {
		&[]
	};
	w.integer(events.len() as u32);
	for event in events {
		w.text(&event.name);
		w.vector(event.position);
		w.integer(event.value as u32);
	}
	let vectors: Vec<_> = rules
		.settings
		.actions
		.iter()
		.filter_map(|id| Some((id, tick?.input.action_vector(routed(rules, state, id))?)))
		.collect();
	w.integer(vectors.len() as u32);
	for (id, [x, y]) in vectors {
		w.text(id);
		w.float(x);
		w.float(y);
	}
	let characters: Vec<_> = rules
		.settings
		.objects
		.iter()
		.filter_map(|id| Some((id, tick?.character_state(id)?)))
		.collect();
	w.integer(characters.len() as u32);
	for (id, c) in characters {
		w.text(id.as_str());
		w.byte(c.grounded.into());
		w.byte(c.crouched.into());
		w.vector(c.applied_delta);
		for key in [&c.support, &c.blocked_by, &c.stand_blocked_by] {
			w.text(key.as_ref().map_or("", EntityKey::as_str));
		}
	}
	let sample = tick.and_then(|ctx| ctx.input.pointer_sample());
	w.byte(sample.is_some().into());
	if let (Some([x, y, _]), Some(ctx)) = (sample, tick) {
		w.float(x);
		w.float(y);
		for v in ctx.input.pointer_delta() {
			w.float(v);
		}
	}
	let Some((ctx, settings)) = tick.zip(rules.settings.targeting.as_ref()) else {
		w.byte(0);
		return Ok(None);
	};
	let (origin, direction) = if settings.center {
		let p = glam::Vec3::from_array(ctx.camera.position);
		let dir = (glam::Vec3::from_array(ctx.camera.target()) - p)
			.try_normalize()
			.ok_or("Invalid aim direction")?;
		(p + dir * ctx.camera.near, dir)
	} else if let Some([x, y, aspect]) = sample {
		let inv = ctx.camera.view_projection(aspect)?.inverse();
		let at = |z| inv.project_point3(glam::vec3(2. * x - 1., 2. * y - 1., z));
		let origin = at(0.);
		(
			origin,
			(at(0.5) - origin)
				.try_normalize()
				.ok_or("Invalid pointer ray")?,
		)
	} else {
		w.byte(0);
		return Ok(None);
	};
	w.byte(1);
	w.vector(origin.to_array());
	w.vector(direction.to_array());
	let hit = ctx.collisions.raycast(
		origin.to_array(),
		direction.to_array(),
		settings.distance,
		engine_core::collision::QueryFilter {
			mask: settings.mask,
			exclude: settings.exclude.as_ref(),
			..Default::default()
		},
	)?;
	w.byte(hit.is_some().into());
	if let Some(hit) = &hit {
		w.text(hit.entity.as_str());
		w.vector(hit.position);
		w.vector(hit.normal);
		w.float(hit.distance);
	}
	Ok(Some(TargetRay {
		origin: origin.to_array(),
		end: hit.as_ref().map_or_else(
			|| (origin + direction * settings.distance).to_array(),
			|h| h.position,
		),
		distance: hit.as_ref().map_or(settings.distance, |h| h.distance),
		normal: hit.as_ref().map(|h| h.normal),
		entity: hit.map(|h| h.entity),
	}))
}
