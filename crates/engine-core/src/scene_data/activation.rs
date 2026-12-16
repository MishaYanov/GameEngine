use std::collections::HashMap;

use glam::Mat4;

use super::{EntityKey, SceneData, ValidatedScene};

struct HierarchyActivation<'a> {
	indices: HashMap<&'a EntityKey, usize>,
	states: Vec<Option<bool>>,
}

impl ValidatedScene<'_> {
	/// Effective activation in entity order. `None` means every object is active.
	pub fn effective_activation(self) -> Option<Vec<bool>> {
		self.data().activation_flags()
	}
}

impl SceneData {
	/// Resolve transforms and effective activation in entity order for a hierarchy
	/// that may still be under construction, such as a merged world preview.
	pub fn world_matrices_with_activation(
		&self,
	) -> Result<impl ExactSizeIterator<Item = (Mat4, bool)>, String> {
		// Resolve first to reject cycles and missing parents before walking ancestors.
		let matrices = self.world_matrices()?;
		let active = self.activation_flags();
		Ok(matrices
			.into_iter()
			.enumerate()
			.map(move |(i, matrix)| (matrix, active.as_ref().is_none_or(|flags| flags[i]))))
	}

	fn activation_flags(&self) -> Option<Vec<bool>> {
		self.hierarchy_activation().map(|activity| {
			activity
				.states
				.into_iter()
				.map(|active| active == Some(true))
				.collect()
		})
	}

	/// Projects authored activation into the isolated Play document after hierarchy validation.
	pub(crate) fn project_runtime_activation(&mut self) {
		let Some(HierarchyActivation { indices, states }) = self.hierarchy_activation() else {
			return;
		};
		let default_camera_inactive = self
			.default_game_camera
			.as_ref()
			.is_some_and(|key| states[indices[key]] == Some(false));
		let active_sky_inactive = self
			.environment
			.active_sky
			.as_ref()
			.is_some_and(|key| states[indices[key]] == Some(false));

		if default_camera_inactive {
			self.default_game_camera = None;
			self.camera = Default::default();
		}
		if active_sky_inactive {
			self.environment.active_sky = None;
		}
		for (entity, active) in self.entities.iter_mut().zip(states) {
			if active == Some(false) {
				entity.active = false;
				entity.renderable = false;
				entity.collision_enabled = false;
				entity.native_behaviors.clear();
				entity.scripts.clear();
				entity.character_controller = None;
				entity.player_controller = None;
				entity.animation = None;
				entity.animator = None;
				entity.interactable = None;
				entity.camera = None;
				entity.audio_source = None;
				entity.sky = None;
				entity.particle_emitter = None;
			}
		}
	}

	fn hierarchy_activation(&self) -> Option<HierarchyActivation<'_>> {
		if self.entities.iter().all(|entity| entity.active) {
			return None;
		}

		let indices: HashMap<_, _> = self
			.entities
			.iter()
			.enumerate()
			.map(|(index, entity)| (&entity.key, index))
			.collect();
		let mut states = vec![None; self.entities.len()];
		let mut lineage = Vec::new();
		for index in 0..self.entities.len() {
			let mut current = Some(index);
			while let Some(index) = current.filter(|index| states[*index].is_none()) {
				lineage.push(index);
				current = self.entities[index].parent.as_ref().map(|key| indices[key]);
			}
			let mut active = current.and_then(|index| states[index]).unwrap_or(true);
			for index in lineage.drain(..).rev() {
				active &= self.entities[index].active;
				states[index] = Some(active);
			}
		}
		Some(HierarchyActivation { indices, states })
	}
}
