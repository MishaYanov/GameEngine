//! Event-triggered presentation cues advanced only by committed simulation ticks.
use super::{Progress, Rules, Settings, SpatialEvent, progress::Change};
use engine_core::{
	EntityKey,
	components::{ParticleBurstSettings, ParticleEmitterSettings},
	material::MaterialFloat,
	scene_catalog::SceneId,
	simulation_session::{ActionWriter, GameplayContext, SimulationAction},
};
use serde::Deserialize;

const MAX_CUES: usize = 64;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Cue {
	event: String,
	#[serde(default)]
	cancel_event: Option<String>,
	#[serde(default)]
	repeat_ticks: u16,
	#[serde(default)]
	motion: Motion,
	tick: u16,
	action: Response,
}

#[derive(Default, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Motion {
	#[default]
	Always,
	Full,
	Reduced,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Response {
	Audio { binding: String },
	Feedback { binding: String, value: i32 },
	Lens {
		degrees: f32,
		duration_ticks: u16,
	},
	Visible {
		entity: EntityKey,
		visible: bool,
	},
	Animation {
		entity: EntityKey,
		clip_index: u32,
		looping: bool,
	},
	Light {
		entity: EntityKey,
		enabled: bool,
		intensity: f32,
		color: [f32; 3],
	},
	Material {
		entity: EntityKey,
		parameter: MaterialFloat,
		value: f32,
		duration_ticks: u32,
	},
	Burst {
		count: u16,
		color: [f32; 3],
	},
}

impl Cue {
	pub(super) fn changes_lens(&self) -> bool {
		matches!(self.action, Response::Lens { .. })
	}
}
impl Response {
	fn validate(&self, settings: &Settings) -> Result<(), String> {
		let target = match self {
			Self::Audio { binding } => {
				return settings.events.contains(binding).then_some(())
					.ok_or_else(|| format!("Undeclared audio event {binding}"));
			}
			Self::Feedback { binding, .. } => {
				return settings.runtime.contains(binding).then_some(())
					.ok_or_else(|| format!("Undeclared UI runtime value {binding}"));
			}
			Self::Lens {
				degrees,
				duration_ticks,
			} => {
				return if (-45.0..=45.0).contains(degrees) && *duration_ticks > 0 {
					Ok(())
				} else {
					Err("Lens pulse requires ±45 degrees or less and a positive duration".into())
				};
			}
			Self::Visible { entity, .. } | Self::Animation { entity, .. } => entity,
			Self::Light {
				entity,
				intensity,
				color,
				..
			} => {
				if !(0.0..=1_000_000.0).contains(intensity)
					|| color.iter().any(|c| !(0.0..=1.0).contains(c))
				{
					return Err(
						"Expected linear RGB channels from 0 to 1 and intensity from 0 to 1000000"
							.into(),
					);
				}
				entity
			}
			Self::Material {
				entity,
				parameter,
				value,
				duration_ticks,
			} => {
				parameter.validate_transition(*value, *duration_ticks)?;
				entity
			}
			Self::Burst { count, color } => return burst(*count, *color).validate(),
		};
		if !settings.objects.contains(target) {
			return Err(format!("Undeclared gameplay object {}", target.as_str()));
		}
		Ok(())
	}

	fn action(
		&self,
		position: [f32; 3],
		ctx: &GameplayContext<'_>,
	) -> Result<SimulationAction, String> {
		Ok(match self {
			Self::Lens { .. } | Self::Audio { .. } | Self::Feedback { .. } => {
				return Err("Expected a world effect".into());
			}
			Self::Visible { entity, visible } => SimulationAction::SetVisible {
				entity: entity.clone(),
				visible: *visible,
			},
			Self::Animation {
				entity,
				clip_index,
				looping,
			} => SimulationAction::PlayAnimation {
				entity: entity.clone(),
				clip_index: *clip_index,
				looping: *looping,
			},
			Self::Light {
				entity,
				enabled,
				intensity,
				color,
			} => SimulationAction::SetLight {
				entity: entity.clone(),
				enabled: *enabled,
				intensity: *intensity,
				color: *color,
			},
			Self::Material {
				entity,
				parameter,
				value,
				duration_ticks,
			} => SimulationAction::SetMaterialFloat {
				target: ctx
					.runtime_handle(entity)
					.ok_or_else(|| format!("Missing live material target {}", entity.as_str()))?,
				parameter: *parameter,
				value: *value,
				duration_ticks: *duration_ticks,
			},
			Self::Burst { count, color } => SimulationAction::EmitParticleBurst {
				position,
				settings: burst(*count, *color),
			},
		})
	}
}

