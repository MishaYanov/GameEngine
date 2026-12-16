//! Fixed-step material overrides. Only accepted commands detach the instance map.
//! Renderers observe a sampled snapshot after the entire tick batch commits.
use crate::{
	EntityKey,
	material::{MaterialFloat, MaterialSnapshot, definition::MaterialLibrary},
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
		let library = resolver(self.world.data())?;
		self.materials.library = library;
		self.materials.resolver = Some(Arc::clone(resolver));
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
			changed |= *slot != *previous;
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
		// Stable key order, with generation but without the random per-world ID.
		(!self.instances.0.is_empty()).then(|| {
			serde_json::Value::Array(
				self.instances
					.0
					.iter()
					.map(|(key, instance)| {
						serde_json::json!({
							"key": key, "generation": instance.generation,
							"saturation": self.snapshot[key], "from": instance.from,
							"to": instance.to, "start_tick": instance.start_tick,
							"duration_ticks": instance.duration_ticks,
						})
					})
					.collect(),
			)
		})
	}
}

/// Scoped to one simulation. Handle ownership is checked before staging a write.
#[derive(Clone, Default)]
pub(super) struct MaterialInstances(Arc<BTreeMap<EntityKey, Transition>>);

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
				definition.resolve_saturation(binding, material.saturation)?
			}
			Some(material) => material.effective_saturation(),
			None => parameter.default_value(),
		};
		let previous = self
			.0
			.get(&target.key)
			.filter(|t| t.generation == target.generation);
		if previous.is_some_and(|t| t.to == value && (duration_ticks > 0 || !t.active(tick))) {
			// Repeated activation must not keep extending the same transition.
			return Ok(());
		}
		let from = previous.map_or(authored, |t| t.sample(tick));
		let instances = Arc::make_mut(&mut self.0);
		if value == authored && (duration_ticks == 0 || from == value) {
			instances.remove(&target.key);
		} else {
			instances.insert(
				target.key,
				Transition {
					generation: target.generation,
					from,
					to: value,
					start_tick: tick,
					duration_ticks: if from == value { 0 } else { duration_ticks },
				},
			);
		}
		Ok(())
	}

	pub(super) fn remove(&mut self, keys: &HashSet<EntityKey>) {
		if keys.iter().any(|key| self.0.contains_key(key)) {
			Arc::make_mut(&mut self.0).retain(|key, _| !keys.contains(key));
		}
	}
}

#[derive(Clone)]
struct Transition {
	generation: u64,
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
