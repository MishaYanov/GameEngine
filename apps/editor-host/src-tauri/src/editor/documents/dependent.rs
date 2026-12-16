//! The manifest rename commits scenes that cannot be opened with the old manifest.
//! Keep their exact prior bytes until then, including across an Editor restart.
use super::*;
use runtime::scene_catalog::MAX_PROJECT_SCENES;
use serde::{Deserialize, Serialize};
use std::io;

const JOURNAL: &str = ".engine-save-v1.json";
const MAX_JOURNAL_BYTES: u64 = runtime::editor::EditorSession::MAX_RETAINED_DOCUMENT_BYTES as u64;

#[derive(Serialize, Deserialize)]
struct PendingSave {
	before: Option<Fingerprint>,
	after: Fingerprint,
	#[serde(deserialize_with = "read_backups")]
	scenes: Vec<SceneBackup>,
}

#[derive(Serialize, Deserialize)]
struct SceneBackup {
	path: String,
	original: String,
	baseline: Fingerprint,
	replacement: Fingerprint,
}

// Imported journals must obey the same scene count as an authored project.
fn read_backups<'de, D: serde::Deserializer<'de>>(source: D) -> Result<Vec<SceneBackup>, D::Error> {
	struct Backups;
	impl<'de> serde::de::Visitor<'de> for Backups {
		type Value = Vec<SceneBackup>;

		fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
			write!(f, "at most {MAX_PROJECT_SCENES} scene backups")
		}

		fn visit_seq<A: serde::de::SeqAccess<'de>>(
			self,
			mut entries: A,
		) -> Result<Self::Value, A::Error> {
			let mut backups = Vec::new();
			while backups.len() < MAX_PROJECT_SCENES {
				let Some(backup) = entries.next_element()? else {
					return Ok(backups);
				};
				backups.push(backup);
			}
			if entries.next_element::<serde::de::IgnoredAny>()?.is_some() {
				return Err(serde::de::Error::custom(
					"Too many scene backups in Save All recovery",
				));
			}
			Ok(backups)
		}
	}
	source.deserialize_seq(Backups)
}

// JSON quoting can expand the original bytes. Enforce the encoded limit as
// the buffer drains so an oversized journal never fills the temporary file.
struct JournalWriter<W> {
	output: W,
	remaining: u64,
}

impl<W: Write> Write for JournalWriter<W> {
	fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
		if bytes.len() as u64 > self.remaining {
			return Err(io::Error::other(
				"Dependent scene backups exceed the save recovery budget",
			));
		}
		let count = self.output.write(bytes)?;
		self.remaining -= count as u64;
		Ok(count)
	}

	fn flush(&mut self) -> io::Result<()> {
		self.output.flush()
	}
}

fn read_original(path: &Path, scene_limit: u64, remaining: &mut u64) -> Result<Vec<u8>, String> {
	let bytes = read_bounded(path, scene_limit.min(*remaining)).map_err(|error| {
		format!(
			"Cannot back up '{}' within the save recovery budget: {error}",
			path.display()
		)
	})?;
	*remaining -= bytes.len() as u64;
	Ok(bytes)
}

pub(super) fn ensure_available(manifest: &Path) -> Result<(), String> {
	match fs::symlink_metadata(manifest.with_file_name(JOURNAL)) {
		Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
		_ => Err(
			"A project save is pending. Reopen the project to finish recovery before saving."
				.into(),
		),
	}
}

pub(super) fn validate_scene(
	root: &Path,
	project: Option<&ProjectData>,
	path: &str,
	scene: &SceneData,
) -> Result<(), String> {
	let Some(project) = project else {
		return ProjectData::for_scene("Untitled", path, scene).map(drop);
	};
	let key = scene_path_key(path);
	if let Some(entry) = project
		.scenes
		.iter()
		.find(|e| scene_path_key(e.asset_path()) == key)
	{
		return project.validate_scene_for(entry.id(), scene);
	}
	// A Save As destination need not belong to the old catalog. The old
	// manifest still points at the original, so also check filesystem aliases.
	let output = resolve_output(root, path)?;
	for entry in project.scenes.iter() {
		if same_destination(&output, &resolve_output(root, entry.asset_path())?)? {
			return project.validate_scene_for(entry.id(), scene);
		}
	}
	Ok(())
}

impl EditorWorkspace {
	pub(super) fn saved_manifest(&self) -> Result<Option<ProjectData>, String> {
		verify_saved_parent(&self.project_path)?;
		let Some(expected) = self.saved_files.manifest else {
			verify_disk_baseline(&self.project_path, None, MAX_PROJECT_BYTES)?;
			return Ok(None);
		};
		let (project, actual) =
			read_project_with_fingerprint(&self.project_path, "check_saved_project")?;
		if actual != expected {
			return Err("Save conflict: project.json changed on disk. Review the disk version before saving.".into());
		}
		Ok(Some(project))
	}

