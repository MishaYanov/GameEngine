//! Bounded occlusion checks over synchronized solid collision geometry.

use std::ops::ControlFlow;

use glam::Vec3;

use crate::{EntityKey, scene_data::MAX_SCENE_ENTITIES, world::RuntimeWorld};

use super::{CollisionWorld, Shape, particles::ParticleIndex};

const MAX_AUDIO_COLLIDER_VISITS: usize = 1024;
const MAX_AUDIO_INDEX_REFERENCES: usize = MAX_AUDIO_COLLIDER_VISITS * 4;
const MAX_AUDIO_TERRAIN_VISITS: usize = 8;

impl CollisionWorld {
	pub(super) fn prepare_audio_candidates(&self, world: &RuntimeWorld) {
		if self.records.len() > MAX_AUDIO_COLLIDER_VISITS
			&& world.data().entities.iter().any(|entity| {
				entity.audio_source.as_ref().is_some_and(|source| {
					source.enabled && source.settings.occlusion && source.settings.clip.is_some()
				})
			}) {
			self.particle_index
				.get_or_init(|| ParticleIndex::new(&self.records));
		}
	}

	/// True when a solid collider interrupts the source-to-listener segment.
	/// None leaves the caller's last observation in place after budget exhaustion.
	pub fn audio_occluded(
		&self,
		world: &RuntimeWorld,
		emitter: &EntityKey,
		listener_entities: [Option<&EntityKey>; 2],
		listener_position: [f32; 3],
	) -> Option<bool> {
		let emitter_index = world.entity_index(emitter)?;
		let from = world.world_matrices().get(emitter_index)?.w_axis.truncate();
		self.solid_segment_occluded(
			from.to_array(),
			listener_position,
			[Some(emitter), listener_entities[0], listener_entities[1]],
		)
	}

	/// Test a world-space sight or shelter segment against synchronized solid
	/// geometry. Ignore sensors and the supplied endpoint objects. None means
	/// invalid coordinates or an exhausted geometry budget.
	pub fn solid_segment_occluded(
		&self,
		from: [f32; 3],
		to: [f32; 3],
		excluded: [Option<&EntityKey>; 3],
	) -> Option<bool> {
		let from = Vec3::from_array(from);
		let to = Vec3::from_array(to);
		let delta = to - from;
		if !from.is_finite() || !to.is_finite() || !delta.is_finite() {
			return None;
		}
		if delta == Vec3::ZERO {
			return Some(false);
		}
		let mut visited = [0_u64; MAX_SCENE_ENTITIES.div_ceil(64)];
		let mut references = 0;
		let mut collider_visits = 0;
		let mut terrain_visits = 0;
		let obstruction = |index: usize| {
			references += 1;
			if references > MAX_AUDIO_INDEX_REFERENCES {
				return ControlFlow::Break(None);
			}
			let word = &mut visited[index / 64];
			let bit = 1 << (index % 64);
			if *word & bit != 0 {
				return ControlFlow::Continue(());
			}
			*word |= bit;
			let collider = &self.records[index];
			if excluded.contains(&Some(&collider.key))
				|| collider.interaction.sensor
				|| matches!(collider.shape, Shape::ParticleSurface(_))
				|| collider.bounds.ray_distance(from, delta, 1.0).is_none()
			{
				return ControlFlow::Continue(());
			}
			collider_visits += 1;
			if collider_visits > MAX_AUDIO_COLLIDER_VISITS {
				return ControlFlow::Break(None);
			}
			let obstructs = match &collider.shape {
				Shape::Box => true,
				Shape::OrientedBox(shape) => shape.geometry()
					.segment(from.as_dvec3(), to.as_dvec3() - from.as_dvec3(), true).is_some(),
				Shape::ConvexHull(mesh) | Shape::StaticTriMesh(mesh) => {
					collider_visits += mesh.work();
					if collider_visits > MAX_AUDIO_COLLIDER_VISITS { return ControlFlow::Break(None); }
					mesh.segment(from.as_dvec3(), to.as_dvec3() - from.as_dvec3(), true).is_some()
				}
				Shape::Compound(parts) => {
					collider_visits += parts.len();
					if collider_visits > MAX_AUDIO_COLLIDER_VISITS {
						return ControlFlow::Break(None);
					}
					parts.iter().any(|(_, part)| part.part_segment(from.as_dvec3(), to.as_dvec3() - from.as_dvec3(), true).is_some())
				}
				Shape::Sphere { center, radius } => {
					let offset = center.as_dvec3() - from.as_dvec3();
					let direction = delta.as_dvec3();
					let time = (offset.dot(direction) / direction.length_squared()).clamp(0.0, 1.0);
					(offset - direction * time).length_squared() <= f64::from(*radius).powi(2)
				}
				Shape::Heightfield(terrain) => {
					terrain_visits += 1;
					if terrain_visits > MAX_AUDIO_TERRAIN_VISITS {
						return ControlFlow::Break(None);
					}
					// Each engine sweep tests the exposed side of the heightfield.
					// Use both orientations so the segment is reciprocal.
					terrain
						.sweep(from.as_dvec3(), delta.as_dvec3(), 0.0)
						.is_some() || terrain
						.sweep(to.as_dvec3(), -delta.as_dvec3(), 0.0)
						.is_some()
				}
				Shape::ParticleSurface(_) => false,
			};
			if obstructs {
				ControlFlow::Break(Some(true))
			} else {
				ControlFlow::Continue(())
			}
		};
		// Short rays in large scenes reuse the collision world's synchronized
		// horizontal bins so distant colliders cannot exhaust the local budget.
		let candidates = self.particle_index.get().and_then(|index| {
			index
				.local_candidates(from, to)
				.map(|near| near.chain(index.wide_candidates()))
		});
		let hit = match candidates {
			Some(mut local) => local.try_for_each(obstruction),
			None => self
				.ordered
				.iter()
				.take_while(|entry| entry.x <= from.x.max(to.x))
				.map(|entry| entry.index)
				.try_for_each(obstruction),
		};
		match hit {
			ControlFlow::Break(result) => result,
			ControlFlow::Continue(()) => Some(false),
		}
	}
}

