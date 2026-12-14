use engine_core::{
	EntityKey, SceneData,
	collision::CollisionWorld,
	scene_data::{EntityData, MaterialOverrideData},
	simulation_session::{ActionWriter, GameplayContext, SimulationAction},
	world::RuntimeWorld,
};
use glam::Vec3;

use super::{Environment, ExpeditionProgress, Settings, Stage};

pub(super) struct Cast {
	pub player: EntityKey,
	keeper: Actor,
	ranger: Option<Actor>,
	deer: Option<Actor>,
	pub timber: EntityKey,
	pub oil: EntityKey,
	pub herbs: Option<EntityKey>,
	pub beacon: EntityKey,
	pub unlit_material: Option<MaterialOverrideData>,
	camp: Option<EntityKey>,
}

struct Actor {
	key: EntityKey,
	home: Vec3,
}

impl Actor {
	fn new(entity: &EntityData) -> Self {
		Self {
			key: entity.key.clone(),
			home: entity.transform.position.into(),
		}
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
	Keeper,
	Ranger,
	Timber,
	Oil,
	Herbs,
	Beacon,
	Camp,
}

fn entity<'a>(world: &'a RuntimeWorld, key: &EntityKey) -> Option<&'a EntityData> {
	world
		.entity_index(key)
		.map(|i| &world.data().entities[i])
		.filter(|entity| entity.active)
}

/// Horizontal interaction reach and maximum vertical separation in metres.
pub const INTERACTION_RANGE: f32 = 2.8;

/// Evaluate a candidate player position using the same range and solid
/// segment checks as the interaction prompt and action.
pub fn visible_distance_squared(
	world: &RuntimeWorld,
	collisions: &CollisionWorld,
	player_key: &EntityKey,
	key: &EntityKey,
	player: Vec3,
	range: f32,
) -> Option<f32> {
	let from = Vec3::from(entity(world, key)?.transform.position);
	let delta = from - player;
	let distance = delta.x * delta.x + delta.z * delta.z;
	if delta.y.abs() > INTERACTION_RANGE || distance > range * range {
		return None;
	}
	// Trace to chest height since the controller root can sit on the floor.
	let eye = player + Vec3::Y * 1.1;
	(collisions.solid_segment_occluded(
		from.to_array(),
		eye.to_array(),
		[Some(player_key), Some(key), None],
	) == Some(false))
	.then_some(distance)
}

impl Cast {
	pub fn bind(scene: &SceneData) -> Result<Self, String> {
		let player = scene
			.local_player()
			.filter(|player| player.active)
			.ok_or("Expedition requires an active local Player Controller")?;
		let mut used = std::collections::HashSet::from([&player.key]);
		let mut bind = |role: &str| -> Result<Option<&EntityData>, String> {
			let Some(key) = scene.bindings.get(role) else {
				return Ok(None);
			};
			let object = scene
				.entities
				.iter()
				.find(|entry| &entry.key == key)
				.ok_or_else(|| format!("Missing expedition object for {role}"))?;
			if !used.insert(key)
				|| !object.active
				|| object.parent.is_some()
				|| object.character_controller.is_some()
				|| object
					.player_controller
					.as_ref()
					.is_some_and(|controller| controller.enabled)
			{
				return Err(format!(
					"Bind {role} to a distinct active root without a Character Controller or active Player Controller"
				));
			}
			if object.terrain_tile.is_some() || object.water_surface.is_some() {
				return Err(format!(
					"Terrain and water cannot serve as the {role} object"
				));
			}
			if matches!(role, "timber" | "oil" | "herbs" | "beacon") && !object.renderable {
				return Err(format!("Bind {role} to a visible mesh"));
			}
			if !matches!(role, "camp" | "beacon")
				&& object.collider.is_some()
				&& object.collision_enabled
			{
				return Err(format!("Remove the collider from expedition role {role}"));
			}
			Ok(Some(object))
		};
		let mut required =
			|role: &str| bind(role)?.ok_or_else(|| format!("Bind expedition role {role}"));
		let beacon = required("beacon")?;
		Ok(Self {
			player: player.key.clone(),
			keeper: Actor::new(required("keeper")?),
			timber: required("timber")?.key.clone(),
			oil: required("oil")?.key.clone(),
			beacon: beacon.key.clone(),
			unlit_material: beacon.material.clone(),
			herbs: bind("herbs")?.map(|object| object.key.clone()),
			ranger: bind("ranger")?.map(Actor::new),
			deer: bind("deer")?.map(Actor::new),
			camp: bind("camp")?.map(|object| object.key.clone()),
		})
	}

	pub fn player_position(&self, world: &RuntimeWorld) -> Option<Vec3> {
		Some(entity(world, &self.player)?.transform.position.into())
	}

	fn sees(
		&self,
		world: &RuntimeWorld,
		collisions: &CollisionWorld,
		key: &EntityKey,
		player: Vec3,
		range: f32,
	) -> Option<f32> {
		visible_distance_squared(world, collisions, &self.player, key, player, range)
	}

