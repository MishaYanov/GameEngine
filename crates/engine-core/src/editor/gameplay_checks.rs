//! Run the active document through the normal gameplay factory on a detached
//! fixed-step session. No renderer, save operations, or live input are involved.
use super::EditorSession;
use crate::input::ActionBinding;
use glam::Vec3;
use serde::Serialize;
use std::{
	collections::HashSet,
	sync::atomic::{AtomicBool, Ordering},
	time::{Duration, Instant},
};

#[derive(Debug, Serialize)]
pub struct GameplayEvidence {
	pub ticks: u32,
	pub fixed_hz: u32,
	pub checks: Vec<GameplayCheck>,
}

#[derive(Debug, Serialize)]
pub struct GameplayCheck {
	pub name: &'static str,
	pub passed: bool,
	pub detail: String,
}

impl GameplayEvidence {
	pub fn record(&mut self, name: &'static str, passed: bool, detail: impl Into<String>) {
		self.checks.push(GameplayCheck {
			name,
			passed,
			detail: detail.into(),
		});
	}
}

impl EditorSession {
	/// Cloning the documents is deferred until the caller leaves the editor lock.
	pub fn capture_gameplay_checks(
		&self,
	) -> Result<
		impl FnOnce(&AtomicBool) -> Result<GameplayEvidence, String> + Send + 'static + use<>,
		String,
	> {
		self.capture_gameplay_checks_with(|_, _, _| Ok(()))
	}

	/// Run an optional game-specific route on the same detached documents.
	pub fn capture_gameplay_checks_with<F>(
		&self,
		route: F,
	) -> Result<
		impl FnOnce(&AtomicBool) -> Result<GameplayEvidence, String> + Send + 'static + use<F>,
		String,
	>
	where
		F: FnOnce(&mut EditorSession, &AtomicBool, &mut GameplayEvidence) -> Result<(), String>
			+ Send
			+ 'static,
	{
		self.require_edit()?;
		self.require_no_transaction()?;
		if self
			.project
			.world_regions
			.iter()
			.any(|cell| cell.scene == self.active_scene_id)
		{
			return Err("Open the persistent scene to check gameplay.".into());
		}
		let data = self.authored_document();
		let project = self.project_document();
		let scene_id = self.active_scene_id.clone();
		let module = self.module_resolver.clone();
		let terrain = self.terrain_collider_resolver.clone();
		let animation = self.animation_resolver.clone();
		let animator = self.animator_resolver.clone();
		let inputs = self.input_actions_resolver.clone();
		let graphs = self.control_graph_resolver.clone();
		Ok(move |cancelled: &AtomicBool| {
			if cancelled.load(Ordering::Acquire) {
				return Err("Check cancelled".into());
			}
			let mut sim =
				EditorSession::for_project_scene((*data).clone(), (*project).clone(), scene_id)?;
			sim.module_resolver = module;
			sim.terrain_collider_resolver = terrain;
			sim.animation_resolver = animation;
			sim.animator_resolver = animator;
			sim.input_actions_resolver = inputs;
			sim.control_graph_resolver = graphs;
			let mut evidence = sim.check_active_gameplay(cancelled)?;
			route(&mut sim, cancelled, &mut evidence)?;
			Ok(evidence)
		})
	}