#[derive(Clone, Default, PartialEq)]
pub struct Timeline {
	scene: Option<SceneId>,
	pending: Vec<Pending>,
	lens: Option<Lens>,
}

#[derive(Clone, PartialEq)]
struct Pending {
	cue: usize,
	left: u16,
	position: [f32; 3],
}

#[derive(Clone, Copy, PartialEq)]
struct Lens {
	cue: usize,
	degrees: f32,
	duration: u16,
	left: u16,
}

impl Timeline {
	pub(super) fn apply_lens(&self, scene: &SceneId, camera: &mut engine_core::Camera) {
		if let Some(lens) = self.lens
			&& self.scene.as_ref() == Some(scene)
			&& camera.projection.is_perspective()
		{
			let remaining = f32::from(lens.left) / f32::from(lens.duration);
			camera.vertical_fov = (camera.vertical_fov
				+ lens.degrees.to_radians() * remaining * remaining)
				.clamp(0.01, std::f32::consts::PI - 0.01);
		}
	}
	pub(super) fn retained_bytes(&self) -> usize {
		self.pending.capacity() * size_of::<Pending>()
			+ self.scene.as_ref().map_or(0, |id| id.as_str().len())
	}

	/// One pending instance per cue bounds memory even when retriggered each
	/// tick. Immediate bursts still use each event's own world position.
	fn advance(
		&self,
		scene: &SceneId,
		rules: &Settings,
		events: &[SpatialEvent],
		mut fire: impl FnMut(&Response, [f32; 3]) -> Result<(), String>,
	) -> Result<Self, String> {
		let cues = &rules.effects;
		let cancelled = |cue: &Cue| cue.cancel_event.as_ref()
			.is_some_and(|name| events.iter().any(|event| &event.name == name));
		let mut next = Self::default();
		if self.scene.as_ref() == Some(scene)
			&& let Some(lens) = self.lens
			&& lens.left > 1
			&& !cancelled(&cues[lens.cue])
		{
			next.lens = Some(Lens {
				left: lens.left - 1,
				..lens
			});
		}
		let mut dispatch = |cue: usize, action: &Response, position| {
			if let Response::Lens {
				degrees,
				duration_ticks,
			} = *action
			{
				next.lens = Some(Lens {
					cue,
					degrees,
					duration: duration_ticks,
					left: duration_ticks,
				});
				Ok(())
			} else {
				fire(action, position)
			}
		};
		for (index, cue) in cues.iter().enumerate() {
			if cancelled(cue)
				|| rules.reduced_motion && (cue.motion == Motion::Full || cue.changes_lens())
				|| !rules.reduced_motion && cue.motion == Motion::Reduced
			{
				continue;
			}
			let mut triggers = events.iter().filter(|e| e.name == cue.event);
			let (left, position) = if let Some(event) = triggers.next_back() {
				if cue.tick == 0 {
					for earlier in triggers {
						dispatch(index, &cue.action, earlier.position)?;
					}
				}
				(cue.tick, event.position)
			} else if self.scene.as_ref() == Some(scene)
				&& let Some(item) = self.pending.iter().find(|item| item.cue == index)
			{
				(item.left - 1, item.position)
			} else {
				continue;
			};
			let left = if left == 0 {
				dispatch(index, &cue.action, position)?;
				cue.repeat_ticks
			} else {
				left
			};
			if left != 0 {
				next.pending.push(Pending {
					cue: index,
					left,
					position,
				});
			}
		}
		if !next.pending.is_empty() || next.lens.is_some() {
			next.scene = Some(scene.clone());
		}
		Ok(next)
	}
}

