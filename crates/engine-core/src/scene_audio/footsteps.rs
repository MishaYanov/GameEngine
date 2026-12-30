//! Grounded distance drives a single step per actor, regardless of render rate.
use super::{
	AudioEventBinding, AudioOnsetCause, CommittedAudioOnset, EntityKey, RuntimeWorld, record_onset,
};
use crate::character_controller::CharacterRuntime;
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone)]
pub(crate) struct Footsteps {
	sources: Arc<BTreeMap<EntityKey, Surfaces>>,
	distance: BTreeMap<EntityKey, f32>,
}

#[derive(Default)]
struct Surfaces {
	fallback: Option<Step>,
	by_collider: BTreeMap<EntityKey, Step>,
}

struct Step {
	source: EntityKey,
	meters: f32,
}

impl Footsteps {
	pub(crate) fn replay_state(&self) -> Option<&BTreeMap<EntityKey, f32>> {
		(!self.distance.is_empty()).then_some(&self.distance)
	}

	pub(crate) fn refreshed(&self, world: &RuntimeWorld) -> Result<Self, String> {
		let mut next = Self::new(world)?;
		for (actor, distance) in &self.distance {
			if next.sources.contains_key(actor) {
				next.distance.insert(actor.clone(), *distance);
			}
		}
		Ok(next)
	}

	pub(crate) fn new(world: &RuntimeWorld) -> Result<Self, String> {
		let mut sources = BTreeMap::<_, Surfaces>::new();
		for entity in &world.data().entities {
			let Some(audio) = entity.audio_source.as_ref().filter(|s| s.enabled) else {
				continue;
			};
			let Some(AudioEventBinding::Footstep {
				actor,
				surface,
				step_cm,
			}) = &audio.settings.event
			else {
				continue;
			};
			let motor = world
				.entity_index(actor)
				.and_then(|i| world.data().entities[i].character_controller.as_ref());
			if !motor.is_some_and(|motor| motor.enabled) {
				return Err(format!(
					"Footsteps require an enabled character controller on {}",
					actor.as_str()
				));
			}
			if let Some(key) = surface
				&& !world
					.entity_index(key)
					.is_some_and(|i| world.data().entities[i].collider.is_some())
			{
				return Err(format!(
					"Footstep surface {} requires a collider",
					key.as_str()
				));
			}
			let surfaces = sources.entry(actor.clone()).or_default();
			let step = Step {
				source: entity.key.clone(),
				meters: f32::from(*step_cm) / 100.,
			};
			let previous = match surface {
				Some(key) => surfaces.by_collider.insert(key.clone(), step),
				None => surfaces.fallback.replace(step),
			};
			if previous.is_some() {
				return Err(format!("Duplicate footstep surface for {}", actor.as_str()));
			}
		}
		Ok(Self {
			sources: Arc::new(sources),
			distance: BTreeMap::new(),
		})
	}

	pub(crate) fn step(
		&mut self,
		world: &RuntimeWorld,
		characters: &CharacterRuntime,
		tick: u64,
		output: &mut Vec<CommittedAudioOnset>,
	) {
		for (actor, surfaces) in self.sources.iter() {
			let Some(motion) = characters
				.state(actor)
				.filter(|state| state.grounded && state.tick == tick)
			else {
				self.distance.remove(actor);
				continue;
			};
			let Some(surface) = &motion.support else {
				continue;
			};
			let Some(step) = surfaces.select(surface) else {
				self.distance.remove(actor);
				continue;
			};
			let [x, _, z] = motion.applied_delta;
			if x == 0. && z == 0. {
				continue;
			}
			if !self.distance.contains_key(actor) {
				self.distance.insert(actor.clone(), 0.);
			}
			let distance = self
				.distance
				.get_mut(actor)
				.expect("initialized step distance");
			if !step.crosses(distance, x.hypot(z)) {
				continue;
			}
			let Some(position) = world.entity_world_position(actor) else {
				continue;
			};
			record_onset(
				world,
				&step.source,
				tick,
				AudioOnsetCause::Footstep {
					actor: actor.clone(),
					surface: surface.clone(),
					position,
					pitch_cents: 0,
				},
				output,
			);
		}
	}
}

impl Surfaces {
	fn select(&self, key: &EntityKey) -> Option<&Step> {
		self.by_collider.get(key).or(self.fallback.as_ref())
	}
}

