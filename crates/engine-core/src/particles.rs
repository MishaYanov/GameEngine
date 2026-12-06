//! Committed world-space particle presentation, independent of renderer resources.

mod exclusion;
mod pool;

use self::exclusion::{ExclusionBox, MAX_EXCLUSION_BOXES};
use self::pool::ParticlePool;
use crate::collision::ParticleQueries;
use crate::{
	EntityKey,
	asset_catalog::AssetId,
	components::{
		MAX_ENABLED_PARTICLE_EMITTERS, MAX_PARTICLES_PER_EMITTER, ParticleBurstSettings,
		ParticleEmitterSettings, ParticleSimulationSpace,
	},
	scene_data::EntityData,
	world::RuntimeWorld,
};
use glam::{EulerRot, Quat, Vec3};
use std::{
	collections::{BTreeMap, HashMap},
	sync::Arc,
};

pub const MAX_PARTICLES: usize = 2048;

/// A renderer-independent sample. Size is the billboard diameter in world units.
#[derive(Debug, Clone, PartialEq)]
pub struct ParticleSample {
	pub position: [f32; 3],
	pub size: f32,
	pub color: [f32; 3],
	pub opacity: f32,
	pub sprite_asset_id: Option<Arc<AssetId>>,
	/// Desired world direction of the sprite's bottom. None preserves a camera-facing sprite.
	pub sprite_down: Option<[f32; 3]>,
}

#[derive(Clone, Default)]
struct Particle {
	origin: Vec3,
	velocity: Vec3,
	age_steps: u32,
}

impl Particle {
	fn position_at_age(&self, age: f32, gravity: f32) -> Vec3 {
		self.origin + self.velocity * age + Vec3::Y * (0.5 * gravity * age * age)
	}

	fn sample(&self, emitter: &Emitter, fixed_hz: u32) -> ParticleSample {
		let settings = &emitter.settings;
		let age = self.age_steps as f32 / fixed_hz as f32;
		let normalized_age = (age / settings.lifetime_seconds).min(1.0);
		let (factor, color, opacity) = settings.lifetime_curve.as_ref().map_or_else(
			|| (1.0 - 0.75 * normalized_age, settings.color, 1.0),
			|curve| {
				let key = curve.sample(normalized_age);
				(key.size_scale, key.color, key.opacity)
			},
		);
		let position = self.position_at_age(age, settings.gravity);
		let position = match emitter.object_pose {
			Some(pose) => pose.origin + pose.rotation * position,
			None => position,
		};
		ParticleSample {
			position: position.to_array(),
			size: settings.size * factor,
			color,
			opacity,
			sprite_asset_id: emitter.sprite_asset_id.clone(),
			sprite_down: match settings.simulation_space {
				Some(ParticleSimulationSpace::World) => Some(Vec3::NEG_Y.to_array()),
				Some(ParticleSimulationSpace::Object) => emitter
					.object_pose
					.map(|pose| (pose.rotation * Vec3::NEG_Y).to_array()),
				None => None,
			},
		}
	}
}

#[derive(Clone, Copy)]
struct EmitterPose {
	origin: Vec3,
	rotation: Quat,
}

fn world_point(pose: Option<EmitterPose>, p: Vec3) -> Vec3 {
	pose.map_or(p, |s| s.origin + s.rotation * p)
}

#[derive(Clone)]
struct Emitter {
	settings: ParticleEmitterSettings,
	sprite_asset_id: Option<Arc<AssetId>>,
	random_state: u32,
	birth_credit: f64,
	/// The last live pose stays available to an Object-space trail after despawn.
	object_pose: Option<EmitterPose>,
	exclusions: Vec<ExclusionBox>,
	particles: ParticlePool,
}