fn burst(count: u16, color: [f32; 3]) -> ParticleBurstSettings {
	ParticleBurstSettings {
		count,
		settings: ParticleEmitterSettings {
			color,
			..Default::default()
		},
	}
}

pub(super) fn validate(settings: &Settings) -> Result<(), String> {
	if settings.effects.len() > MAX_CUES {
		return Err(format!("Expected at most {MAX_CUES} gameplay effect cues"));
	}
	for (i, cue) in settings.effects.iter().enumerate() {
		if cue.cancel_event.as_ref().is_some_and(|id| id == &cue.event || !settings.events.contains(id))
			|| cue.repeat_ticks > 0 && cue.cancel_event.is_none()
			|| cue.motion == Motion::Reduced && cue.changes_lens()
		{
			return Err(format!("Effect {} needs a distinct declared stop event for repetition and a non-lens reduced alternative", i + 1));
		}
		if !settings.events.contains(&cue.event) {
			return Err(format!(
				"Effect {} references undeclared event {}",
				i + 1,
				cue.event
			));
		}
		cue.action
			.validate(settings)
			.map_err(|error| format!("Effect {} for {}: {error}", i + 1, cue.event))?;
	}
	Ok(())
}

pub(super) fn plan(
	rules: &Rules,
	ctx: &GameplayContext<'_>,
	out: &mut ActionWriter<'_>,
) -> Result<(), String> {
	if rules.settings.effects.is_empty() {
		return Ok(());
	}
	let state = ctx
		.progress
		.get::<Progress>()
		.ok_or("Missing gameplay state")?;
	let events = state.events_for(&rules.scene);
	if events.is_empty() && state.effects.pending.is_empty() && state.effects.lens.is_none() {
		return Ok(());
	}
	let next = state.effects.advance(
		&rules.scene,
		&rules.settings,
		events,
		|response, position| match response {
			Response::Audio { binding } => out.push_progress::<Progress>(Change::Audio(SpatialEvent {
				name: binding.clone(), position, value: 0,
			})),
			Response::Feedback { binding, value } => {
				out.push_progress::<Progress>(Change::Runtime(binding.clone(), *value))
			}
			_ => out.push(response.action(position, ctx)?),
		},
	)?;
	if next != state.effects {
		out.push_progress::<Progress>(Change::Effects(next))?;
	}
	Ok(())
}

#[cfg(test)]
mod tests {
	use super::*;
	use engine_core::game_progress::ProgressAction;
	use serde_json::json;

	fn settings(actions: serde_json::Value) -> Settings {
		serde_json::from_value(json!({
			"objects":["lamp"],"events":["impact"],"effects":actions
		}))
		.unwrap()
	}

	fn cue(tick: u16, count: u16) -> serde_json::Value {
		json!({"event":"impact","tick":tick,"action":{"kind":"burst","count":count,"color":[1.,0.,0.]}})
	}

	fn impact(x: f32) -> SpatialEvent {
		SpatialEvent {
			name: "impact".into(),
			position: [x, 0., 0.],
			value: 0,
		}
	}

	#[test]
	fn audio_and_feedback_require_declared_bindings() {
		let mut rules = settings(json!([
			{"event":"impact","tick":0,"action":{"kind":"audio","binding":"ping"}},
			{"event":"impact","tick":1,"action":{"kind":"feedback","binding":"flash","value":1}}
		]));
		assert!(validate(&rules).unwrap_err().contains("ping"));
		rules.events.push("ping".into());
		assert!(validate(&rules).unwrap_err().contains("flash"));
		rules.runtime.push("flash".into());
		validate(&rules).unwrap();
	}