	pub(super) fn publish_dependent(
		&mut self,
		targets: &[SaveTarget],
		indices: &[usize],
		files: &mut Vec<SaveFileReport>,
	) -> Result<(), String> {
		let (&manifest, scenes) = indices.split_last().ok_or("Missing manifest target")?;
		let path = self.project_path.with_file_name(JOURNAL);
		let stage = || {
			let pending = PendingSave::prepare(
				self,
				&targets[manifest],
				scenes.iter().map(|&i| &targets[i]),
			)?;
			let lock = pending.write(&path, MAX_JOURNAL_BYTES)?;
			Ok::<_, String>((pending, lock))
		};
		let (pending, _lock) = match stage() {
			Ok(staged) => staged,
			Err(error) => {
				files[manifest].outcome = SaveOutcome::Failed;
				files[manifest].message = Some(format!("Cannot stage Save All: {error}"));
				return Ok(());
			}
		};
		if let Err(message) =
			verify_disk_baseline(&self.project_path, pending.before, MAX_PROJECT_BYTES)
		{
			files[manifest].outcome = SaveOutcome::Conflict;
			files[manifest].message = Some(message);
			return remove_journal(&path);
		}
		let previous = self.saved_files.clone();
		for &index in indices {
			if let Err((outcome, message)) = self.publish_target(&targets[index]) {
				self.saved_files = previous;
				files[index].outcome = outcome;
				files[index].message = Some(match pending.restore(&self.project_path, &self.asset_root) {
					Ok(()) => message,
					Err(error) => format!("{message}. Save recovery could not finish: {error}. Reopen the project before saving."),
				});
				return Ok(());
			}
		}
		for &index in indices {
			self.mark_target_saved(&targets[index])?;
			files[index].outcome = SaveOutcome::Written;
		}
		self.recovery_after_save();
		if let Err(error) = remove_journal(&path) {
			// The manifest was published. Return its new revision even on cleanup failure.
			engine_logger::warn!(target: "editor", "Save All committed but cleanup failed: {error}");
			files.push(SaveFileReport {
				path: JOURNAL.into(),
				outcome: SaveOutcome::Failed,
				message: Some(format!(
					"Files saved. Reopen the project to finish recovery cleanup. {error}"
				)),
			});
		}
		Ok(())
	}
}

impl PendingSave {
	fn prepare<'a>(
		workspace: &EditorWorkspace,
		manifest: &SaveTarget,
		scenes: impl Iterator<Item = &'a SaveTarget>,
	) -> Result<Self, String> {
		let mut backups = Vec::new();
		let mut remaining = MAX_JOURNAL_BYTES;
		for scene in scenes {
			let (output, baseline, limit) = scene.destination(workspace)?;
			let bytes = read_original(&output, limit as u64, &mut remaining)?;
			let baseline = baseline.ok_or("Missing dependent scene baseline")?;
			if fingerprint(&bytes) != baseline {
				return Err(format!("Save conflict: '{}' changed on disk", scene.path()));
			}
			backups.push(SceneBackup {
				path: scene.path().to_owned(),
				baseline,
				original: String::from_utf8(bytes).map_err(|error| error.to_string())?,
				replacement: fingerprint(scene.encode()?.as_bytes()),
			});
		}
		Ok(Self {
			before: workspace.saved_files.manifest,
			after: fingerprint(manifest.encode()?.as_bytes()),
			scenes: backups,
		})
	}

	fn write(&self, path: &Path, limit: u64) -> Result<File, String> {
		if self.scenes.len() > MAX_PROJECT_SCENES {
			return Err("Too many scene backups in Save All recovery".into());
		}
		verify_saved_parent(path)?;
		let mut temp =
			tempfile::NamedTempFile::new_in(path.parent().ok_or("Missing project directory")?)
				.map_err(|error| error.to_string())?;
		{
			let mut out = io::BufWriter::new(JournalWriter {
				output: &mut temp,
				remaining: limit,
			});
			serde_json::to_writer(&mut out, self).map_err(|error| error.to_string())?;
			out.flush().map_err(|error| error.to_string())?;
		}
		let file = temp.as_file();
		file.sync_all().map_err(|error| error.to_string())?;
		file.try_lock().map_err(|error| error.to_string())?;
		temp.persist_noclobber(path)
			.map_err(|error| format!("Cannot reserve {}: {error}", path.display()))
	}

	fn restore(&self, manifest: &Path, root: &Path) -> Result<(), String> {
		let path = manifest.with_file_name(JOURNAL);
		let current = disk_fingerprint(manifest, MAX_PROJECT_BYTES)?;
		if current == Some(self.after) {
			return remove_journal(&path);
		}
		if current != self.before {
			return Err("Save conflict: project.json changed during Save All".into());
		}
		let project = current
			.map(|_| read_project_with_fingerprint(manifest, "recover_project").map(|v| v.0))
			.transpose()?;
		let mut restore = Vec::new();
		let mut seen = HashSet::new();
		for backup in &self.scenes {
			let output = resolve_existing(root, &backup.path)?;
			if !seen.insert(output.clone())
				|| backup.original.len() > MAX_SCENE_BYTES
				|| fingerprint(backup.original.as_bytes()) != backup.baseline
			{
				return Err("Invalid or damaged scene backup in Save All recovery".into());
			}
			if disk_fingerprint(&output, MAX_SCENE_BYTES)? == Some(backup.baseline) {
				continue;
			}
			// A journal can arrive with an imported project. Only undo our exact
			// replacement, and only if it would prevent the old project opening.
			let (scene, actual) = read_scene_with_fingerprint(&output, "recover_scene")?;
			if actual != backup.replacement
				|| validate_scene(root, project.as_ref(), &backup.path, &scene).is_ok()
			{
				return Err(format!(
					"Save conflict: '{}' changed during Save All",
					backup.path
				));
			}
			let mut original = SceneData::from_json(&backup.original)?;
			original.migrate_legacy_lights()?;
			validate_scene(root, project.as_ref(), &backup.path, &original)?;
			restore.push((output, backup));
		}
		for (output, backup) in restore {
			verify_disk_baseline(manifest, self.before, MAX_PROJECT_BYTES)?;
			verify_disk_baseline(&output, Some(backup.replacement), MAX_SCENE_BYTES)?;
			runtime::scene_io::replace_bytes(&output, backup.original.as_bytes())?;
		}
		remove_journal(&path)
	}
}