	fn check_active_gameplay(
		&mut self,
		cancelled: &AtomicBool,
	) -> Result<GameplayEvidence, String> {
		let hz = self.project.fixed_hz;
		let mut report = GameplayEvidence {
			ticks: 0,
			fixed_hz: hz,
			checks: vec![],
		};
		let start = Instant::now();
		let check = || {
			if cancelled.load(Ordering::Acquire) {
				return Err("Check cancelled".to_owned());
			}
			if start.elapsed() > Duration::from_secs(15) {
				return Err("Gameplay check timed out. Try a smaller scene.".into());
			}
			Ok(())
		};
		let status = self.game_builder_status();
		report.record(
			"Player",
			status.player,
			if status.player {
				"Active local player"
			} else {
				"Set up a local player in Game Builder"
			},
		);
		if !status.player {
			return Ok(report);
		}
		let draft = self.game_builder_current();
		let controller = self
			.data
			.local_player()
			.and_then(|p| p.character_controller.as_ref());
		let expects_jump = controller.is_some_and(|c| c.settings.jump_speed > 0.);
		let jump_action = controller.map(|c| c.settings.jump_action.clone());
		let spawn = self.data.local_player().unwrap().transform.position;
		report.record(
			"Camera",
			status.camera,
			if status.camera {
				"Player camera is configured"
			} else {
				"Check the active game camera"
			},
		);
		report.record(
			"Spawn",
			status.spawn,
			if status.spawn {
				"Player starts on supported ground"
			} else {
				"Review player placement and collision"
			},
		);
		let npc = self.data.bindings.get("game_builder_npc").cloned();
		let gate = self.data.bindings.get("game_builder_door").cloned();
		let supply = self.data.bindings.get("game_builder_supply").cloned();
		let entity_position = |sim: &EditorSession, key: &crate::EntityKey| {
			sim.render_world()?
				.data()
				.entities
				.iter()
				.find(|e| &e.key == key)
				.map(|e| Vec3::from_array(e.transform.position))
		};
		let collides = |sim: &EditorSession, target: Option<&crate::EntityKey>| {
			let key = target?;
			sim.render_world()?
				.data()
				.entities
				.iter()
				.find(|e| &e.key == key)
				.map(|e| e.collision_enabled)
		};
		let position = |sim: &EditorSession| {
			sim.render_world()
				.and_then(|w| w.data().local_player())
				.map(|p| Vec3::from_array(p.transform.position))
				.filter(|p| p.is_finite())
				.ok_or("The simulation lost its local player")
		};
		let step =
			|sim: &mut EditorSession, codes: &HashSet<String>, tick: u32| -> Result<(), String> {
				check()?;
				let scope = sim
					.local_input_scope()
					.ok_or("The player did not accept local input")?;
				if !sim.submit_ordered_play_controls_from_codes(
					&scope,
					u64::from(tick) + 1,
					codes,
					Default::default(),
					Default::default(),
				)? {
					return Err("Input ownership changed during the check".into());
				}
				sim.tick(1.0 / f64::from(hz))?;
				Ok(())
			};
		check()?;
		self.start_play()?;
		// An Input Actions asset takes precedence over the legacy project keymap in Play.
		let (forward, jump) = if let Some(map) = self.play_input_action_map() {
			let key_for = |name: &str| {
				map.actions
					.iter()
					.find(|a| a.id == name)?
					.bindings
					.iter()
					.find_map(|binding| match binding {
						ActionBinding::KeyboardVector { keys } => {
							Some(keys.positive_y.physical_code())
						}
						ActionBinding::Key { key } => Some(key.physical_code()),
						_ => None,
					})
			};
			(key_for("move"), jump_action.as_deref().and_then(key_for))
		} else {
			(
				Some(
					draft
						.movement
						.unwrap_or_default()
						.positive_y
						.physical_code(),
				),
				Some(draft.jump_key.physical_code()),
			)
		};
		let Some(forward) = forward else {
			report.record(
				"Movement",
				false,
				"The automatic route requires a keyboard binding for move.",
			);
			self.stop_play();
			return Ok(report);
		};
		let initial = position(self)?;
		let first_npc = npc.as_ref().and_then(|k| entity_position(self, k));
		let locked = collides(self, gate.as_ref());
		let available = collides(self, supply.as_ref());
		let codes = HashSet::from([forward.clone()]);
		let mut moved = 0f32;
		let mut lowest = initial.y;
		for tick in 0..(hz * 2).min(480) {
			step(self, &codes, tick)?;
			report.ticks += 1;
			let current = position(self)?;
			moved = moved.max((current - initial).with_y(0.).length());
			lowest = lowest.min(current.y);
		}
		report.record(
			"Movement",
			moved > 0.05,
			format!("{forward} moved the player {moved:.2} m horizontally"),
		);
		let drop = initial.y - lowest;
		report.record(
			"Ground",
			drop < 5.,
			format!("Maximum fall below spawn on this route was {drop:.2} m"),
		);
		if let Some(key) = npc {
			let distance = first_npc
				.zip(entity_position(self, &key))
				.map(|(a, b)| a.distance(b))
				.unwrap_or_default();
			report.record(
				"NPC movement",
				distance > 0.01,
				format!("Follower displacement was {distance:.2} m"),
			);
		}
		if gate.is_some() {
			let opened = locked == Some(true) && collides(self, gate.as_ref()) == Some(false);
			report.record(
				"Key and door",
				opened,
				if opened {
					"Forward route opened the gate"
				} else {
					"The forward route did not open the gate. Check a custom route with Replay."
				},
			);
		}
		if let Some(pack) = &supply {
			if let Some(center) = entity_position(self, pack) {
				let reached = available == Some(true) && collides(self, Some(pack)) == Some(false);
				if reached || (center - initial).with_y(0.).length() <= moved + 0.5 {
					report.record(
						"Supply pickup",
						reached,
						if reached {
							"Forward route collected the supply pack"
						} else {
							"Pack was off this route or could not be collected. Review with Replay."
						},
					);
				}
			}
		}
		self.stop_play();
		check()?;
		self.start_play()?;
		let restarted = position(self)?.distance(Vec3::from_array(spawn)) < 0.01
			&& collides(self, gate.as_ref()) == locked
			&& collides(self, supply.as_ref()) == available;
		report.record(
			"Restart",
			restarted,
			if restarted {
				"Player and interaction state reset on a fresh run"
			} else {
				"Initial state differs after restarting"
			},
		);
		if expects_jump {
			let Some(jump) = jump else {
				report.record(
					"Jump",
					false,
					"The automatic route requires a keyboard binding for jump.",
				);
				self.stop_play();
				return Ok(report);
			};
			let mut peak = 0f32;
			let mut keys = HashSet::new();
			let base = position(self)?;
			for tick in 0..hz.min(240) {
				if tick == 2 {
					keys.insert(jump.clone());
				}
				if tick == 3 {
					keys.clear();
				}
				step(self, &keys, tick)?;
				report.ticks += 1;
				peak = peak.max(position(self)?.y - base.y);
			}
			report.record(
				"Jump",
				peak > 0.02,
				format!("{jump} raised the player by {peak:.2} m"),
			);
		}
		self.stop_play();
		Ok(report)
	}
}
