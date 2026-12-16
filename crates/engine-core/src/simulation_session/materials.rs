//! Fixed-step material overrides. Only accepted commands detach the instance map.
//! Renderers observe a sampled snapshot after the entire tick batch commits.
use crate::{
	EntityKey,
	material::{MaterialFloat, MaterialOverrides, MaterialSnapshot, definition::MaterialLibrary},
	runtime_lifecycle::RuntimeEntityHandle,
	scene_data::{EntityData, SceneData},
};
use std::{
	collections::{BTreeMap, HashSet},
	sync::Arc,
};

pub type MaterialResolver =
	Arc<dyn Fn(&SceneData) -> Result<MaterialLibrary, String> + Send + Sync>;

impl super::SimulationSession {
	pub fn set_material_resolver(&mut self, resolver: &MaterialResolver) -> Result<(), String> {
		// Custom hosts may supply definitions without a catalog. Check them on
		// installation, including replacement libraries from spawns and streaming.
		let resolve = Arc::clone(resolver);
		let checked: MaterialResolver = Arc::new(move |scene| {
			let library = resolve(scene)?;
			for definition in library.values() {
				definition.validate()?;
			}
			Ok(library)
		});
		self.materials.library = checked(self.world.data())?;
		self.materials.resolver = Some(checked);
		Ok(())
	}
}

#[derive(Default)]
pub(super) struct MaterialState {
	pub(super) library: MaterialLibrary,
	pub(super) resolver: Option<MaterialResolver>,
	instances: MaterialInstances,
	snapshot: Arc<MaterialSnapshot>,
	spare: Option<Arc<MaterialSnapshot>>,
	animating: bool,
}

impl MaterialState {
	pub(super) fn stage(&self) -> MaterialInstances {
		self.instances.clone()
	}

	pub(super) fn snapshot(&self) -> &Arc<MaterialSnapshot> {
		&self.snapshot
	}

	pub(super) fn needs_tick(&self) -> bool {
		self.animating
	}

	pub(super) fn commit(&mut self, staged: MaterialInstances, tick: u64) -> bool {
		let commands = !Arc::ptr_eq(&self.instances.0, &staged.0);
		if !commands && !self.animating {
			return false;
		}
		self.instances = staged;
		let instances = &self.instances.0;
		self.animating = instances.values().any(|instance| instance.active(tick));
		if commands && !self.snapshot.keys().eq(instances.keys()) {
			self.spare = None;
			self.snapshot = Arc::new(
				instances
					.iter()
					.map(|(key, instance)| (key.clone(), instance.sample(tick)))
					.collect(),
			);
			return true;
		}

		// The Scene may still hold the last frame. Recycle its predecessor, falling
		// back to copy-on-write only when a reader retains both buffers. All three
		// maps have identical sorted keys until a membership change above.
		let mut next = self
			.spare
			.take()
			.unwrap_or_else(|| Arc::clone(&self.snapshot));
		let mut changed = false;
		for ((slot, previous), instance) in Arc::make_mut(&mut next)
			.values_mut()
			.zip(self.snapshot.values())
			.zip(instances.values())
		{
			*slot = instance.sample(tick);
			changed |= if !commands && instance.additional.is_none() {
				slot.saturation != previous.saturation
			} else {
				*slot != *previous
			};
		}
		let outgoing = std::mem::replace(&mut self.snapshot, next);
		self.spare = self.animating.then_some(outgoing);
		changed
	}

	pub(super) fn remove(&mut self, keys: &HashSet<EntityKey>, tick: u64) {
		let mut staged = self.stage();
		staged.remove(keys);
		self.commit(staged, tick);
	}

	pub(super) fn replay_state(&self) -> Option<serde_json::Value> {
		if self.instances.0.is_empty() {
			return None;
		}
		// Preserve the original saturation records, then emit the other channels in
		// declaration order. Random per-world IDs never enter the replay.
		let mut entries = Vec::with_capacity(self.instances.0.len());
		for (key, instance) in self.instances.0.iter() {
			let values = &self.snapshot[key];
			for parameter in MaterialFloat::ALL {
				if let Some(transition) = instance.get(parameter) {
					entries.push(serde_json::json!({
						"key": key, "generation": instance.generation,
						(parameter.name()): values.get(parameter), "from": transition.from,
						"to": transition.to, "start_tick": transition.start_tick,
						"duration_ticks": transition.duration_ticks,
					}));
				}
			}
		}
		Some(serde_json::Value::Array(entries))
	}
}

/// Scoped to one simulation. Handle ownership is checked before staging a write.
#[derive(Clone, Default)]
pub(super) struct MaterialInstances(Arc<BTreeMap<EntityKey, MaterialInstance>>);

