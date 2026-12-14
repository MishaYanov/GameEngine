use engine_core::{
	collision::CollisionWorld,
	game_progress::ProgressView,
	scene_data::MaterialOverrideData,
	simulation_session::{
		ActionWriter, GameModule, GameplayContext, GameplayStatus, InputFrame, SimulationAction,
	},
	world::RuntimeWorld,
};

use super::{
	ExpeditionProgress, Settings, Stage,
	actors::{Cast, Target},
	progress::{Advance, Message},
	status::Controls,
};

pub(super) struct Expedition {
	pub base: Box<dyn GameModule>,
	pub cast: Cast,
	pub controls: Controls,
	pub settings: Settings,
}

impl ExpeditionProgress {
	fn interact(&mut self, target: Option<Target>, position: [f32; 3]) -> bool {
		let (notice, save) = match target {
			None => {
				self.notify(Message::TooFar);
				return false;
			}
			Some(Target::Keeper) => {
				let first = !self.met_keeper;
				self.met_keeper = true;
				(
					if self.lit {
						Message::Reward
					} else {
						Message::Welcome
					},
					first,
				)
			}
			Some(Target::Ranger) if self.village_trust() > 0 && !self.ranger_gift => {
				self.ranger_gift = true;
				(Message::RangerGift, true)
			}
			Some(Target::Ranger) if self.ranger_gift => (Message::RangerThanks, false),
			Some(Target::Camp) => {
				self.recover();
				(Message::Rest, true)
			}
			Some(Target::Herbs) => {
				self.herbs = true;
				(Message::Herbs, true)
			}
			_ if !self.met_keeper => (Message::NeedKeeper, false),
			Some(Target::Timber) if self.stage() == Stage::Gather => {
				self.timber = true;
				(Message::Timber, true)
			}
			Some(Target::Oil) if self.stage() == Stage::Gather => {
				self.oil = true;
				(Message::Oil, true)
			}
			Some(Target::Beacon) if self.stage() == Stage::Relight => {
				self.lit = true;
				self.recover();
				(Message::Reward, true)
			}
			_ => (Message::NeedSupplies, false),
		};
		if save {
			self.mark_checkpoint(position);
		}
		self.notify(notice);
		true
	}
}

impl Expedition {
	fn sync_objects(
		&self,
		world: &RuntimeWorld,
		state: &ExpeditionProgress,
		output: &mut ActionWriter<'_>,
	) -> Result<(), String> {
		for (key, collected) in [
			(Some(&self.cast.timber), state.timber),
			(Some(&self.cast.oil), state.oil),
			(self.cast.herbs.as_ref(), state.herbs),
		] {
			if let Some(key) = key
				&& collected && world
				.entity_index(key)
				.is_some_and(|i| world.data().entities[i].renderable)
			{
				output.push(SimulationAction::SetVisible {
					entity: key.clone(),
					visible: false,
				})?;
			}
		}
		if state.lit
			&& let Some(index) = world.entity_index(&self.cast.beacon)
		{
			let flame = MaterialOverrideData {
				base_color_factor: [1., 0.65, 0.05, 1.],
				pbr: None,
				source_graph: None,
			};
			if world.data().entities[index].material.as_ref() != Some(&flame) {
				output.push(SimulationAction::SetMaterial {
					entity: self.cast.beacon.clone(),
					material: Some(flame),
				})?;
			}
		}
		Ok(())
	}
}

impl GameModule for Expedition {
	fn needs_tick(&self, _: &InputFrame) -> bool {
		true
	}

	fn route_flag(&self, key: &str, progress: ProgressView<'_>) -> Option<bool> {
		let state = progress.get::<ExpeditionProgress>()?;
		match key {
			"met_keeper" => Some(state.met_keeper),
			"beacon_lit" => Some(state.lit),
			_ => None,
		}
	}

	fn plan(
		&self,
		world: &RuntimeWorld,
		input: &InputFrame,
		step: f32,
		output: &mut ActionWriter<'_>,
	) -> Result<(), String> {
		self.base.plan(world, input, step, output)
	}

	fn plan_with_progress(
		&self,
		context: GameplayContext<'_>,
		output: &mut ActionWriter<'_>,
	) -> Result<(), String> {
		self.plan(context.world, context.input, context.step_seconds, output)?;
		let mut next = *context
			.progress
			.get::<ExpeditionProgress>()
			.ok_or("Missing expedition progress")?;
		let player = self
			.cast
			.player_position(context.world)
			.ok_or("Missing expedition player")?;
		next.advance(self.cast.sheltered(&context, player));
		if context.input.action_pressed("inventory") {
			next.inventory_open = !next.inventory_open;
			output.accept_action(self.cast.player.clone(), "inventory")?;
		}
		if context.input.action_pressed("interact") {
			let target = self.cast.target(context.world, context.collisions, &next);
			if next.interact(target, player.to_array()) {
				output.accept_action(self.cast.player.clone(), "interact")?;
			}
		}
		if context.input.action_pressed("heal") && next.heal() {
			output.accept_action(self.cast.player.clone(), "heal")?;
		}
		self.cast
			.animate(&context, output, player, &self.settings, &next)?;
		self.sync_objects(context.world, &next, output)?;
		output.push_progress::<ExpeditionProgress>(Advance(next))
	}

	fn status(&self, progress: ProgressView<'_>) -> Option<GameplayStatus> {
		Some(self.describe(progress.get()?, None))
	}

	fn status_in_world(
		&self,
		world: &RuntimeWorld,
		collisions: &CollisionWorld,
		progress: ProgressView<'_>,
	) -> Option<GameplayStatus> {
		let state = progress.get()?;
		Some(self.describe(state, self.cast.target(world, collisions, state)))
	}
}