	#[test]
	fn lens_pulse_recovers_without_mutating_the_authored_camera() {
		let rules = settings(
			json!([{"event":"impact","tick":0,"action":{"kind":"lens","degrees":12.0,"duration_ticks":2}}]),
		);
		validate(&rules).unwrap();
		let scene = SceneId::new("yard").unwrap();
		let mut state = Timeline::default();
		for (events, expected) in [(vec![impact(0.)], 72.), (vec![], 63.), (vec![], 60.)] {
			state = state
				.advance(&scene, &rules, &events, |_, _| panic!())
				.unwrap();
			let mut camera = engine_core::Camera::default();
			state.apply_lens(&scene, &mut camera);
			assert!((camera.vertical_fov.to_degrees() - expected).abs() < 0.001);
		}
	}
	#[test]
	fn ticks_preserve_order_position_and_scene_isolation_even_after_retrigger() {
		let a = SceneId::new("a").unwrap();
		let b = SceneId::new("b").unwrap();
		let rules = settings(json!([cue(2, 2), cue(0, 1), cue(2, 3)]));
		validate(&rules).unwrap();
		let mut fired = Vec::new();
		let mut step = |state: &Timeline, scene: &SceneId, events: &[SpatialEvent]| {
			state
				.advance(scene, &rules, events, |action, pos| {
					let Response::Burst { count, .. } = action else {
						panic!()
					};
					fired.push((*count, pos[0]));
					Ok(())
				})
				.unwrap()
		};
		let first = step(&Timeline::default(), &a, &[impact(1.), impact(2.)]);
		assert!(step(&first, &b, &[]).pending.is_empty());
		let restart = step(&first, &a, &[impact(3.)]);
		let wait = step(&restart, &a, &[]);
		assert_eq!(wait.pending.len(), 2);
		assert!(step(&wait, &a, &[]).pending.is_empty());
		assert_eq!(fired, [(1, 1.), (1, 2.), (1, 3.), (2, 3.), (3, 3.)]);
	}

	#[test]
	fn repeated_tracks_stop_and_reduced_cues_replace_full_motion() {
		let scene = SceneId::new("yard").unwrap();
		let mut rules = settings(json!([cue(0, 1), cue(0, 2)]));
		rules.events.push("stop".into());
		rules.effects[0].repeat_ticks = 2;
		assert!(validate(&rules).is_err());
		rules.effects[0].cancel_event = Some("stop".into());
		rules.effects[0].motion = Motion::Full;
		rules.effects[1].motion = Motion::Reduced;
		validate(&rules).unwrap();
		let mut fired = vec![];
		let mut fire = |response: &Response, _| {
			if let Response::Burst { count, .. } = response { fired.push(*count); }
			Ok(())
		};
		let mut state = Timeline::default();
		for events in [vec![impact(0.)], vec![], vec![], vec![SpatialEvent {name: "stop".into(), ..impact(0.)}]] {
			state = state.advance(&scene, &rules, &events, &mut fire).unwrap();
		}
		assert!(state.pending.is_empty());
		rules.reduced_motion = true;
		state.advance(&scene, &rules, &[impact(0.)], fire).unwrap();
		assert_eq!(fired, [1, 1, 2]);
	}

	#[test]
	fn all_pending_cues_fit_a_single_rollback_safe_action() {
		let rules = settings(json!(vec![cue(65535, 1); MAX_CUES]));
		validate(&rules).unwrap();
		let scene = SceneId::new("s".repeat(256)).unwrap();
		let state = Timeline::default()
			.advance(&scene, &rules, &[impact(4.)], |_, _| panic!())
			.unwrap();
		assert_eq!(state.pending.len(), MAX_CUES);
		ProgressAction::new::<Progress>(Change::Effects(state)).unwrap();
	}

	#[test]
	fn validation_rejects_malformed_and_undeclared_responses() {
		for action in [
			json!({"kind":"visible","visible":true,"entity":"missing"}),
			json!({"kind":"material","entity":"lamp","parameter":"saturation","value":2,"duration_ticks":4}),
			json!({"kind":"light","entity":"lamp","enabled":true,"color":[0,0,-1],"intensity":1}),
			json!({"kind":"burst","color":[1,1,1],"count":193}),
		] {
			assert!(
				validate(&settings(
					json!([{"tick":0,"event":"impact","action":action}])
				))
				.is_err()
			);
		}
		let mut missing = settings(json!([cue(0, 1)]));
		missing.events.clear();
		assert!(validate(&missing).is_err());
		assert!(validate(&settings(json!(vec![cue(0, 1); MAX_CUES + 1]))).is_err());
	}
}