	/// One deterministic decision serves both the action and its HUD prompt.
	pub fn target(
		&self,
		world: &RuntimeWorld,
		collisions: &CollisionWorld,
		state: &ExpeditionProgress,
	) -> Option<Target> {
		let player = self.player_position(world)?;
		let stage = state.stage();
		let needs_fuel = matches!(stage, Stage::MeetKeeper | Stage::Gather);
		let choices = [
			(
				Target::Keeper,
				Some(&self.keeper.key),
				stage == Stage::MeetKeeper,
			),
			(
				Target::Timber,
				(!state.timber && needs_fuel).then_some(&self.timber),
				stage == Stage::Gather,
			),
			(
				Target::Oil,
				(!state.oil && needs_fuel).then_some(&self.oil),
				stage == Stage::Gather,
			),
			(
				Target::Beacon,
				(!state.lit).then_some(&self.beacon),
				stage == Stage::Relight,
			),
			(
				Target::Herbs,
				self.herbs.as_ref().filter(|_| !state.herbs),
				false,
			),
			(
				Target::Ranger,
				self.ranger.as_ref().map(|actor| &actor.key),
				false,
			),
			(Target::Camp, self.camp.as_ref(), false),
		];
		choices
			.into_iter()
			.filter_map(|(target, key, objective)| {
				let distance = self.sees(world, collisions, key?, player, INTERACTION_RANGE)?;
				Some((target, objective, distance))
			})
			.min_by(|a, b| b.1.cmp(&a.1).then(a.2.total_cmp(&b.2)))
			.map(|choice| choice.0)
	}

	pub fn sheltered(&self, context: &GameplayContext<'_>, player: Vec3) -> bool {
		let chest = player + Vec3::Y * 1.1;
		context.collisions.solid_segment_occluded(
			chest.to_array(),
			(chest + Vec3::Y * 5.).to_array(),
			[Some(&self.player), None, None],
		) == Some(true)
			|| [
				self.camp.as_ref(),
				self.ranger.as_ref().map(|actor| &actor.key),
			]
			.into_iter()
			.flatten()
			.any(|key| {
				self.sees(
					context.world,
					context.collisions,
					key,
					player,
					INTERACTION_RANGE,
				)
				.is_some()
			})
	}

	pub fn animate(
		&self,
		context: &GameplayContext<'_>,
		output: &mut ActionWriter<'_>,
		player: Vec3,
		settings: &Settings,
		state: &ExpeditionProgress,
	) -> Result<(), String> {
		let sky = state.environment();
		let on_duty = (7.0..19.0).contains(&sky.hour);
		let sight = 3.0 + sky.daylight * 2.5 + f32::from(state.trust()) * 0.75 - sky.rain;
		if settings.schedules {
			for (actor, offset) in [
				(
					Some(&self.keeper),
					if on_duty { Vec3::ZERO } else { Vec3::X * 0.7 },
				),
				(
					self.ranger.as_ref(),
					if on_duty { Vec3::Z * 0.85 } else { Vec3::ZERO },
				),
			] {
				if let Some(actor) = actor {
					let watching = self
						.sees(context.world, context.collisions, &actor.key, player, sight)
						.is_some();
					actor.walk(
						context,
						output,
						actor.home + offset,
						watching.then_some(player),
						0.6,
					)?;
				}
			}
		}
		if settings.wildlife
			&& let Some(deer) = &self.deer
		{
			let spooked = self
				.sees(
					context.world,
					context.collisions,
					&deer.key,
					player,
					3.2 + sky.daylight - 1.4 * f32::from(state.ranger_trust()),
				)
				.is_some();
			let goal = deer.grazing_goal(sky, player, spooked);
			deer.walk(
				context,
				output,
				goal,
				None,
				if spooked { 2.6 } else { 0.62 },
			)?;
		}
		Ok(())
	}
}

impl Actor {
	fn grazing_goal(&self, sky: Environment, player: Vec3, spooked: bool) -> Vec3 {
		let offset = if spooked {
			if player.z >= self.home.z { -2.0 } else { 2.0 }
		} else if sky.daylight < 0.1 || sky.rain > 0.5 {
			0.0
		} else {
			// Six grazing circuits per day, resting at night or during rain.
			1.85 * (sky.hour * std::f32::consts::FRAC_PI_2).sin()
		};
		self.home + Vec3::Z * offset
	}

	fn walk(
		&self,
		context: &GameplayContext<'_>,
		output: &mut ActionWriter<'_>,
		goal: Vec3,
		face: Option<Vec3>,
		speed: f32,
	) -> Result<(), String> {
		let Some(actor) = entity(context.world, &self.key) else {
			return Ok(());
		};
		let mut transform = actor.transform.clone();
		let at = Vec3::from(transform.position);
		let step = (goal - at).clamp_length_max(context.step_seconds * speed);
		if step.length_squared() > 1e-8 {
			// Probe past the next step for clearance. Keep the authored lane and
			// wait when the segment is blocked or the query exceeds its budget.
			let ahead = at + step + step.normalize() * 0.32;
			if context.collisions.solid_segment_occluded(
				at.to_array(),
				ahead.to_array(),
				[Some(&self.key), None, None],
			) == Some(false)
			{
				transform.position = (at + step).to_array();
			}
		}
		let direction = face.unwrap_or(goal) - at;
		if direction.x * direction.x + direction.z * direction.z > 1e-5 {
			let yaw = (-direction.x).atan2(-direction.z);
			let angle = yaw - transform.rotation[1];
			let limit = context.step_seconds * 4.;
			transform.rotation[1] += angle.sin().atan2(angle.cos()).clamp(-limit, limit);
		}
		if actor.transform != transform {
			output.push(SimulationAction::SetTransform {
				entity: self.key.clone(),
				transform,
			})?;
		}
		Ok(())
	}
}