#[cfg(test)]
mod tests {
	use std::sync::Arc;

	use crate::{
		SceneData,
		collider::ColliderInteraction,
		scene_data::{ColliderData, EntityData, TransformData},
	};

	use super::*;

	fn key(text: &str) -> EntityKey {
		EntityKey::new(text).unwrap()
	}

	fn object(name: &str, position: [f32; 3], collider: Option<ColliderData>) -> EntityData {
		let mut entity =
			EntityData::new(key(name), name, "unused.glb").with_transform(TransformData {
				position,
				..TransformData::default()
			});
		entity.collider = collider;
		entity
	}

	fn document(entities: Vec<EntityData>) -> SceneData {
		SceneData {
			schema_version: crate::scene_data::CURRENT_SCHEMA_VERSION,
			entities,
			bindings: Default::default(),
			camera: Default::default(),
			default_game_camera: None,
			lights: Vec::new(),
			organization: Default::default(),
			navigation: None,
			environment: Default::default(),
		}
	}

	fn scene(entities: Vec<EntityData>) -> RuntimeWorld {
		RuntimeWorld::new(Arc::new(document(entities))).unwrap()
	}

	fn solid_box(sensor: bool) -> ColliderData {
		ColliderData::Box {
			half_extents: [1.0; 3],
			offset: [0.0; 3],
			interaction: ColliderInteraction {
				sensor,
				..ColliderInteraction::default()
			},
		}
	}

	#[test]
	fn obstruction_ignores_endpoint_colliders_and_sensors() {
		let emitter = object("emitter", [0.0; 3], Some(solid_box(false)));
		let listener = object("listener", [5.0, 0.0, 0.0], Some(solid_box(false)));
		let camera = object("camera", [6.0, 0.0, 0.0], Some(solid_box(false)));
		let sensor = object("sensor", [3.0, 0.0, 0.0], Some(solid_box(true)));
		let entities = vec![emitter, listener, camera, sensor];
		let world = scene(entities.clone());
		let collisions = CollisionWorld::new(&world).unwrap();
		let sample = |world, collisions: &CollisionWorld| {
			collisions.audio_occluded(
				world,
				&key("emitter"),
				[Some(&key("listener")), Some(&key("camera"))],
				[6.0, 0.0, 0.0],
			)
		};
		assert_eq!(sample(&world, &collisions), Some(false));
		let mut world_entities = entities;
		world_entities.push(object("wall", [3.0, 0.0, 0.0], Some(solid_box(false))));
		let world = scene(world_entities);
		let collisions = CollisionWorld::new(&world).unwrap();
		assert_eq!(sample(&world, &collisions), Some(true));
		assert_eq!(
			collisions.audio_occluded(&world, &key("missing"), [None; 2], [6.0, 0.0, 0.0]),
			None
		);
		assert_eq!(
			collisions.audio_occluded(&world, &key("emitter"), [None; 2], [f32::NAN, 0.0, 0.0]),
			None
		);
	}

