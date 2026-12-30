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
	tick: u16,
	action: Response,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Response {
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
			Self::Lens { .. } => {
				return Err("Lens pulse belongs to the presentation timeline".into());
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
		cues: &[Cue],
		events: &[SpatialEvent],
		mut fire: impl FnMut(&Response, [f32; 3]) -> Result<(), String>,
	) -> Result<Self, String> {
		let mut next = Self::default();
		if self.scene.as_ref() == Some(scene)
			&& let Some(lens) = self.lens
			&& lens.left > 1
		{
			next.lens = Some(Lens {
				left: lens.left - 1,
				..lens
			});
		}
		let mut dispatch = |action: &Response, position| {
			if let Response::Lens {
				degrees,
				duration_ticks,
			} = *action
			{
				next.lens = Some(Lens {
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
			let mut triggers = events.iter().filter(|e| e.name == cue.event);
			if cue.tick == 0 {
				for trigger in triggers {
					dispatch(&cue.action, trigger.position)?;
				}
				continue;
			}
			let (left, position) = if let Some(event) = triggers.next_back() {
				(cue.tick, event.position)
			} else if self.scene.as_ref() == Some(scene)
				&& let Some(item) = self.pending.iter().find(|item| item.cue == index)
			{
				(item.left - 1, item.position)
			} else {
				continue;
			};
			if left == 0 {
				dispatch(&cue.action, position)?;
			} else {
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
		&rules.settings.effects,
		events,
		|response, position| out.push(response.action(position, ctx)?),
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
	fn lens_pulse_recovers_without_mutating_the_authored_camera() {
		let rules = settings(
			json!([{"event":"impact","tick":0,"action":{"kind":"lens","degrees":12.0,"duration_ticks":2}}]),
		);
		validate(&rules).unwrap();
		let scene = SceneId::new("yard").unwrap();
		let mut state = Timeline::default();
		for (events, expected) in [(vec![impact(0.)], 72.), (vec![], 63.), (vec![], 60.)] {
			state = state
				.advance(&scene, &rules.effects, &events, |_, _| panic!())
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
				.advance(scene, &rules.effects, events, |action, pos| {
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
	fn all_pending_cues_fit_a_single_rollback_safe_action() {
		let rules = settings(json!(vec![cue(65535, 1); MAX_CUES]));
		validate(&rules).unwrap();
		let scene = SceneId::new("s".repeat(256)).unwrap();
		let state = Timeline::default()
			.advance(&scene, &rules.effects, &[impact(4.)], |_, _| panic!())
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