fn remove_journal(path: &Path) -> Result<(), String> {
	fs::remove_file(path).map_err(|error| format!("Cannot clear {}: {error}", path.display()))
}

pub(in crate::editor) fn recover_save(manifest: &Path, root: &Path) -> Result<(), String> {
	let path = manifest.with_file_name(JOURNAL);
	match fs::symlink_metadata(&path) {
		Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
		Ok(metadata) if metadata.is_file() && metadata.len() <= MAX_JOURNAL_BYTES => (),
		_ => {
			return Err(format!(
				"Cannot inspect save recovery file '{}'",
				path.display()
			))
		}
	}
	verify_saved_parent(&path)?;
	let file = File::open(&path).map_err(|error| error.to_string())?;
	file.try_lock()
		.map_err(|_| "Another Editor is saving this project")?;
	let reader = std::io::BufReader::new((&file).take(MAX_JOURNAL_BYTES));
	let pending: PendingSave = serde_json::from_reader(reader)
		.map_err(|error| format!("Cannot recover Save All: {error}"))?;
	pending.restore(manifest, root)
}

#[cfg(test)]
mod tests {
	use super::*;

	fn backup(index: usize) -> SceneBackup {
		let original = "{\"name\":\"Tree\"}\n".to_owned();
		SceneBackup {
			path: format!("scenes/{index}.json"),
			baseline: fingerprint(original.as_bytes()),
			original,
			replacement: [1; 32],
		}
	}

	#[test]
	fn backup_reads_obey_both_the_scene_and_remaining_journal_limits() {
		let temp = tempfile::tempdir().unwrap();
		let path = temp.path().join("main.json");
		fs::write(&path, b"{}\n").unwrap();
		let mut remaining = 5;
		assert!(read_original(&path, 2, &mut remaining).is_err());
		assert_eq!(read_original(&path, 3, &mut remaining).unwrap(), b"{}\n");
		assert_eq!(remaining, 2);
		assert!(read_original(&path, 3, &mut remaining).is_err());
		assert_eq!(remaining, 2);
	}

	#[test]
	fn journal_writer_rejects_excess_bytes_before_they_reach_the_file() {
		let mut writer = JournalWriter {
			output: Vec::new(),
			remaining: 4,
		};
		writer.write_all(b"abc").unwrap();
		assert!(writer.write_all(b"de").is_err());
		assert_eq!(writer.output, b"abc");
	}

	#[test]
	fn encoded_journal_limit_includes_escaping_and_prevents_partial_publication() {
		let temp = tempfile::tempdir().unwrap();
		let root = temp.path().canonicalize().unwrap();
		let path = root.join(JOURNAL);
		let pending = PendingSave {
			before: None,
			after: [2; 32],
			scenes: vec![backup(0)],
		};
		let encoded = serde_json::to_vec(&pending).unwrap();
		let limit = encoded.len() as u64;
		let error = pending.write(&path, limit - 1).unwrap_err();
		assert!(error.contains("save recovery budget"), "{error}");
		assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
		drop(pending.write(&path, limit).unwrap());
		assert_eq!(fs::read(&path).unwrap(), encoded);
	}

	#[test]
	fn imported_journals_obey_the_project_scene_limit() {
		let mut pending = PendingSave {
			before: None,
			after: [2; 32],
			scenes: (0..MAX_PROJECT_SCENES).map(backup).collect(),
		};
		let encoded = serde_json::to_vec(&pending).unwrap();
		let decoded: PendingSave = serde_json::from_slice(&encoded).unwrap();
		assert_eq!(decoded.scenes.len(), MAX_PROJECT_SCENES);
		pending.scenes.push(backup(MAX_PROJECT_SCENES));
		let encoded = serde_json::to_vec(&pending).unwrap();
		let error = serde_json::from_slice::<PendingSave>(&encoded)
			.err()
			.unwrap();
		assert!(error.to_string().contains("Too many scene backups"));
	}
}