impl Emitter {
	fn new(settings: &ParticleEmitterSettings) -> Self {
		Self {
			random_state: settings.seed,
			birth_credit: 0.0,
			object_pose: None,
			exclusions: Vec::new(),
			settings: settings.clone(),
			sprite_asset_id: settings.sprite_asset_id.clone().map(Arc::new),
			particles: ParticlePool::new(settings.pool_capacity),
		}
	}

	fn age(
		&mut self,
		fixed_hz: u32,
		next_pose: Option<EmitterPose>,
		queries: &mut ParticleQueries<'_>,
	) {
		let previous_pose = self.object_pose;
		self.object_pose = next_pose;
		self.particles.retain_mut(|particle| {
			particle.age_steps += 1;
			let age = particle.age_steps as f32 / fixed_hz as f32;
			if age >= self.settings.lifetime_seconds {
				return false;
			}
			if self.exclusions.is_empty() && self.settings.collision.is_none() {
				return true;
			}
			let previous_age = (particle.age_steps - 1) as f32 / fixed_hz as f32;
			let start = particle.position_at_age(previous_age, self.settings.gravity);
			let end = particle.position_at_age(age, self.settings.gravity);
			let start = world_point(previous_pose, start);
			let end = world_point(next_pose, end);
			!self
				.settings
				.collision
				.is_some_and(|s| queries.blocked(s, start, end, false))
				&& !self
					.exclusions
					.iter()
					.any(|volume| volume.intersects_segment(start, end))
		});
	}

	fn accepted_births(&mut self, fixed_hz: u32, free: usize, emission_scale: f32) -> usize {
		let fixed_hz = f64::from(fixed_hz);
		self.birth_credit += f64::from(self.settings.rate_per_second) * f64::from(emission_scale);
		let births = (self.birth_credit / fixed_hz).floor() as usize;
		self.birth_credit -= births as f64 * fixed_hz;
		births.min(free).min(self.particles.available())
	}

	fn emit(
		&mut self,
		births: usize,
		origin: Vec3,
		rotation: Quat,
		queries: &mut ParticleQueries<'_>,
	) {
		for _ in 0..births {
			let velocity = self.velocity(rotation);
			let origin = origin + rotation * self.spawn_offset();
			let world = world_point(self.object_pose, origin);
			if self.exclusions.iter().any(|volume| volume.contains(world))
				|| self
					.settings
					.collision
					.is_some_and(|s| queries.blocked(s, world, world, s.require_open_sky))
			{
				continue;
			}
			self.particles.push(Particle {
				origin,
				velocity,
				age_steps: 0,
			});
		}
	}

	fn spawn_offset(&mut self) -> Vec3 {
		if self.settings.spawn_radius == 0.0 {
			// Keep the original seeded motion for point emitters.
			return Vec3::ZERO;
		}
		let azimuth = self.random() * std::f32::consts::TAU;
		// Uniform area requires radius proportional to the square root of the draw.
		let radius = self.settings.spawn_radius * self.random().sqrt();
		let (sin, cos) = azimuth.sin_cos();
		Vec3::new(radius * cos, 0.0, radius * sin)
	}

	fn velocity(&mut self, rotation: Quat) -> Vec3 {
		let azimuth = self.random() * std::f32::consts::TAU;
		let min_cos = self.settings.spread_degrees.to_radians().cos();
		let cos_angle = 1.0 - self.random() * (1.0 - min_cos);
		let sin_angle = (1.0 - cos_angle * cos_angle).max(0.0).sqrt();
		let (sin_azimuth, cos_azimuth) = azimuth.sin_cos();
		let direction = Vec3::new(
			cos_azimuth * sin_angle,
			cos_angle * self.settings.emission_direction.axis_sign(),
			sin_azimuth * sin_angle,
		);
		(rotation * direction) * self.settings.speed
	}

	fn random(&mut self) -> f32 {
		self.random_state = self
			.random_state
			.wrapping_mul(1_664_525)
			.wrapping_add(1_013_904_223);
		(self.random_state >> 8) as f32 * (1.0 / 16_777_216.0)
	}
}

