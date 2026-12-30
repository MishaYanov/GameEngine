use super::*;
use crate::{
	InputState, Key,
	components::{InputActionsRef, NativeBehaviorSpec, PlayerMovementSpace},
	input::{
		ControlButton, GameKeyboardInput, HeldGameActions, InputActionKind, InputActionMap,
		PhysicalGamepadSample,
	},
};

#[derive(Clone)]
pub(super) struct PlayerControllerIntent {
	pub movement: [f32; 2],
	pub jump_held: bool,
	pub jump_pressed: bool,
}

pub type InputActionsResolver =
	Arc<dyn Fn(&SceneData) -> Result<Option<InputActionMap>, String> + Send + Sync>;

/// Validate sensor and stance buttons against the input source that supplies the
/// local player's buttons. An asset is resolved after simulation construction.
pub(super) fn validate_machine_actions(
	scene: &SceneData,
	project: &ProjectData,
	scene_id: &SceneId,
	map: Option<&InputActionMap>,
	layouts: Option<&super::conditional_input::ConditionalInputs>,
	graph: Option<&crate::input::CompiledControlGraph>,
) -> Result<(), String> {
	let local = scene
		.local_player()
		.and_then(|actor| actor.player_controller.as_ref());
	if map.is_none()
		&& local.is_some_and(|c| matches!(c.settings.input, InputActionsRef::Asset { .. }))
	{
		return Ok(());
	}
	if let Some(map) = map
		&& let Some(crouch) = scene
			.local_player()
			.and_then(|actor| actor.character_controller.as_ref())
			.and_then(|controller| controller.settings.crouch.as_ref())
	{
		let bound = |map: &InputActionMap| {
			map.actions.iter().any(|action| {
				action.id == crouch.action
					&& action.value == InputActionKind::Button
					&& !action.bindings.is_empty()
			})
		};
		if !layouts.map_or_else(
			|| bound(map),
			|layouts| layouts.any_layout_matches(scene_id, bound),
		) {
			return Err(format!(
				"Crouch requires a bound button {:?} in Input Actions",
				crouch.action
			));
		}
	}
	for owner in &scene.entities {
		for component in &owner.native_behaviors {
			let NativeBehaviorSpec::StateMachine { definition } = &component.behavior else {
				continue;
			};
			for input in &definition.inputs {
				let Some(action) = &input.action else {
					continue;
				};
				let source = if matches!(action.as_str(), "jump" | "attack")
					&& local.is_some_and(|controller| controller.settings.control_graph.is_some())
				{
					// The host resolves the controls graph after the action map.
					let Some(graph) = graph else { continue };
					graph.button_source(action).ok_or_else(|| {
						format!(
							"Machine sensor {:?} on {:?} requires a Controls Graph {action:?} output",
							input.id,
							owner.key.as_str(),
						)
					})?
				} else {
					action.as_str()
				};
				let bound = |map: &InputActionMap| {
					map.actions.iter().any(|button| {
						button.id == source
							&& button.value == InputActionKind::Button
							&& !button.bindings.is_empty()
					})
				};
				let available = match (layouts, map) {
					(Some(layouts), _) => layouts.any_layout_matches(scene_id, bound),
					(None, Some(map)) => bound(map),
					(None, None) => project.input_profile.as_ref().is_some_and(|profile| {
						profile.actions.iter().any(|binding| binding.id == source)
					}),
				};
				if local.is_none() || !available {
					return Err(format!(
						"Machine sensor {:?} on {:?} requires a bound local button {source:?} for action {action:?}",
						input.id,
						owner.key.as_str(),
					));
				}
			}
		}
	}
	Ok(())
}

pub(super) fn apply_local_player(
	world: &RuntimeWorld,
	characters: &mut crate::character_controller::CharacterRuntime,
	inputs: &InputFrame,
	camera: &crate::Camera,
	routed_jump: Option<ControlButton>,
) -> Result<(), String> {
	if !inputs.controller_owned {
		return Ok(());
	}
	let Some(index) = inputs
		.local_player()
		.and_then(|owner| world.entity_index(&owner.key))
	else {
		return Ok(());
	};
	let actor = &world.data().entities[index];
	let controller = actor.player_controller.as_ref().expect("validated Player");
	let motor = actor
		.character_controller
		.as_ref()
		.expect("validated Character");
	let intent = controller_intent(
		inputs,
		&motor.settings.jump_action,
		controller.settings.space,
		camera.yaw,
		routed_jump,
	);
	characters.set_controller_intent(
		&actor.key,
		intent.movement,
		intent.jump_held,
		intent.jump_pressed,
		motor
			.settings
			.crouch
			.as_ref()
			.is_some_and(|c| inputs.action_held(&c.action)),
	)
}

