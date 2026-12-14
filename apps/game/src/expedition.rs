//! One atomic, user-local save per project and startup scene. The exported
//! package remains read-only and a failed restore keeps the active game.
use super::{
	GameApp, Instant, Key, Path, PathBuf, ProjectData, SceneId,
	local_player_files::{lock, ordinary_file, profile_directory, read_bounded},
};
use engine_gameplay_catalog::expedition::{ExpeditionProgress, ID};
use runtime::{
	scene_data::{ParsedScene, parse_json},
	scene_io::{load_confined_data_from_canonical_root, read_confined_scene_source, replace_bytes},
	scene_load_timing::{Outcome, SceneLoadTiming, Scope},
};
use sha2::{Digest, Sha256};

#[derive(Default)]
pub(super) struct Storage {
	slot: Option<Slot>,
	last_checkpoint: u32,
	retry_after: Option<Instant>,
	notice: Option<(Instant, &'static str)>,
}

impl Storage {
	/// Identify the save from the exact bytes used to start this run. A later
	/// scene edit must never redirect an autosave into a different game's slot.
	pub(super) fn load_entry(
		root: &Path,
		project: &ProjectData,
		scene: &SceneId,
	) -> Result<(PathBuf, ParsedScene, Self), String> {
		let relative = Path::new(project.scene_path(scene)?);
		if project.gameplay_module.as_deref() != Some(ID) || scene != &project.startup_scene_id {
			let (path, parsed) = load_confined_data_from_canonical_root(root, relative)?;
			return Ok((path, parsed, Self::default()));
		}
		let (path, source) = read_confined_scene_source(root, relative)?;
		let parsed = parse_json(&source)
			.map_err(|e| format!("Failed to load scene '{}': {e}", path.display()))?;
		let slot = Slot::new(&project.to_json()?, &source);
		Ok((
			path,
			parsed,
			Self {
				slot: Some(slot),
				..Self::default()
			},
		))
	}

	fn slot(&self) -> Result<&Slot, String> {
		self.slot
			.as_ref()
			.ok_or_else(|| "No expedition startup scene".into())
	}

	pub(super) fn pinned_source(&self, project: &ProjectData, scene: &SceneId) -> Option<[u8; 32]> {
		(scene == &project.startup_scene_id).then_some(self.slot.as_ref()?.source_hash)
	}

	pub fn prompt(&self, save: bool, resume: bool) -> String {
		let keys = match (save, resume) {
			(true, true) => "F5 Save  /  F9 Resume",
			(true, false) => "F5 Save",
			(false, true) => "F9 Resume",
			_ => "",
		};
		match self.notice.filter(|(when, _)| when.elapsed().as_secs() < 4) {
			Some((_, text)) => format!("{text}   {keys}"),
			None => keys.into(),
		}
	}
	fn notify(&mut self, result: Result<(), String>, ok: &'static str, failure: &'static str) {
		let text = if let Err(reason) = result {
			tracing::warn!(%reason,"Expedition checkpoint");
			failure
		} else {
			ok
		};
		self.notice = Some((Instant::now(), text));
	}
}

#[derive(PartialEq, Eq)]
struct Slot {
	name: String,
	source_hash: [u8; 32],
}

impl Slot {
	fn new(project: &str, source: &str) -> Self {
		let digest = Sha256::new()
			.chain_update(project)
			.chain_update([0])
			.chain_update(source)
			.finalize();
		Self {
			name: format!("{digest:x}.json"),
			source_hash: Sha256::digest(source.as_bytes()).into(),
		}
	}

	fn path(&self, root: &Path, create: bool) -> Result<PathBuf, String> {
		let folder = profile_directory(root, &["GameEngine", "Expedition"], create)?
			.ok_or("No saved expedition")?;
		Ok(folder.join(&self.name))
	}

	fn check_document(&self, project: &str, source: &str) -> Result<(), String> {
		if self != &Self::new(project, source) {
			return Err("The startup scene changed. Restart before resuming.".into());
		}
		Ok(())
	}
}

fn write(path: &Path, data: &[u8]) -> Result<(), String> {
	let _guard = lock(&path.with_extension("lock"))?;
	ordinary_file(path)?;
	replace_bytes(path, data)
}

impl GameApp {
	pub(super) fn active_expedition(&self) -> Option<&ExpeditionProgress> {
		if !self.standalone_runtime
			|| self.smoke_test
			|| self.recording_gameplay()
			|| self.replaying_playtest()
			|| self.scene_transition.is_some()
			|| self.failed_scene_transition.is_some()
			|| self.editor.pending_play_scene().is_some()
			|| self.editor.play_scene_id() != Some(&self.project.as_ref()?.startup_scene_id)
		{
			return None;
		}
		self.editor.play_progress()
	}

	fn checkpoint_document(&self) -> Result<(PathBuf, String), String> {
		let project = self.project.as_ref().ok_or("No active project")?;
		let root = self.asset_root.as_deref().ok_or("No active assets")?;
		let (path, source) = read_confined_scene_source(
			root,
			Path::new(project.scene_path(&project.startup_scene_id)?),
		)?;
		self.expedition
			.slot()?
			.check_document(&project.to_json()?, &source)?;
		Ok((path, source))
	}

	fn checkpoint_path(&self, create: bool) -> Result<PathBuf, String> {
		let root = self
			.player_controls
			.storage_root()
			.ok_or("No local storage")?;
		self.expedition.slot()?.path(root, create)
	}