/// Iterate emitters in entity-key order so capacity pressure is deterministic.
#[derive(Clone, Default)]
pub(crate) struct ParticleBank {
	emitters: BTreeMap<EntityKey, Emitter>,
	retired: Vec<Emitter>,
}

impl ParticleBank {
	pub(crate) fn new(world: &RuntimeWorld) -> Self {
		let mut bank = Self::default();
		bank.admit(&world.data().entities);
		bank
	}

	pub(crate) fn admit(&mut self, entities: &[EntityData]) {
		for entity in entities {
			if let Some(emitter) = entity
				.particle_emitter
				.as_ref()
				.filter(|emitter| emitter.enabled)
			{
				self.emitters
					.insert(entity.key.clone(), Emitter::new(&emitter.settings));
			}
		}
	}

	pub(crate) fn sync_runtime_emitter(&mut self, entity: &EntityData) -> Result<bool, String> {
		let emitter = entity.particle_emitter.as_ref().expect("verified emitter");
		if emitter.enabled {
			if self.emitters.len() >= MAX_ENABLED_PARTICLE_EMITTERS {
				return Err(format!(
					"Scene exceeds {MAX_ENABLED_PARTICLE_EMITTERS} enabled Particle Emitters"
				));
			}
			self.admit(std::slice::from_ref(entity));
			return Ok(false);
		}
		Ok(self
			.emitters
			.remove(&entity.key)
			.is_some_and(|emitter| !emitter.particles.is_empty()))
	}

	pub(crate) fn exclude_in_box(
		&mut self,
		key: &EntityKey,
		center: [f32; 3],
		half_extents: [f32; 3],
	) -> Result<(), String> {
		let volume = ExclusionBox::new(center, half_extents)?;
		let emitter = self
			.emitters
			.get_mut(key)
			.ok_or("Particle exclusion requires an enabled emitter on the script owner")?;
		if emitter.settings.simulation_space != Some(ParticleSimulationSpace::World) {
			return Err("Particle exclusion requires an emitter set to World space".into());
		}
		if emitter.exclusions.contains(&volume) {
			return Ok(());
		}
		if emitter.exclusions.len() >= MAX_EXCLUSION_BOXES {
			return Err(format!(
				"Particle emitter exceeds {MAX_EXCLUSION_BOXES} exclusion boxes"
			));
		}
		emitter.exclusions.push(volume);
		Ok(())
	}

	pub(crate) fn needs_tick(&self) -> bool {
		!self.retired.is_empty()
			|| self.emitters.values().any(|emitter| {
				emitter.settings.rate_per_second > 0.0 || !emitter.particles.is_empty()
			})
	}

