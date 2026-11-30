//! Castle Offense player equipment. The fixed step owns the visor timeline.
use std::{mem::size_of, sync::Arc};

use engine_core::{
	command::GameplayModuleDescriptorDto,
	game_progress::{GameProgress, ProgressState, ProgressView},
	project::ProjectData,
	scene_catalog::SceneId,
	simulation_session::{
		ActionWriter, ConfiguredBehaviorFactory, GameModule, GameModuleFactory, GameplayContext,
		GameplayStatus, InputFrame, PreparedModuleConfig,
	},
	world::RuntimeWorld,
};

pub(super) const ID: &str = "castle_offense";
// Preserve the action ID already saved in Castle Offense input profiles.
const VISOR_ACTION: &str = "helmet";
const VISOR_MILLISECONDS: u32 = 480;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VisorProgress {
	frame: u32,
	frames: u32,
	lowered: bool,
}

impl VisorProgress {
	fn new(hz: u32) -> Self {
		Self {
			frame: 0,
			frames: (hz * VISOR_MILLISECONDS).div_ceil(1000).max(1),
			lowered: false,
		}
	}

	pub fn closed_amount(&self) -> f32 {
		self.frame as f32 / self.frames as f32
	}

	fn moving(self) -> bool {
		self.frame != if self.lowered { self.frames } else { 0 }
	}

	fn advance(mut self, pressed: bool) -> Self {
		if pressed {
			self.lowered = !self.lowered;
		}
		self.frame = if self.lowered {
			self.frame.saturating_add(1).min(self.frames)
		} else {
			self.frame.saturating_sub(1)
		};
		self
	}
}

impl GameProgress for VisorProgress {
	type Action = Self;

	fn validate(&self) -> Result<(), String> {
		if self.frames == 0 || self.frame > self.frames {
			return Err("Visor progress is outside the animation timeline".into());
		}
		Ok(())
	}

	fn retained_bytes(&self) -> usize {
		size_of::<Self>()
	}

	fn action_bytes(_: &Self::Action) -> usize {
		size_of::<Self>()
	}

	fn apply(&mut self, action: &Self::Action) -> Result<(), String> {
		*self = *action;
		Ok(())
	}
}

struct CastleFactory {
	fixed_hz: u32,
}

impl GameModuleFactory for CastleFactory {
	fn create_progress(&self) -> Result<ProgressState, String> {
		ProgressState::new(VisorProgress::new(self.fixed_hz))
	}

	fn create(
		&self,
		project: &ProjectData,
		scene: &SceneId,
	) -> Result<Box<dyn GameModule>, String> {
		Ok(Box::new(Castle {
			behaviors: ConfiguredBehaviorFactory.create(project, scene)?,
		}))
	}

	fn create_prepared(
		&self,
		config: PreparedModuleConfig<'_>,
	) -> Result<Box<dyn GameModule>, String> {
		Ok(Box::new(Castle {
			behaviors: ConfiguredBehaviorFactory.create_prepared(config)?,
		}))
	}
}

struct Castle {
	behaviors: Box<dyn GameModule>,
}

impl GameModule for Castle {
	fn needs_tick(&self, input: &InputFrame) -> bool {
		self.behaviors.needs_tick(input)
			|| (input.local_player().is_some() && input.action_pressed(VISOR_ACTION))
	}

	fn needs_tick_with_progress(
		&self,
		_: &RuntimeWorld,
		input: &InputFrame,
		progress: ProgressView<'_>,
	) -> bool {
		self.needs_tick(input)
			|| progress
			.get::<VisorProgress>()
			.is_some_and(|state| state.moving())
	}

	fn plan(
		&self,
		world: &RuntimeWorld,
		input: &InputFrame,
		step: f32,
		output: &mut ActionWriter<'_>,
	) -> Result<(), String> {
		self.behaviors.plan(world, input, step, output)
	}

	fn plan_with_progress(
		&self,
		context: GameplayContext<'_>,
		output: &mut ActionWriter<'_>,
	) -> Result<(), String> {
		self.plan(context.world, context.input, context.step_seconds, output)?;
		let state = *context
			.progress
			.get::<VisorProgress>()
			.ok_or("Castle visor state is missing")?;
		let activator = context
			.input
			.local_player()
			.filter(|_| context.input.action_pressed(VISOR_ACTION));
		let advanced = state.advance(activator.is_some());
		if advanced != state {
			output.push_progress::<VisorProgress>(advanced)?;
		}
		if let Some(actor) = activator {
			output.accept_action(actor.key.clone(), VISOR_ACTION)?;
		}
		Ok(())
	}

	fn status(&self, progress: ProgressView<'_>) -> Option<GameplayStatus> {
		let state = progress.get::<VisorProgress>()?;
		Some(GameplayStatus {
			objective: if state.lowered {
				"Q: Raise visor"
			} else {
				"Q: Lower visor"
			}
				.into(),
			detail: None,
			score: None,
			completed: false,
		})
	}
}

pub(super) fn resolve(project: &ProjectData) -> Arc<dyn GameModuleFactory> {
	Arc::new(CastleFactory {
		fixed_hz: project.fixed_hz,
	})
}

pub(super) fn descriptor() -> GameplayModuleDescriptorDto {
	GameplayModuleDescriptorDto {
		id: ID.into(),
		label: "Castle Offense".into(),
		description: "First-person traversal with a hinged knight helmet visor.".into(),
		default_roles: Vec::new(),
		scene_roles: Default::default(),
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn visor_starts_open_and_can_reverse_before_closing() {
		let initial = VisorProgress::new(60);
		assert_eq!(initial.closed_amount(), 0.0);
		assert!(!initial.moving());
		let lowered = initial.advance(true);
		assert!(lowered.moving());
		assert!(lowered.closed_amount() > 0.0);
		let mid = (0..19).fold(lowered, |state, _| state.advance(false));
		let reversed = mid.advance(true);
		assert!(reversed.closed_amount() > 0.0 && reversed.closed_amount() < mid.closed_amount());
		assert_eq!(
			(0..25).fold(reversed, |state, _| state.advance(false)),
			initial
		);
		let closed = (0..100).fold(lowered, |state, _| state.advance(false));
		assert_eq!(closed.closed_amount(), 1.0);
		assert!(!closed.moving());
		assert_eq!(closed.advance(false), closed);
	}

	#[test]
	fn visor_duration_is_consistent_at_supported_tick_rates() {
		for hz in [30, 60, 120, 240] {
			let timeline = VisorProgress::new(hz);
			let duration = timeline.frames as f32 / hz as f32;
			assert!((0.48..=0.48 + 1.0 / hz as f32).contains(&duration));
		}
	}
}