	fn checkpoint_data(&self, manual: bool) -> Result<Vec<u8>, String> {
		let mut state = *self
			.editor
			.play_progress::<ExpeditionProgress>()
			.ok_or("No active expedition")?;
		if manual {
			let player = self
				.editor
				.play_world()
				.and_then(|w| w.data().local_player())
				.ok_or("No active player")?;
			state = state.at_position(player.transform.position);
		}
		state.to_bytes()
	}

	fn save_expedition(&mut self, manual: bool) {
		let result = (|| {
			let data = self.checkpoint_data(manual)?;
			write(&self.checkpoint_path(true)?, &data)
		})();
		if result.is_ok() {
			self.expedition.last_checkpoint = self
				.editor
				.play_progress::<ExpeditionProgress>()
				.map_or(0, ExpeditionProgress::checkpoint_id);
			self.expedition.retry_after = None;
		} else {
			self.expedition.retry_after = Some(Instant::now() + std::time::Duration::from_secs(5));
		}
		self.expedition.notify(
			result,
			if manual { "Saved" } else { "Checkpoint saved" },
			"Save failed",
		);
	}

	fn restore_expedition(
		&mut self,
		path: PathBuf,
		source: &str,
		bytes: &[u8],
	) -> Result<(), String> {
		let project = self.project.as_ref().ok_or("No active project")?;
		let progress = ExpeditionProgress::from_bytes(bytes, project)?;
		let document = std::sync::Arc::new(progress.restored_document(&parse_json(source)?.data)?);
		let prepared = self.editor.prepare_restored_game(
			project.startup_scene_id.clone(),
			document.clone(),
			progress,
		)?;
		let mut timing = SceneLoadTiming::new("player", Scope::Play, Instant::now());
		if let Err(e) = self.adopt_prepared_scene(&document, prepared, path, &mut timing) {
			timing.finish(Outcome::Failed);
			return Err(e);
		}
		self.scene_load_timing = Some(timing);
		self.feedback_audio.invalidate();
		self.feedback_captions.clear();
		self.expedition.last_checkpoint = progress.checkpoint_id();
		self.expedition.retry_after = None;
		Ok(())
	}

	fn present_checkpoint(&mut self) -> Result<(), String> {
		// Project inventory visibility and beacon colour even for a completed
		// game. The stepper caps each advance at 250 ms and uses f64 seconds.
		let hz = self.project.as_ref().ok_or("No active project")?.fixed_hz;
		let mut dt = 1.0 / f64::from(hz.max(1));
		while dt > 0.25 {
			self.tick_play(0.25)?;
			dt -= 0.25;
		}
		self.tick_play((dt as f32).next_up().min(0.25))
	}

	pub(super) fn expedition_shortcuts(&mut self) -> bool {
		if self.active_expedition().is_none() {
			return false;
		}
		if self.player_shortcut_pressed(Key::F9) {
			let result = (|| {
				let slot = self.checkpoint_path(false)?;
				let bytes = read_bounded(&slot, ExpeditionProgress::MAX_SAVE_BYTES)?
					.ok_or("No saved expedition")?;
				let (path, source) = self.checkpoint_document()?;
				self.restore_expedition(path, &source, &bytes)
			})();
			let (result, failure) = match result {
				Ok(()) => (
					self.present_checkpoint(),
					"Resumed, but scene update failed",
				),
				Err(e) => (Err(e), "No compatible save"),
			};
			self.expedition.notify(result, "Resumed", failure);
			return true;
		}
		if self.player_shortcut_pressed(Key::F5) {
			self.save_expedition(true);
		}
		false
	}

	pub(super) fn expedition_checkpoint(&mut self) {
		if let Some(progress) = self.active_expedition() {
			let id = progress.checkpoint_id();
			if id != 0
				&& id != self.expedition.last_checkpoint
				&& self
					.expedition
					.retry_after
					.is_none_or(|deadline| Instant::now() >= deadline)
			{
				self.save_expedition(false);
			}
		}
	}

	/// Exercise the packaged project and GPU adoption without touching the
	/// player's local save slot, even when smoke is run on a real installation.
	pub(super) fn exercise_expedition(&mut self) -> Result<(), String> {
		if self.editor.play_progress::<ExpeditionProgress>().is_none()
			|| self.expedition.slot.is_none()
		{
			return Ok(());
		}
		let (path, source) = self.checkpoint_document()?;
		let bytes = self.checkpoint_data(true)?;
		self.restore_expedition(path, &source, &bytes)?;
		self.present_checkpoint()?;
		if self
			.editor
			.play_progress::<ExpeditionProgress>()
			.and_then(|p| p.checkpoint())
			.is_none()
		{
			return Err("Could not resume the expedition".into());
		}
		self.render()?;
		self.wait_for_gpu()?;
		println!("EXPEDITION_CHECKPOINT_OK");
		Ok(())
	}
}

#[test]
fn expedition_slots_are_isolated_bounded_and_replace_atomically() {
	let temp = tempfile::tempdir().unwrap();
	let running = Slot::new("project", "scene");
	let first = running.path(temp.path(), true).unwrap();
	let other = Slot::new("project", "other")
		.path(temp.path(), false)
		.unwrap();
	running.check_document("project", "scene").unwrap();
	assert!(running.check_document("project", "other").is_err());
	assert!(running.check_document("different", "scene").is_err());
	assert_ne!(first, other);
	assert_ne!(
		first,
		Slot::new("different", "scene")
			.path(temp.path(), false)
			.unwrap()
	);
	write(&first, b"123").unwrap();
	write(&first, b"456").unwrap();
	assert_eq!(read_bounded(&first, 3).unwrap().unwrap(), b"456");
	assert!(read_bounded(&first, 2).is_err());
	assert_eq!(read_bounded(&other, 3).unwrap(), None);
}
