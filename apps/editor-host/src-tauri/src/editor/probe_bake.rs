//! Scene-scoped preparation and publication of diffuse probe grids.

use std::{
	collections::BTreeMap,
	path::PathBuf,
	sync::{
		atomic::{AtomicBool, Ordering},
		Arc, Mutex,
	},
};

use runtime::{
	asset_catalog::AssetId,
	assets::project_assets::{
		fingerprint, load_catalog, prepare_probe_grid_revision, PreparedAssetRevisions,
	},
	probe_grid::{bake::bake_probe_grid, ProbeGridLayout},
	project::ProjectData,
	scene_catalog::SceneId,
	SceneData,
};
use serde::{Deserialize, Serialize};

use super::{
	documents::{read_bounded, resolve_existing},
	EditorWorkspace,
};

static PROBE_WORKER: Mutex<()> = Mutex::new(());

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProbeBakeScope {
	scene_id: SceneId,
	expected_generation: u64,
	expected_revision: u64,
	request_id: AssetId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProbeBakeRequest {
	scene_id: SceneId,
	expected_generation: u64,
	expected_revision: u64,
	request_id: AssetId,
	min: [f32; 3],
	max: [f32; 3],
	dimensions: [u8; 3],
}

#[derive(Serialize)]
pub struct ProbeBakeResult {
	asset_id: AssetId,
	samples: usize,
}

pub(super) struct ProbeBakeJob {
	scope: ProbeBakeScope,
	worker_id: AssetId,
	asset_generation: u64,
	cancelled: Arc<AtomicBool>,
}

pub(crate) struct ProbeBakeWork {
	root: PathBuf,
	project: Arc<ProjectData>,
	scene: Arc<SceneData>,
	scope: ProbeBakeScope,
	worker_id: AssetId,
	layout: ProbeGridLayout,
	cancelled: Arc<AtomicBool>,
}

pub(crate) struct PreparedProbeBake {
	assets: PreparedAssetRevisions,
	samples: usize,
}

impl ProbeBakeScope {
	fn check(&self, editor: &EditorWorkspace) -> Result<(), String> {
		editor.check_terrain_scope(
			self.expected_generation,
			&self.scene_id,
			self.expected_revision,
		)
	}
}

impl Drop for ProbeBakeJob {
	fn drop(&mut self) {
		self.cancelled.store(true, Ordering::Release);
	}
}

impl ProbeBakeWork {
	pub(crate) fn worker_id(&self) -> &AssetId {
		&self.worker_id
	}

	pub(crate) fn prepare(self) -> Result<PreparedProbeBake, String> {
		let _worker = PROBE_WORKER
			.try_lock()
			.map_err(|_| "A probe grid bake is already running")?;
		let cancelled = || self.cancelled.load(Ordering::Acquire);
		if cancelled() {
			return Err("Probe bake was cancelled".into());
		}
		let catalog = load_catalog(&self.root)?;
		let keys = bridge::probe_bake_scene::dynamic_keys(&self.project, &self.scope.scene_id)?;
		let mut receipts = BTreeMap::new();
		let inputs = bridge::probe_bake_scene::prepare_with_model_check(
			&self.root,
			&self.scene,
			&catalog,
			&keys,
			cancelled,
			|path, bytes| {
				receipts.insert(path.to_path_buf(), (bytes.len(), fingerprint(bytes)));
				Ok(())
			},
		)?;
		let samples = self.layout.sample_count();
		let grid = bake_probe_grid(self.layout, &inputs.as_scene(), cancelled)?;
		if cancelled() {
			return Err("Probe bake was cancelled".into());
		}
		for (path, (size, digest)) in receipts {
			if cancelled() {
				return Err("Probe bake was cancelled".into());
			}
			let relative = path.to_str().ok_or("Probe model path requires Unicode")?;
			let full = resolve_existing(&self.root, &relative.replace('\\', "/"))?;
			let bytes = read_bounded(&full, size as u64)?;
			if bytes.len() != size || fingerprint(&bytes) != digest {
				return Err(
					"A model contributing to the probe grid changed during the bake".into(),
				);
			}
		}
		let assets = prepare_probe_grid_revision(&self.root, &grid)?;
		if load_catalog(&self.root)? != catalog {
			return Err("The asset catalog changed while baking probes".into());
		}
		Ok(PreparedProbeBake { assets, samples })
	}
}

impl EditorWorkspace {
	pub(crate) fn capture_probe_bake(
		&mut self,
		request: ProbeBakeRequest,
	) -> Result<ProbeBakeWork, String> {
		let scope = ProbeBakeScope {
			scene_id: request.scene_id,
			expected_generation: request.expected_generation,
			expected_revision: request.expected_revision,
			request_id: request.request_id,
		};
		scope.check(self)?;
		if self.probe_bake.is_some() {
			return Err("Finish or cancel the current probe bake first".into());
		}
		let layout = ProbeGridLayout::new(request.min, request.max, request.dimensions)?;
		let worker_id = AssetId::generate();
		let session = self.backend.session();
		let cancelled = Arc::new(AtomicBool::new(false));
		let work = ProbeBakeWork {
			root: self.asset_root.clone(),
			project: session.project_document(),
			scene: session.authored_document(),
			scope: scope.clone(),
			worker_id: worker_id.clone(),
			layout,
			cancelled: Arc::clone(&cancelled),
		};
		self.probe_bake = Some(ProbeBakeJob {
			scope,
			worker_id,
			asset_generation: self.scene_warming.asset_generation(),
			cancelled,
		});
		Ok(work)
	}

	pub(crate) fn cancel_probe_bake(&mut self, scope: ProbeBakeScope) -> Result<bool, String> {
		scope.check(self)?;
		if !self
			.probe_bake
			.as_ref()
			.is_some_and(|job| job.scope.request_id == scope.request_id)
		{
			return Ok(false);
		}
		self.probe_bake = None;
		Ok(true)
	}

	pub(crate) fn discard_stale_probe_bake(&mut self) {
		if self.probe_bake.as_ref().is_some_and(|job| {
			job.scope.check(self).is_err()
				|| job.asset_generation != self.scene_warming.asset_generation()
		}) {
			self.probe_bake = None;
		}
	}

	pub(crate) fn finish_probe_bake(
		&mut self,
		id: &AssetId,
		outcome: Result<PreparedProbeBake, String>,
	) -> Result<ProbeBakeResult, String> {
		self.discard_stale_probe_bake();
		if !self
			.probe_bake
			.as_ref()
			.is_some_and(|job| &job.worker_id == id)
		{
			return Err("Probe bake was cancelled or its source scene changed".into());
		}
		self.probe_bake = None;
		let PreparedProbeBake { assets, samples } = outcome?;
		let asset_id = assets
			.entries()
			.next()
			.ok_or("Missing prepared probe grid")?
			.id
			.clone();
		assets.publish()?;
		self.scene_warming.invalidate_assets();
		Ok(ProbeBakeResult { asset_id, samples })
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use std::fs;

	#[test]
	fn a_cancelled_worker_cannot_consume_a_reused_client_request_id() {
		let root = std::env::temp_dir()
			.canonicalize()
			.unwrap()
			.join(format!("probe-bake-{}", AssetId::generate().as_str()));
		fs::create_dir(&root).unwrap();
		struct TempProject(PathBuf);
		impl Drop for TempProject {
			fn drop(&mut self) {
				if self
					.0
					.canonicalize()
					.is_ok_and(|canonical| canonical == self.0)
				{
					let _ = fs::remove_dir_all(&self.0);
				}
			}
		}
		let _temp = TempProject(root.clone());
		fs::create_dir(root.join("scenes")).unwrap();
		let mut scene =
			SceneData::from_json(include_str!("../../../../game/assets/scenes/robots.json"))
				.unwrap();
		scene.entities.clear();
		scene.bindings.clear();
		scene.default_game_camera = None;
		scene.camera.follow = None;
		fs::write(root.join("scenes/probe.json"), scene.to_json().unwrap()).unwrap();
		let mut workspace =
			EditorWorkspace::open(root.to_str().unwrap(), "scenes/probe.json").unwrap();
		let scope = ProbeBakeScope {
			scene_id: workspace.backend.session().active_scene_id().clone(),
			expected_generation: workspace.generation,
			expected_revision: workspace.backend.session().revision(),
			request_id: AssetId::generate(),
		};
		let request = || ProbeBakeRequest {
			scene_id: scope.scene_id.clone(),
			expected_generation: scope.expected_generation,
			expected_revision: scope.expected_revision,
			request_id: scope.request_id.clone(),
			min: [0.0; 3],
			max: [2.0; 3],
			dimensions: [3; 3],
		};
		let first = workspace.capture_probe_bake(request()).unwrap();
		assert!(workspace.cancel_probe_bake(scope.clone()).unwrap());
		let second = workspace.capture_probe_bake(request()).unwrap();
		assert_ne!(first.worker_id(), second.worker_id());
		assert!(workspace
			.finish_probe_bake(first.worker_id(), Err("old outcome".into()))
			.is_err());
		assert!(workspace.cancel_probe_bake(scope).unwrap());
	}
}