impl Step {
	fn crosses(&self, distance: &mut f32, delta: f32) -> bool {
		if delta <= 0. {
			return false;
		}
		*distance += delta;
		if *distance < self.meters {
			return false;
		}
		*distance %= self.meters;
		true
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn grounded_steps_match_catch_up_and_ignore_airborne_movement() {
		use crate::{
			Key, SceneData,
			asset_catalog::AssetId,
			audio_clip::AudioClipRef,
			character_controller::CharacterControllerComponent,
			components::{
				AudioSourceComponent, AudioSourcePlayback, AudioSourceSettings, ComponentId,
			},
			input::{GameInputBinding, InputProfile},
			project::ProjectData,
			scene_data::{CURRENT_SCHEMA_VERSION, ColliderData, EntityData},
			simulation_session::SimulationSession,
		};
		let key = |s: &str| EntityKey::new(s).unwrap();
		let body = |name: &str, y, half_extents| {
			let mut entity = EntityData::new(key(name), name, "unused.glb");
			entity.transform.position[1] = y;
			entity.with_collider(Some(ColliderData::Box {
				half_extents,
				offset: [0.; 3],
				interaction: Default::default(),
			}))
		};
		let mut actor = body("walker", 0.901, [0.3, 0.9, 0.3]);
		actor.character_controller = Some(CharacterControllerComponent {
			id: ComponentId::new("motor").unwrap(),
			enabled: true,
			settings: Default::default(),
		});
		let source = |name: &str, surface| {
			let mut entity = EntityData::new(key(name), name, "unused.glb");
			entity.audio_source = Some(Box::new(AudioSourceComponent {
				id: ComponentId::new("audio").unwrap(),
				enabled: true,
				settings: AudioSourceSettings {
					clip: Some(AudioClipRef {
						asset: AssetId::generate(),
					}),
					playback: AudioSourcePlayback::OnEvent,
					event: Some(AudioEventBinding::Footstep {
						actor: key("walker"),
						surface,
						step_cm: 30,
					}),
					..Default::default()
				},
			}));
			entity
		};
		let scene = Arc::new(SceneData {
			schema_version: CURRENT_SCHEMA_VERSION,
			entities: vec![
				actor,
				body("bridge", -0.5, [20., 0.5, 20.]),
				source("default", None),
				source("wood", Some(key("bridge"))),
			],
			bindings: Default::default(),
			camera: Default::default(),
			default_game_camera: None,
			lights: Vec::new(),
			organization: Default::default(),
			navigation: None,
			environment: Default::default(),
		});
		let mut project = ProjectData::for_scene("Steps", "scenes/main.json", &scene).unwrap();
		project.input_profile = Some(InputProfile {
			actions: vec![GameInputBinding {
				id: "jump".into(),
				key: Key::Space,
				animation_parameter: None,
			}],
			..Default::default()
		});
		let walk = |batch: usize| {
			let mut session = SimulationSession::new(project.clone(), scene.clone()).unwrap();
			assert!(session.tick(1. / 60.).unwrap().audio_onsets.is_empty());
			session
				.set_character_input(&key("walker"), [1., 0.], false)
				.unwrap();
			let mut onsets = Vec::new();
			for _ in 0..24 / batch {
				onsets.extend(session.tick(batch as f64 / 60.).unwrap().audio_onsets);
			}
			session
				.set_character_input(&key("walker"), [1., 0.], true)
				.unwrap();
			for _ in 0..10 {
				assert!(session.tick(1. / 60.).unwrap().audio_onsets.is_empty());
			}
			onsets
		};
		let steps = walk(1);
		assert!(steps.len() >= 3);
		assert!(steps.iter().all(|onset| onset.voice.entity == key("wood") &&
			matches!(&onset.cause, AudioOnsetCause::Footstep {surface, position, ..} if surface == &key("bridge") && position[0] > 0.)));
		assert_eq!(walk(4), steps);
	}

	#[test]
	fn collider_overrides_default_and_stationary_frames_do_not_step() {
		let key = |s| EntityKey::new(s).unwrap();
		let step = |s| Step {
			source: key(s),
			meters: 0.8,
		};
		let surfaces = Surfaces {
			fallback: Some(step("dirt")),
			by_collider: BTreeMap::from([(key("bridge"), step("wood"))]),
		};
		assert_eq!(surfaces.select(&key("road")).unwrap().source, key("dirt"));
		let selected = surfaces.select(&key("bridge")).unwrap();
		assert_eq!(selected.source, key("wood"));
		let mut distance = 0.;
		assert!(!selected.crosses(&mut distance, 0.5));
		assert!(!selected.crosses(&mut distance, 0.));
		assert!(selected.crosses(&mut distance, 0.5));
		assert!((distance - 0.2).abs() < 1e-5);
	}
}
