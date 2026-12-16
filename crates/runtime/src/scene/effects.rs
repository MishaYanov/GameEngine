//! Per-scene material program table. Commands invalidate it only when entries
//! change. Neither transforms nor animated surface controls recompile programs.
use super::{EntityId, Scene};
use engine_core::material::effect::{EffectWords, MAX_PROGRAMS};
use std::collections::HashMap;

#[derive(Default, Clone)]
pub(super) struct EffectTable {
	pub(super) programs: Vec<EffectWords>,
	slots: HashMap<EntityId, u32>,
	timed: Vec<EntityId>,
}

impl EffectTable {
	pub(super) fn slot(&self, id: EntityId) -> u32 {
		self.slots.get(&id).copied().unwrap_or(0)
	}

	fn register(&mut self, id: EntityId, words: &EffectWords) -> Result<(), String> {
		let slot = match self.programs.iter().position(|known| known == words) {
			Some(slot) => slot,
			None if self.programs.len() < MAX_PROGRAMS => {
				self.programs.push(*words);
				self.programs.len() - 1
			}
			None => return Err("Too many resident material effect variants".into()),
		};
		// Only validated instructions are stored. Opcode 4 reads environment time.
		if words.iter().skip(1).take(words[0][0] as usize).any(|word| word[0] == 4) {
			self.timed.push(id);
		}
		self.slots.insert(id, slot as u32 + 1);
		Ok(())
	}
}

impl Scene {
	/// Keep otherwise idle hosts advancing when the visible surface reads time.
	pub fn needs_surface_clock(&self) -> bool {
		self.has_flowing_water() || self.effect_table().is_ok_and(|table| {
			table.timed.iter().any(|id| self.id_indices.get(id).is_some_and(|&index| {
				let entry = &self.entries[index];
				entry.is_renderable() && self.active_surface_owner(entry)
			}))
		})
	}

	pub(super) fn effect_table(&self) -> Result<&EffectTable, String> {
		self.effects.get_or_init(|| {
			let mut table = EffectTable::default();
			for entry in &self.entries {
				if let Some(program) = &entry.effect {
					table.register(entry.id, program)?;
				}
			}
			Ok(table)
		}).as_ref().map_err(Clone::clone)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_declared_time_reads_require_presentation_ticks() {
		let mut table = EffectTable::default();
		let mut words = EffectWords::default();
		words[0] = [1, 0, 255, 0];
		words[1] = [1, 0, 0, 0];
		table.register(EntityId(3), &words).unwrap();
		assert!(table.timed.is_empty());
		words[0] = [3, 2, 255, 0];
		words[2] = [4, 0, 0, 0];
		words[3] = [8, 0, 1, 0];
		table.register(EntityId(4), &words).unwrap();
		assert_eq!(table.timed, [EntityId(4)]);
	}

	#[test]
	fn shared_programs_reuse_slots_and_overflow_preserves_valid_slots() {
		let mut table = EffectTable::default();
		for index in 0..MAX_PROGRAMS {
			let mut words = EffectWords::default();
			words[1][1] = index as u32;
			table.register(EntityId(index as u64), &words).unwrap();
		}
		table.register(EntityId(50), &EffectWords::default()).unwrap();
		assert_eq!(table.slot(EntityId(50)), 1);
		let mut overflow = EffectWords::default();
		overflow[1][1] = MAX_PROGRAMS as u32;
		assert!(table.register(EntityId(51), &overflow).is_err());
		assert_eq!(table.slot(EntityId(51)), 0);
		assert_eq!(table.programs.len(), MAX_PROGRAMS);
	}
}