fn controller_intent(
	input: &InputFrame,
	jump_action: &str,
	space: PlayerMovementSpace,
	yaw: f32,
	routed_jump: Option<ControlButton>,
) -> PlayerControllerIntent {
	let [side, forward] = input.controller_movement;
	let movement = match space {
		PlayerMovementSpace::World => [side, -forward],
		PlayerMovementSpace::CameraRelative => {
			let (sine, cosine) = yaw.sin_cos();
			[
				side * cosine + forward * sine,
				side * sine - forward * cosine,
			]
		}
	};
	PlayerControllerIntent {
		movement,
		jump_held: routed_jump.map_or_else(|| input.action_held(jump_action), |jump| jump.held),
		jump_pressed: routed_jump
			.map_or_else(|| input.action_pressed(jump_action), |jump| jump.pressed),
	}
}

pub(super) fn step_camera_intent(
	mut delta: CameraIntent,
	look_rate: [f32; 2],
	seconds: f32,
) -> CameraIntent {
	let angle = f64::from(seconds) * 2.2;
	let max = std::f64::consts::TAU;
	delta.yaw_delta = (delta.yaw_delta + f64::from(look_rate[0]) * angle).clamp(-max, max);
	delta.pitch_delta = (delta.pitch_delta + f64::from(look_rate[1]) * angle).clamp(-max, max);
	delta
}

impl SimulationSession {
	pub fn set_input_actions_resolver(
		&mut self,
		resolver: &InputActionsResolver,
	) -> Result<(), String> {
		let candidate = resolver(self.world.data())?;
		self.install_input_action_map(candidate)
	}

	pub(crate) fn install_input_action_map(
		&mut self,
		candidate: Option<InputActionMap>,
	) -> Result<(), String> {
		if candidate.is_none() && self.has_configured_input_asset() {
			return Err("The local Player Controller's Input Actions asset is unavailable".into());
		}
		if let Some(map) = &candidate {
			map.validate()?;
			map.validate_scenes(&self.project.scenes)?;
		}
		let layouts = candidate
			.as_ref()
			.filter(|map| !map.layouts.is_empty())
			.map(super::conditional_input::ConditionalInputs::new)
			.transpose()?;
		validate_machine_actions(
			self.world.data(),
			&self.project,
			&self.scene_id,
			candidate.as_ref(),
			layouts.as_ref(),
			self.control_graph.as_ref(),
		)?;
		self.conditional_input = layouts;
		self.input_action_map = candidate;
		Ok(())
	}

	fn has_configured_input_asset(&self) -> bool {
		let configured = self
			.world
			.data()
			.local_player()
			.and_then(|actor| actor.player_controller.as_ref());
		configured.is_some_and(|component| {
			matches!(component.settings.input, InputActionsRef::Asset { .. })
		})
	}

	pub fn require_input_actions_ready(&self) -> Result<(), String> {
		if self.has_configured_input_asset() && self.input_action_map.is_none() {
			return Err("The local Player Controller's Input Actions asset is unavailable".into());
		}
		Ok(())
	}

	pub fn input_action_map(&self) -> Option<&InputActionMap> {
		self.input_action_map.as_ref()
	}

	pub fn active_input_layout(&self) -> Option<&str> {
		self.input_action_map.as_ref().map(|_| {
			self.conditional_input.as_ref().map_or(
				"default",
				super::conditional_input::ConditionalInputs::active_id,
			)
		})
	}

	pub(super) fn effective_input_map(&self) -> Option<&InputActionMap> {
		self.conditional_input
			.as_ref()
			.map(super::conditional_input::ConditionalInputs::current_map)
			.or(self.input_action_map.as_ref())
	}