	#[test]
	fn crossing_a_spheres_bounds_does_not_occlude_when_the_ray_misses_it() {
		let world = scene(vec![
			object("emitter", [0.0; 3], None),
			object(
				"sphere",
				[3.0, 0.9, 0.9],
				Some(ColliderData::Sphere {
					radius: 1.0,
					offset: [0.0; 3],
					interaction: ColliderInteraction::default(),
				}),
			),
		]);
		let collisions = CollisionWorld::new(&world).unwrap();
		assert_eq!(
			collisions.audio_occluded(&world, &key("emitter"), [None; 2], [6.0, 0.0, 0.0]),
			Some(false)
		);
		assert_eq!(
			collisions.audio_occluded(&world, &key("emitter"), [None; 2], [6.0, 1.8, 1.8]),
			Some(true)
		);
	}

	#[test]
	fn unrelated_dense_geometry_does_not_exhaust_a_local_ray() {
		use crate::{
			asset_catalog::AssetId,
			audio_clip::AudioClipRef,
			components::{
				AudioSourceComponent, AudioSourceSettings, AudioSourceSpatial, ComponentId,
			},
		};

		let mut emitter = object("emitter", [0.0; 3], None);
		emitter.audio_source = Some(Box::new(AudioSourceComponent {
			id: ComponentId::new("audio").unwrap(),
			enabled: true,
			settings: AudioSourceSettings {
				clip: Some(AudioClipRef {
					asset: AssetId::generate(),
				}),
				spatial: AudioSourceSpatial::Spatial {
					near: 1.0,
					far: 40.0,
				},
				occlusion: true,
				..AudioSourceSettings::default()
			},
		}));
		let mut entities = vec![emitter];
		for index in 0..MAX_AUDIO_INDEX_REFERENCES + 10 {
			entities.push(object(
				&format!("west-{index}"),
				[-500.0 - index as f32, 0.0, 0.0],
				Some(solid_box(false)),
			));
		}
		let world = scene(entities.clone());
		let collisions = CollisionWorld::new(&world).unwrap();
		assert!(collisions.particle_index.get().is_some());
		let sample = |world, collisions: &CollisionWorld| {
			collisions.audio_occluded(world, &key("emitter"), [None; 2], [32.0, 0.0, 32.0])
		};
		assert_eq!(sample(&world, &collisions), Some(false));
		for index in 0..300 {
			entities.push(object(
				&format!("overhead-{index}"),
				[22.0, 8.0, 12.0],
				Some(ColliderData::Box {
					half_extents: [7.0, 1.0, 7.0],
					offset: [0.0; 3],
					interaction: ColliderInteraction::default(),
				}),
			));
		}
		for index in 0..MAX_AUDIO_COLLIDER_VISITS + 10 {
			entities.push(object(
				&format!("wide-{index}"),
				[-1500.0, 100.0, 0.0],
				Some(ColliderData::Box {
					half_extents: [1000.0, 1.0, 10.0],
					offset: [0.0; 3],
					interaction: ColliderInteraction::default(),
				}),
			));
		}
		entities.push(object("wall", [28.0, 0.0, 28.0], Some(solid_box(false))));
		let world = scene(entities);
		assert_eq!(
			sample(&world, &CollisionWorld::new(&world).unwrap()),
			Some(true)
		);
	}

	#[test]
	fn a_solid_named_play_camera_does_not_block_its_listener() {
		use crate::{
			components::{ComponentData, ComponentId, ComponentRecord},
			game_camera::CameraSettings,
			project::ProjectData,
			simulation_session::SimulationSession,
		};

		let mut scene = document(vec![
			object("emitter", [0.0; 3], None),
			object("eyes", [6.0, 0.0, 0.0], Some(solid_box(false))),
		]);
		let settings = CameraSettings::from_legacy(&scene.camera);
		scene.entities[1]
			.put_component(
				ComponentRecord {
					id: ComponentId::new("camera").unwrap(),
					enabled: true,
					schema_version: 1,
					data: ComponentData::Camera { settings },
				},
				false,
			)
			.unwrap();
		scene.default_game_camera = Some(key("eyes"));
		let project =
			ProjectData::for_scene("Acoustic Camera Fixture", "scenes/main.json", &scene).unwrap();
		let play = SimulationSession::new(project, Arc::new(scene)).unwrap();
		assert_eq!(
			play.active_camera_object().map(|camera| &camera.key),
			Some(&key("eyes"))
		);
		assert_eq!(play.camera().position, [6.0, 0.0, 0.0]);
		assert_eq!(
			play.audio_occlusion(&key("emitter"), play.camera().position),
			Some(false)
		);
	}
}
