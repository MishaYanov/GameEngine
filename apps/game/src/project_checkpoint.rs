//! Only the installed Player touches this slot. Opt-in replay checks use a separate directory.
use super::{
	GameApp, Instant, PathBuf, SceneLoadScope, SceneLoadTiming,
	local_player_files::{lock, ordinary_file, profile_directory, read_bounded},
	scene_io,
};
use engine_gameplay_catalog::project_gameplay::{Checkpoint, Progress, save_slot};
use sha2::{Digest, Sha256};
use std::{path::Path, sync::Arc, time::Duration};

#[derive(Default)]
pub(super) struct Storage {
	slot: Option<PathBuf>,
	written: Option<Arc<Checkpoint>>,
	retry_after: Option<Instant>,
	pub notice: Option<&'static str>,
}

impl Storage {
	fn open(
		&mut self,
		root: &Path,
		project: &str,
		id: &str,
		version: u32,
	) -> Result<Option<Checkpoint>, String> {
		let hash = Sha256::new()
			.chain_update(project)
			.chain_update([0])
			.chain_update(id)
			.finalize();
		let folder = profile_directory(root, &["GameEngine", "Gameplay"], true)?
			.ok_or("No local save folder")?;
		let path = folder.join(format!("{hash:x}.json"));
		let save = read_bounded(&path, 16384)?
			.map(|data| Checkpoint::decode(&data, version))
			.transpose()?;
		self.slot = Some(path);
		Ok(save)
	}

	fn write(&mut self, checkpoint: &Arc<Checkpoint>) -> Result<(), String> {
		let Some(path) = &self.slot else {
			return Ok(());
		};
		if self
			.written
			.as_ref()
			.is_some_and(|last| Arc::ptr_eq(last, checkpoint) || last == checkpoint)
			|| self
				.retry_after
				.is_some_and(|deadline| Instant::now() < deadline)
		{
			return Ok(());
		}
		let _guard = lock(&path.with_extension("lock"))?;
		ordinary_file(path)?;
		scene_io::replace_bytes(path, &checkpoint.encode()?)?;
		self.written = Some(Arc::clone(checkpoint));
		self.notice = None;
		self.retry_after = None;
		Ok(())
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn checkpoint_reopens_only_for_the_same_game_slot_and_version() {
		let dir = tempfile::tempdir().unwrap();
		let root = dir.path();
		let mut writer = Storage::default();
		assert!(writer.open(root, "one", "run", 1).unwrap().is_none());
		let bytes = br#"{"version":1,"scene":"tower","values":{"step":3}}"#;
		let save = Arc::new(Checkpoint::decode(bytes, 1).unwrap());
		writer.write(&save).unwrap();
		let slot = writer.slot.unwrap();
		for (name, id) in [("two", "run"), ("one", "alternate")] {
			assert!(
				Storage::default()
					.open(root, name, id, 1)
					.unwrap()
					.is_none()
			);
		}
		let mut incompatible = Storage::default();
		assert!(incompatible.open(root, "one", "run", 2).is_err());
		assert!(incompatible.slot.is_none());
		let loaded = Storage::default()
			.open(root, "one", "run", 1)
			.unwrap()
			.unwrap();
		assert_eq!(loaded.scene().as_str(), "tower");
		assert_eq!(loaded.into_progress().values()["step"], 3);
		std::fs::write(&slot, b"broken").unwrap();
		let mut reader = Storage::default();
		assert!(reader.open(root, "one", "run", 1).is_err());
		reader.write(&save).unwrap();
		assert_eq!(std::fs::read(slot).unwrap(), b"broken");
	}
}

impl GameApp {
	pub(super) fn open_project_checkpoint(&mut self) {
		if !self.installed_project
			|| !self.standalone_runtime
			|| self.smoke_test
			|| self.portable_playtest.is_some()
			|| self.play_trace.is_some()
		{
			return;
		}
		if let Err(error) = self.load_project_checkpoint() {
			tracing::warn!(%error, "Could not restore gameplay checkpoint");
			// Never overwrite an unreadable, incompatible or rejected slot.
			self.project_checkpoint = Storage {
				notice: Some("Save unavailable. Progress is temporary."),
				..Default::default()
			};
		}
	}

	pub(super) fn open_replay_checkpoint(&mut self) -> Result<(), String> {
		let path = self.project_path.as_deref().ok_or("No installed project")?;
		let root = super::player_controls::PlayerControls::replay_storage_root(path)?;
		self.restore_checkpoint(&root)?;
		if self.project_checkpoint.slot.is_none() {
			return Err("--playtest-checkpoints requires a project gameplay save slot".into());
		}
		Ok(())
	}

	fn load_project_checkpoint(&mut self) -> Result<(), String> {
		let Some(root) = self.player_controls.storage_root().map(Path::to_path_buf) else {
			if save_slot(self.project.as_ref().ok_or("No active game")?)?.is_some() {
				return Err("No local storage".into());
			}
			return Ok(());
		};
		self.restore_checkpoint(&root)
	}

	fn restore_checkpoint(&mut self, root: &Path) -> Result<(), String> {
		let project = self.project.as_ref().ok_or("No active game")?;
		let Some((id, version)) = save_slot(project)? else {
			return Ok(());
		};
		let Some(save) = self
			.project_checkpoint
			.open(root, &project.name, &id, version)?
		else {
			return Ok(());
		};
		let scene = save.scene().clone();
		let (path, parsed) = scene_io::load_confined_data_from_canonical_root(
			self.asset_root.as_deref().ok_or("No active assets")?,
			Path::new(project.scene_path(&scene)?),
		)?;
		let data = Arc::new(parsed.data);
		let prepared =
			self.editor
				.prepare_restored_game(scene, Arc::clone(&data), save.into_progress())?;
		let mut timing = SceneLoadTiming::new("player", SceneLoadScope::Play, Instant::now());
		self.adopt_prepared_scene(&data, prepared, path, &mut timing)?;
		self.scene_load_timing = Some(timing);
		Ok(())
	}

	pub(super) fn save_project_checkpoint(&mut self) {
		if self.project_checkpoint.slot.is_none()
			|| self.scene_transition.is_some()
			|| self.editor.pending_play_scene().is_some()
		{
			return;
		}
		if let Some(save) = self
			.editor
			.play_progress::<Progress>()
			.and_then(Progress::checkpoint)
			&& let Err(error) = self.project_checkpoint.write(save)
		{
			self.project_checkpoint.retry_after = Some(Instant::now() + Duration::from_secs(5));
			self.project_checkpoint.notice = Some("Save failed. Retrying.");
			tracing::warn!(%error,"Could not write gameplay checkpoint");
		}
	}
}