	pub(super) fn begin_input_layout_step(
		&mut self,
		characters: &crate::character_controller::CharacterRuntime,
		lifecycle: &crate::runtime_lifecycle::RuntimeLifecycle,
	) -> Result<bool, String> {
		let Some(input) = &mut self.conditional_input else {
			return Ok(false);
		};
		let actor = self.inputs.local_player().map(|owner| &owner.key);
		let grounded = actor
			.and_then(|actor| characters.state(actor))
			.and_then(crate::character_controller::CharacterState::committed_grounded);
		let owner = actor.and_then(|actor| lifecycle.handle(actor));
		if owner.is_none() {
			self.inputs.controller_owned = false;
			self.inputs.controller_movement = [0.0; 2];
		}
		let (changed, frames) = input.step(&self.scene_id, grounded, owner);
		for frame in frames {
			self.sample_input_actions(frame)?;
		}
		Ok(changed)
	}

	pub fn authored_action_binds_key(&self, key: Key) -> Option<bool> {
		self.input_action_map
			.as_ref()
			.map(|map| map.contains_key(key))
	}

	pub fn uses_pointer_look(&self) -> bool {
		self.effective_input_map().is_none_or(|map| {
			if self.control_graph.is_some() {
				super::control_graph::pointer_action(map).is_some()
			} else {
				map.uses_pointer_look()
			}
		})
	}

	pub fn sample_action_keys(
		&mut self,
		keyboard: &InputState,
		physical: PhysicalGamepadSample,
	) -> Result<bool, String> {
		let Some(map) = &self.input_action_map else {
			return Ok(false);
		};
		if self.paused
			|| self.inputs.awaiting_neutral
				&& !self.inputs.allow_local_sample(
					physical.is_neutral() && !map.keys().any(|key| keyboard.is_held(key)),
				) {
			return Ok(true);
		}
		if let Some(input) = &mut self.conditional_input {
			let result = input.sample_keys(keyboard, physical);
			return self.handle_physical_samples(result);
		}
		let frame = map.resolve(keyboard, physical, [0.0; 2]);
		self.sample_input_actions(frame)?;
		Ok(true)
	}

	pub fn sample_action_codes(
		&mut self,
		keyboard: &HashSet<String>,
		physical: PhysicalGamepadSample,
	) -> Result<bool, String> {
		let Some(map) = &self.input_action_map else {
			return Ok(false);
		};
		if self.paused
			|| self.inputs.awaiting_neutral
				&& !self.inputs.allow_local_sample(
					physical.is_neutral()
						&& !map
							.keys()
							.any(|key| keyboard.contains(&key.physical_code())),
				) {
			return Ok(true);
		}
		if let Some(input) = &mut self.conditional_input {
			let result = input.sample_codes(keyboard, physical);
			return self.handle_physical_samples(result);
		}
		let frame = map.resolve_codes(keyboard, physical, [0.0; 2]);
		self.sample_input_actions(frame)?;
		Ok(true)
	}

	fn handle_physical_samples(&mut self, result: Result<(), String>) -> Result<bool, String> {
		if result.is_err() {
			self.inputs.awaiting_neutral = self.inputs.possession_managed;
			self.clear_input();
		}
		result.map(|()| true)
	}

	fn sample_input_actions(
		&mut self,
		mut frame: crate::input::ResolvedInputActions,
	) -> Result<(), String> {
		if self.paused || self.inputs.possession_managed && self.inputs.local_player().is_none() {
			return Ok(());
		}
		let movement = frame.vectors.get("move").copied().unwrap_or_default();
		let look = frame.look_rates.get("look").copied().unwrap_or_default();
		self.set_game_keyboard_input(
			&MovementTarget::AllControlled,
			GameKeyboardInput {
				movement,
				actions: HeldGameActions {
					ids: std::mem::take(&mut frame.buttons).into_iter().collect(),
					animation_parameters: std::mem::take(&mut frame.animation_parameters)
						.into_iter()
						.collect(),
				},
			},
		)?;
		self.inputs.controller_look = if self.accepts_camera_look() {
			look
		} else {
			[0.0; 2]
		};
		if !self.inputs.awaiting_neutral {
			self.inputs.control_sample.update_axes(frame);
		}
		Ok(())
	}
}
