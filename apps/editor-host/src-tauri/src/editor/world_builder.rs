//! Jobs own detached scenes. Only the desktop apply command can publish a review.
#[path = "world_builder/library.rs"]
pub(crate) mod library;
#[path = "world_builder/mcp.rs"]
pub(crate) mod mcp;
#[path = "world_builder/objects.rs"]
mod objects;
#[path = "world_builder/plan.rs"]
mod plan;
pub(in crate::editor) use generator::crossroads;
#[path = "world_builder/review.rs"]
mod review;
#[path = "world_builder/starter.rs"]
mod starter;
#[cfg(test)]
#[path = "world_builder/streaming_tests.rs"]
mod streaming_tests;
#[cfg(test)]
#[path = "world_builder/tests.rs"]
mod tests;

use super::{
	game_builder::{store, string, BuilderRequest},
	EditorWorkspace,
};
use runtime::{
	asset_catalog::AssetId,
	assets::project_assets::WorldAssets,
	editor::world_builder::{self as generator, WorldRecipe},
	project::WorldRegion,
	scene_catalog::SceneId,
	EntityKey, SceneData,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
	collections::{BTreeMap, HashMap, HashSet},
	path::{Path, PathBuf},
	sync::{
		atomic::{AtomicBool, Ordering},
		Arc, Mutex,
	},
};

const REVISIONS: &str = "world-revisions";
const MAX_RECIPE: usize = 2 * 1024 * 1024;
type Documents = Vec<(SceneId, Arc<SceneData>)>;
type Output = Arc<Mutex<Option<Result<Prepared, String>>>>;
type Lane = Mutex<Option<Job>>;

#[derive(Default)]
pub(crate) struct Jobs {
	editor: Lane,
	agent: Lane,
	workers: Arc<std::sync::atomic::AtomicUsize>,
}
struct Job {
	id: String,
	scope: Scope,
	cancelled: Arc<AtomicBool>,
	output: Output,
}
impl Drop for Job {
	fn drop(&mut self) {
		self.cancelled.store(true, Ordering::Release);
	}
}

#[derive(Serialize, PartialEq)]
struct Scope {
	generation: u64,
	revision: u64,
	asset_generation: u64,
	scene: SceneId,
	saved: Option<String>,
	design: Vec<(String, String)>,
	layouts: BTreeMap<String, String>,
}
struct Snapshot {
	root: PathBuf,
	recipe: WorldRecipe,
	regions: Vec<WorldRegion>,
	documents: Documents,
	scope_digest: String,
}
struct Prepared {
	result: Value,
	assets: WorldAssets,
	changes: Vec<(SceneId, SceneData)>,
	manifest: String,
	recipe: WorldRecipe,
	view: Vec<runtime::scene_data::EntityData>,
}
fn digest(value: &impl Serialize) -> Result<String, String> {
	serde_json::to_string(value)
		.map(|s| store::hash(&s))
		.map_err(|e| e.to_string())
}

