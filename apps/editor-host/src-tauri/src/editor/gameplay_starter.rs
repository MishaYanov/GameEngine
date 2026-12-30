//! Create project-owned Rust rules. The host selects embedded source and fixed paths.
#[cfg(test)]
#[path = "gameplay_starter_tests.rs"]
mod tests;

use super::{
	documents::{self, Fingerprint},
	EditorWorkspace, ProjectData, ProjectLocation,
};
use gameplay_catalog::project_gameplay::{Progress, ID};
use runtime::project::MAX_PROJECT_BYTES;
use serde::{Deserialize, Serialize};
use std::{
	collections::BTreeMap,
	fs,
	path::{Path, PathBuf},
};

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Starter {
	GameplayBlank,
	GameplayCounter,
}

#[derive(Serialize)]
struct Overlay {
	name: String,
	priority: u8,
}

#[derive(Serialize)]
pub struct Inspection {
	ray: Option<gameplay_catalog::project_gameplay::TargetRay>,
	overlays: Vec<Overlay>,
	active: bool,
	run_id: Option<String>,
	values: BTreeMap<String, i32>,
	runtime: BTreeMap<String, i32>,
	variables: BTreeMap<String, String>,
	budget: Option<[u64; 2]>,
	controls_captured: bool,
	time_scale: f32,
	recent_events: Vec<gameplay_catalog::project_gameplay::SpatialEvent>,
	reload_state: &'static str,
	reload_count: u32,
	reload_error: Option<String>,
}

impl Starter {
	fn source(self) -> &'static [u8] {
		match self {
			Self::GameplayBlank => {
				include_bytes!("../../../../../examples/project-gameplay/templates/blank.rs")
			}
			Self::GameplayCounter => {
				include_bytes!("../../../../../examples/project-gameplay/templates/counter.rs")
			}
		}
	}

	pub(crate) fn create(self, name: &str, destination: &str) -> Result<PathBuf, String> {
		let target = compiler::project_path(name, destination)?;
		let staging = tempfile::Builder::new()
			.prefix(".gameplay-")
			.tempdir_in(destination.trim())
			.map_err(|e| e.to_string())?;
		let root = compiler::create_blank_project(
			name,
			staging
				.path()
				.to_str()
				.ok_or("Choose a Unicode project folder.")?,
		)?;
		let location = ProjectLocation::from_manifest(&root.join("project.json"))
			.map_err(|e| e.to_string())?;
		let (mut project, baseline) = documents::read_project_with_fingerprint(
			location.manifest(),
			"create_gameplay_project",
		)?;
		let json = self.configure(&mut project)?;
		self.publish(location.manifest(), location.assets(), baseline, &json)?;
		compiler::project_path(name, destination)?;
		fs::rename(root, &target).map_err(|e| format!("Cannot publish gameplay project. {e}"))?;
		Ok(target)
	}

	pub(super) fn configure(self, project: &mut ProjectData) -> Result<String, String> {
		if project.gameplay_module.is_some() || project.gameplay_settings.is_some() {
			return Err("The project already has gameplay rules or settings.".into());
		}
		project.gameplay_module = Some(ID.into());
		project.to_json()
	}

	/// Publish the source before the manifest, so the project can never point at a missing file.
	pub(super) fn publish(
		self,
		manifest: &Path,
		assets: &Path,
		baseline: Fingerprint,
		json: &str,
	) -> Result<(), String> {
		let location = ProjectLocation::from_manifest(manifest).map_err(|e| e.to_string())?;
		if location.manifest() != manifest
			|| location.assets() != assets
			|| assets != manifest.with_file_name("assets")
		{
			return Err(
				"Use the project's original assets folder to create a gameplay module.".into(),
			);
		}
		let directory = assets.join("gameplay");
		let path = directory.join("main.rs");
		fs::create_dir(&directory).map_err(|e| {
			format!("Cannot create assets/gameplay. Existing files and folders are protected. {e}")
		})?;
		let result = documents::verify_saved_parent(&path)
			.and_then(|()| runtime::scene_io::save_new_bytes(&path, self.source()));
		if let Err(error) = result {
			let _ = fs::remove_dir(&directory);
			return Err(error);
		}
		let source_hash = Some(documents::fingerprint(self.source()));
		let commit = documents::verify_saved_parent(&path)
			.and_then(|()| documents::verify_disk_baseline(&path, source_hash, self.source().len()))
			.and_then(|()| documents::verify_saved_parent(manifest))
			.and_then(|()| {
				documents::verify_disk_baseline(manifest, Some(baseline), MAX_PROJECT_BYTES)
			})
			.and_then(|()| documents::replace_project_bytes(manifest, json.as_bytes()));
		if let Err(error) = commit {
			// Only remove bytes that still match our new file. Never delete a user's edit.
			if documents::verify_saved_parent(&path).is_ok()
				&& documents::verify_disk_baseline(&path, source_hash, self.source().len()).is_ok()
				&& fs::remove_file(&path).is_ok()
				&& fs::remove_dir(&directory).is_ok()
			{
				return Err(error);
			}
			return Err(format!(
				"{error} Review the remaining assets/gameplay directory before retrying."
			));
		}
		Ok(())
	}
}

impl EditorWorkspace {
	pub(crate) fn inspect_gameplay(&self, generation: u64) -> Result<Inspection, String> {
		if generation != self.generation {
			return Err("Gameplay inspection belongs to a previous workspace.".into());
		}
		let session = self.backend.session();
		let (reload_state, reload_count, reload_error) = self.gameplay_reload_status();
		let progress = session.play_progress::<Progress>();
		Ok(Inspection {
			ray: gameplay_catalog::project_gameplay::target_ray(session),
			overlays: progress.map(|p| p.overlays().map(|(name, priority)| Overlay {
				name: name.to_owned(), priority,
			}).collect()).unwrap_or_default(),
			variables: progress
				.map(|p| {
					p.variables()
						.iter()
						.map(|(k, v)| (k.clone(), format!("Saved · {v:?}")))
						.chain(
							p.temporary_variables()
								.iter()
								.map(|(k, v)| (k.clone(), format!("Run · {v:?}"))),
						)
						.collect()
				})
				.unwrap_or_default(),
			budget: gameplay_catalog::project_gameplay::script_budget(session),
			controls_captured: progress.is_some_and(Progress::captures_controls),
			time_scale: progress.map_or(1., Progress::time_scale),
			active: session.project().gameplay_module.as_deref() == Some(ID),
			run_id: session.scene_audio_scope().map(|(id, _)| id.to_owned()),
			runtime: session
				.play_progress::<Progress>()
				.map(|p| p.runtime().clone())
				.unwrap_or_default(),
			recent_events: session
				.play_progress::<Progress>()
				.map(|p| p.recent_events().cloned().collect())
				.unwrap_or_default(),
			values: session
				.play_progress::<Progress>()
				.map(|p| p.values().clone())
				.unwrap_or_default(),
			reload_state,
			reload_count,
			reload_error,
		})
	}
}
