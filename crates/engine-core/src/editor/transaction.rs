use super::*;

impl EditorSession {
	pub(super) fn begin_transaction(&mut self, label: String) -> Result<(), String> {
		self.require_edit()?;
		self.require_no_transaction()?;
		if label.trim().is_empty() || label.len() > 256 || label.chars().any(char::is_control) {
			return Err("An edit label needs 1–256 bytes".into());
		}
		self.transaction = Some(Transaction {
			label,
			before: Arc::clone(&self.data),
			project: Arc::clone(&self.project),
			selection: self.selection.clone(),
		});
		self.bump();
		Ok(())
	}

	pub(super) fn commit_transaction(&mut self) -> Result<(), String> {
		self.require_edit()?;
		let transaction = self
			.transaction
			.as_ref()
			.ok_or("No grouped edit is active")?;
		let patch = Patch::between(
			&transaction.before,
			&self.data,
			&transaction.project,
			&self.project,
			&transaction.selection,
			&self.selection,
			transaction.label.clone(),
		)?
		.in_scene(self.active_scene_id.clone());
		self.history.record(patch)?;
		self.transaction = None;
		self.bump();
		Ok(())
	}

	pub(super) fn cancel_transaction(&mut self) -> Result<(), String> {
		self.require_edit()?;
		let transaction = self.transaction.take().ok_or("No grouped edit is active")?;
		self.data = transaction.before;
		self.project = transaction.project;
		self.selection = transaction.selection;
		self.scene_revision += 1;
		self.bump();
		Ok(())
	}

	/// Validate reviewed scene-local commands in one detached document.
	/// Batch publication uses the same command operations and history as manual edits.
	pub(crate) fn prepare_scene_property_batch(
		&self,
		expected_revision: u64,
		commands: Vec<Command>,
	) -> Result<SceneData, String> {
		let mut next = self.stage_scene_property_batch(expected_revision, commands)?;
		crate::linked_prefab::capture_overrides(&self.data, &mut next)?;
		next.refresh_game_camera_projection()?;
		self.validate_project_documents(&self.project, &self.active_scene_id, &next)?;
		Ok(next)
	}

	fn stage_scene_property_batch(
		&self,
		expected_revision: u64,
		commands: Vec<Command>,
	) -> Result<SceneData, String> {
		self.require_edit()?;
		self.require_no_transaction()?;
		if expected_revision != self.revision {
			return Err("The scene changed after this edit was prepared".into());
		}
		if commands.is_empty() || commands.len() > 16 {
			return Err("A reviewed edit needs 1 to 16 scene commands".into());
		}
		let mut next = (*self.data).clone();
		let mut selection = self.selection.clone();
		for command in commands {
			let allowed = match &command {
				Command::Rename { .. }
				| Command::SetTransforms {
					space: crate::command::TransformSpace::Local,
					snap: false,
					..
				} => true,
				Command::UpsertLight { light } => {
					light.kind == crate::scene_data::LightKind::Point
						&& !next.entities.iter().any(|entity| entity.key == light.key)
						&& !next.lights.iter().any(|entry| entry.key == light.key)
				}
				_ => false,
			};
			if !allowed {
				return Err("This command is outside the reviewed scene property scope".into());
			}
			CommandFactory::validate(&command)?;
			operations::apply(&mut next, &mut selection, &self.snap, &self.bounds, command)?;
		}
		Ok(next)
	}

	pub(crate) fn apply_scene_property_batch(
		&mut self,
		expected_revision: u64,
		commands: Vec<Command>,
	) -> Result<(), String> {
		let next = self.stage_scene_property_batch(expected_revision, commands)?;
		self.commit(next, self.selection.clone(), "Apply reviewed scene changes")
	}
}