impl EditorWorkspace {
	fn world_scope(&self, recipe: &WorldRecipe) -> Result<Scope, String> {
		let session = self.backend.session();
		self.check_builder(self.generation, session.revision())?;
		let mut design = self
			.shared_design_ids()?
			.into_iter()
			.map(|id| self.shared_design_hash(&id).map(|h| (id, h)))
			.collect::<Result<Vec<_>, _>>()?;
		design.sort();
		let layouts = library::layout_hashes(&self.asset_root, recipe)?;
		Ok(Scope {
			generation: self.generation,
			revision: session.revision(),
			asset_generation: self.scene_warming.asset_generation(),
			scene: session.active_scene_id().clone(),
			saved: self.world_recipe_hash(&recipe.id)?,
			design,
			layouts,
		})
	}
	fn start_generation(&self, recipe: WorldRecipe, lane: &Lane) -> Result<Value, String> {
		if recipe.buckets.len() > 64
			|| recipe.layers.len() > 64
			|| recipe.drawings.len() > 2048
			|| recipe.pins.len() > 8192
		{
			return Err("Split this world into smaller recipes".into());
		}
		if serde_json::to_vec(&recipe)
			.map_err(|e| e.to_string())?
			.len() > MAX_RECIPE
		{
			return Err("World recipe exceeds 2 MiB".into());
		}
		let scope = self.world_scope(&recipe)?;
		let session = self.backend.session();
		if session
			.project()
			.world_regions
			.iter()
			.any(|r| r.scene == scope.scene)
		{
			return Err("Open this cell’s persistent world to use World Builder".into());
		}
		let regions: Vec<_> = session
			.project()
			.regions_for(&scope.scene)
			.cloned()
			.collect();
		let mut total = 0;
		let documents = std::iter::once(&scope.scene)
			.chain(regions.iter().map(|r| &r.scene))
			.map(|id| {
				let scene = session.scene_document(id)?;
				total += scene.entities.len();
				if total > 180_000 {
					return Err("World preview exceeds 180,000 source entities".to_owned());
				}
				Ok((id.clone(), scene))
			})
			.collect::<Result<Vec<_>, String>>()?;
		let snapshot = Snapshot {
			root: self.asset_root.clone(),
			scope_digest: digest(&(&scope, &recipe))?,
			recipe,
			regions,
			documents,
		};
		let cancelled = Arc::new(AtomicBool::new(false));
		let output = Arc::new(Mutex::new(None));
		let id = AssetId::generate().as_str().to_owned();
		let mut slot = lane.lock().map_err(|_| "World job unavailable")?;
		let job = Job {
			id: id.clone(),
			scope,
			cancelled: cancelled.clone(),
			output: output.clone(),
		};
		// At most one generation per lane plus one cancelling worker. Do not queue unbounded work.
		let workers = self.world_jobs.workers.clone();
		workers
			.fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
				(n < 4).then_some(n + 1)
			})
			.map_err(|_| "Previous previews are still cancelling. Try again shortly.")?;
		let thread = std::thread::Builder::new()
			.name("world-preview".into())
			.stack_size(8 * 1024 * 1024)
			.spawn(move || {
				let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
					plan::prepare(snapshot, &cancelled)
				}))
				.unwrap_or_else(|_| Err("World preview worker failed".into()));
				workers.fetch_sub(1, Ordering::Release);
				if !cancelled.load(Ordering::Acquire) {
					if let Ok(mut ready) = output.lock() {
						*ready = Some(result);
					}
				}
			});
		if let Err(error) = thread {
			self.world_jobs.workers.fetch_sub(1, Ordering::Release);
			return Err(error.to_string());
		}
		*slot = Some(job);
		Ok(json!({"job_id":id,"state":"pending"}))
	}

	fn poll_generation(&self, id: &str, lane: &Lane) -> Result<Value, String> {
		let locked = lane.lock().map_err(|_| "World job unavailable")?;
		let job = locked
			.as_ref()
			.filter(|j| j.id == id)
			.ok_or("World preview expired")?;
		self.check_builder(job.scope.generation, job.scope.revision)?;
		let result = job.output.lock().map_err(|_| "World preview unavailable")?;
		match result.as_ref() {
			None => Ok(json!({"state":"pending","job_id":id})),
			Some(Err(error)) => Ok(json!({"state":"failed","error":error,"job_id":id})),
			Some(Ok(ready)) => {
				if self.world_scope(&ready.recipe)? != job.scope {
					return Err("World inputs changed. Preview again.".into());
				}
				let mut value = ready.result.clone();
				value["job_id"] = json!(id);
				Ok(value)
			}
		}
	}
	pub(crate) fn start_agent_world_preview(&self, recipe: WorldRecipe) -> Result<Value, String> {
		self.start_generation(recipe, &self.world_jobs.agent)
	}
	pub(crate) fn poll_agent_world_preview(&self, id: &str) -> Result<Value, String> {
		self.poll_generation(id, &self.world_jobs.agent)
	}
	fn checked_job(&self, id: &str) -> Result<Output, String> {
		self.poll_generation(id, &self.world_jobs.editor)?;
		self.world_jobs
			.editor
			.lock()
			.map_err(|_| "World jobs unavailable")?
			.as_ref()
			.filter(|j| j.id == id)
			.map(|j| j.output.clone())
			.ok_or_else(|| "Preview the world first".into())
	}

	fn apply_generated_world(&mut self, data: &Value) -> Result<Value, String> {
		let output = self.checked_job(string(data, "job_id")?)?;
		let mut result = output.lock().map_err(|_| "World job unavailable")?;
		let prepared = result
			.as_ref()
			.ok_or("Wait for the world preview")?
			.as_ref()
			.map_err(Clone::clone)?;
		let hash = string(data, "preview_hash")?;
		if prepared.result["preview_hash"] != hash
			|| !prepared.result["blocked"]
				.as_array()
				.is_some_and(Vec::is_empty)
		{
			return Err("Resolve conflicts and review the current world before applying".into());
		}
		let proposal = data["proposal_id"].as_str();
		prepared.assets.check()?;
		if let Some(id) = proposal {
			self.check_world_proposal(id, &prepared.recipe, hash)?;
		}
		let Prepared {
			assets,
			changes,
			manifest,
			..
		} = result.take().expect("ready").expect("checked");
		let revision = self.backend.session().revision();
		let root = self.asset_root.clone();
		self.close_world_view();
		self.backend
			.publish_world_builder(revision, changes, move || {
				let id = store::hash(&manifest);
				if store::read(&root, REVISIONS, &id).as_deref() != Ok(&manifest[..]) {
					store::write(&root, REVISIONS, &id, &manifest, None)?;
				}
				assets.publish()
			})
			.map_err(|e| e.to_string())?;
		if let Some(id) = proposal {
			self.consume_world_proposal(id);
		}
		self.world_jobs = Jobs::default();
		self.scene_warming.invalidate_assets();
		self.cache_bounds();
		serde_json::to_value(self.backend.snapshot().map_err(|e| e.to_string())?)
			.map_err(|e| e.to_string())
	}
	pub(crate) fn world_builder(&mut self, request: BuilderRequest) -> Result<Value, String> {
		self.check_builder(request.expected_generation, request.expected_revision)?;
		let data = request.data;
		match request.action.as_str() {
			"status" => {
				let mut status = self.world_builder_status()?;
				let session = self.backend.session();
				status["scene"] = json!(session.active_scene_id());
				status["forest"] = json!(generator::forest());
				status["village"] = json!(generator::village());
				status["crossroads"] = json!(crossroads());
				status["current"] = json!(plan::load_record(
					&self.asset_root,
					&session.authored_document()
				)?
				.map(|r| r.recipe));
				Ok(status)
			}
			"preview" => self.start_generation(
				serde_json::from_value(data["recipe"].clone()).map_err(|e| e.to_string())?,
				&self.world_jobs.editor,
			),
			"poll" => self.poll_generation(string(&data, "job_id")?, &self.world_jobs.editor),
			"apply" => self.apply_generated_world(&data),
			"view" => {
				let output = self.checked_job(string(&data, "job_id")?)?;
				let result = output.lock().map_err(|_| "World job unavailable")?;
				let p = result
					.as_ref()
					.ok_or("Wait for the preview")?
					.as_ref()
					.map_err(Clone::clone)?;
				self.show_world_view(p)?;
				Ok(json!({}))
			}
			"cancel" => {
				let mut slot = self
					.world_jobs
					.editor
					.lock()
					.map_err(|_| "World job unavailable")?;
				if slot.as_ref().is_some_and(|j| data["job_id"] == j.id) {
					slot.take();
					drop(slot);
					self.close_world_view();
				}
				Ok(json!({}))
			}
			"close_view" => {
				self.close_world_view();
				Ok(json!({}))
			}
			other => self.world_library_action(other, data),
		}
	}
}