impl MaterialInstances {
	#[allow(clippy::too_many_arguments)]
	pub(super) fn set(
		&mut self,
		entity: &EntityData,
		library: &MaterialLibrary,
		target: RuntimeEntityHandle,
		parameter: MaterialFloat,
		value: f32,
		duration_ticks: u32,
		tick: u64,
	) -> Result<(), String> {
		parameter.validate_target(entity)?;
		parameter.validate_transition(value, duration_ticks)?;
		let authored = match entity.material.as_ref() {
			Some(material) if let Some(binding) = &material.binding => {
				let definition = library
					.get(&binding.asset_id)
					.ok_or("Material definition is not prepared")?;
				definition.resolve_float(binding, parameter, material.saturation)?
			}
			Some(material) if parameter == MaterialFloat::Saturation => {
				material.effective_saturation()
			}
			_ => parameter.default_value(),
		};
		let existing = self.0.get(&target.key);
		let previous = existing
			.filter(|instance| instance.generation == target.generation)
			.and_then(|instance| instance.get(parameter));
		if previous.is_some_and(|t| {
			t.to == value && (duration_ticks > 0 || (value != authored && !t.active(tick)))
		}) {
			// Repeated activation must not keep extending the same transition.
			return Ok(());
		}
		let from = previous.map_or(authored, |t| t.sample(tick));
		if value == authored && (duration_ticks == 0 || from == value) {
			if previous.is_none()
				&& existing.is_none_or(|instance| instance.generation == target.generation)
			{
				return Ok(());
			}
			let instances = Arc::make_mut(&mut self.0);
			if let Some(instance) = instances.get_mut(&target.key)
				&& (instance.generation != target.generation || instance.clear(parameter))
			{
				instances.remove(&target.key);
			}
			return Ok(());
		}
		let instance = Arc::make_mut(&mut self.0).entry(target.key).or_default();
		if instance.generation != target.generation {
			*instance = MaterialInstance {
				generation: target.generation,
				..Default::default()
			};
		}
		instance.set(
			parameter,
			Transition {
				from,
				to: value,
				start_tick: tick,
				duration_ticks: if from == value { 0 } else { duration_ticks },
			},
		);
		Ok(())
	}

	pub(super) fn remove(&mut self, keys: &HashSet<EntityKey>) {
		if keys.iter().any(|key| self.0.contains_key(key)) {
			Arc::make_mut(&mut self.0).retain(|key, _| !keys.contains(key));
		}
	}
}

/// Keep saturation inline for the common single-channel case. Only entities with
/// other live scalars allocate the secondary map, shared across staged batches.
#[derive(Clone, Default)]
struct MaterialInstance {
	generation: u64,
	saturation: Option<Transition>,
	additional: Option<Arc<BTreeMap<MaterialFloat, Transition>>>,
}

impl MaterialInstance {
	fn get(&self, parameter: MaterialFloat) -> Option<&Transition> {
		match parameter {
			MaterialFloat::Saturation => self.saturation.as_ref(),
			_ => self.additional.as_ref()?.get(&parameter),
		}
	}

	fn set(&mut self, parameter: MaterialFloat, transition: Transition) {
		if parameter == MaterialFloat::Saturation {
			self.saturation = Some(transition);
		} else {
			Arc::make_mut(self.additional.get_or_insert_default()).insert(parameter, transition);
		}
	}

	/// Return whether clearing this channel removed the last override.
	fn clear(&mut self, parameter: MaterialFloat) -> bool {
		if parameter == MaterialFloat::Saturation {
			self.saturation = None;
		} else if let Some(additional) = &mut self.additional {
			Arc::make_mut(additional).remove(&parameter);
			if additional.is_empty() {
				self.additional = None;
			}
		}
		self.saturation.is_none() && self.additional.is_none()
	}

	fn active(&self, tick: u64) -> bool {
		self.saturation.as_ref().is_some_and(|t| t.active(tick))
			|| self
				.additional
				.as_ref()
				.is_some_and(|map| map.values().any(|t| t.active(tick)))
	}

	fn sample(&self, tick: u64) -> MaterialOverrides {
		let mut values = MaterialOverrides {
			saturation: self.saturation.as_ref().map(|t| t.sample(tick)),
			..Default::default()
		};
		if let Some(additional) = &self.additional {
			for (&parameter, transition) in additional.iter() {
				values.set(parameter, transition.sample(tick));
			}
		}
		values
	}
}

#[derive(Clone)]
struct Transition {
	from: f32,
	to: f32,
	start_tick: u64,
	duration_ticks: u32,
}

impl Transition {
	fn active(&self, tick: u64) -> bool {
		tick - self.start_tick < u64::from(self.duration_ticks)
	}

	fn sample(&self, tick: u64) -> f32 {
		if !self.active(tick) {
			return self.to;
		}
		let fraction = (tick - self.start_tick) as f32 / self.duration_ticks as f32;
		self.from + (self.to - self.from) * fraction
	}
}

#[cfg(test)]
#[path = "../../tests/unit/simulation_materials.rs"]
mod tests;