	pub(crate) fn samples(&self, fixed_hz: u32) -> impl Iterator<Item = ParticleSample> + '_ {
		self.emitters
			.values()
			.chain(&self.retired)
			.flat_map(move |emitter| {
				emitter
					.particles
					.iter()
					.map(move |particle| particle.sample(emitter, fixed_hz))
			})
	}

	/// Emit once in world space. Surviving particles count against the scene budget.
	pub(crate) fn burst(
		&mut self,
		position: [f32; 3],
		burst: &ParticleBurstSettings,
		queries: &mut ParticleQueries<'_>,
	) -> Result<bool, String> {
		burst.validate()?;
		let origin = Vec3::from_array(position);
		if !origin.is_finite() {
			return Err("Particle burst position must be finite".into());
		}
		let count = usize::from(burst.count).min(MAX_PARTICLES - self.particle_count());
		if count == 0 {
			return Ok(false);
		}
		let mut emitter = Emitter::new(&burst.settings);
		// A one-shot burst has no owner frame and uses the original facing behavior.
		emitter.settings.simulation_space = None;
		emitter.emit(
			count.min(emitter.particles.available()),
			origin,
			Quat::IDENTITY,
			queries,
		);
		if emitter.particles.is_empty() {
			return Ok(false);
		}
		self.retired.push(emitter);
		Ok(true)
	}

	fn particle_count(&self) -> usize {
		self.emitters
			.values()
			.chain(&self.retired)
			.map(|emitter| emitter.particles.len())
			.sum()
	}

	pub(crate) fn step_with_precipitation(
		&mut self,
		world: &RuntimeWorld,
		fixed_hz: u32,
		queries: &mut ParticleQueries<'_>,
		precipitation: Option<(&EntityKey, f32)>,
	) -> bool {
		let had_particles = !self.retired.is_empty()
			|| self
				.emitters
				.values()
				.any(|emitter| !emitter.particles.is_empty());
		self.retired.retain_mut(|emitter| {
			emitter.age(fixed_hz, emitter.object_pose, queries);
			!emitter.particles.is_empty()
		});
		let mut rotations = BirthRotations::default();
		for (_, mut emitter) in self.emitters.extract_if(.., |key, emitter| {
			let index = world.entity_index(key);
			let mut pose = emitter.object_pose;
			if let Some(i) = index
				&& emitter.settings.simulation_space == Some(ParticleSimulationSpace::Object)
			{
				pose = Some(EmitterPose {
					origin: world.world_matrices()[i].w_axis.truncate(),
					rotation: rotations.get(world, i),
				});
			}
			emitter.age(fixed_hz, pose, queries);
			index.is_none()
		}) {
			if emitter.settings.linger_on_despawn && !emitter.particles.is_empty() {
				// Retired groups never add births. Keep their motion/texture settings.
				emitter.birth_credit = 0.0;
				self.retired.push(emitter);
			}
		}
		let mut active = self.particle_count();
		for (key, emitter) in &mut self.emitters {
			let scale = precipitation.filter(|(bound, _)| *bound == key).map_or(1.0, |(_, scale)| scale);
			let births = emitter.accepted_births(fixed_hz, MAX_PARTICLES - active, scale);
			let follows_object =
				emitter.settings.simulation_space == Some(ParticleSimulationSpace::Object);
			if births == 0 && (!follows_object || emitter.particles.is_empty()) {
				continue;
			}
			let Some(index) = world.entity_index(key) else {
				continue;
			};
			let origin = world.world_matrices()[index].w_axis.truncate();
			let previous_count = emitter.particles.len();
			match emitter.settings.simulation_space {
				Some(ParticleSimulationSpace::World) => {
					emitter.emit(births, origin, Quat::IDENTITY, queries);
				}
				Some(ParticleSimulationSpace::Object) => {
					emitter.emit(births, Vec3::ZERO, Quat::IDENTITY, queries);
				}
				None => emitter.emit(births, origin, rotations.get(world, index), queries),
			}
			active += emitter.particles.len() - previous_count;
		}
		had_particles || active > 0
	}
}

/// Cache shared ancestors within this step. Authored rotation keeps the cone
/// and spawn disc circular even when the object or an ancestor uses nonuniform scale.
#[derive(Default)]
struct BirthRotations {
	resolved: HashMap<usize, Quat>,
	lineage: Vec<usize>,
}

impl BirthRotations {
	fn get(&mut self, world: &RuntimeWorld, index: usize) -> Quat {
		let entities = &world.data().entities;
		let mut next = Some(index);
		let mut rotation = Quat::IDENTITY;
		while let Some(index) = next {
			if let Some(&known) = self.resolved.get(&index) {
				rotation = known;
				break;
			}
			self.lineage.push(index);
			next = entities[index]
				.parent
				.as_ref()
				.and_then(|key| world.entity_index(key));
		}
		for index in self.lineage.drain(..).rev() {
			let [x, y, z] = entities[index].transform.rotation;
			rotation *= Quat::from_euler(EulerRot::XYZ, x, y, z);
			self.resolved.insert(index, rotation);
		}
		rotation.normalize()
	}
}
