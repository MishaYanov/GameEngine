//! Bounded CPU scheduling for additive world regions.

use crate::{
	SceneData,
	animation::PreparedAnimationBindings,
	project::{ProjectData, WorldRegion},
	scene_catalog::SceneId,
	scene_prefetch::{PrefetchKey, ScenePrefetch},
};
use engine_core::editor::RegionStreamingState;
use std::{
	collections::{HashMap, HashSet},
	path::{Path, PathBuf},
	sync::Arc,
	time::{Duration, Instant},
};

mod animation_evidence;
mod budget;
pub use animation_evidence::RegionAnimationEvidence;
pub use budget::{
	RegionApplyError, RegionBudgetBlock, ResidencyBudget, ResidencyBudgetKind, ResidencyUsage,
};

const DETACH_RETRY_DELAY: Duration = Duration::from_secs(1);

pub enum RegionOperation {
	Attach {
		region: SceneId,
		document: Arc<SceneData>,
		animations: PreparedAnimationBindings,
		prefetch_elapsed: Duration,
	},
	Detach {
		region: SceneId,
	},
	Reclaim {
		region: SceneId,
	},
}

impl RegionOperation {
	pub fn region(&self) -> &SceneId {
		match self {
			Self::Attach { region, .. } | Self::Detach { region } | Self::Reclaim { region } => {
				region
			}
		}
	}

	pub fn is_attach(&self) -> bool {
		matches!(self, Self::Attach { .. })
	}

	pub fn prefetch_elapsed(&self) -> Option<Duration> {
		match self {
			Self::Attach {
				prefetch_elapsed, ..
			} => Some(*prefetch_elapsed),
			_ => None,
		}
	}
}

pub struct WorldStreamingView<'a> {
	pub project: &'a ProjectData,
	pub world: &'a SceneId,
	pub focus: [f32; 3],
	pub resident: &'a [SceneId],
	pub usage: ResidencyUsage,
}

struct BudgetFailure {
	block: RegionBudgetBlock,
	usage_after_rollback: ResidencyUsage,
}

struct PendingRegion {
	key: PrefetchKey,
	queued_at: Instant,
}

pub struct WorldStreaming {
	worker: ScenePrefetch,
	root: PathBuf,
	scope: Option<(String, u64)>,
	pending: Option<PendingRegion>,
	failed: HashSet<SceneId>,
	deferred_detaches: HashMap<SceneId, Instant>,
	arrival: Option<[f32; 3]>,
	budget_failure: Option<BudgetFailure>,
	budget_block: Option<RegionBudgetBlock>,
	baseline_budget: Option<ResidencyBudget>,
	recheck: bool,
	requested: HashSet<SceneId>,
}

impl WorldStreaming {
	pub fn new(root: &Path) -> Result<Self, String> {
		Ok(Self {
			worker: ScenePrefetch::new().map_err(|error| error.to_string())?,
			root: root.canonicalize().map_err(|error| error.to_string())?,
			scope: None,
			pending: None,
			failed: HashSet::new(),
			deferred_detaches: HashMap::new(),
			arrival: None,
			budget_failure: None,
			budget_block: None,
			baseline_budget: None,
			recheck: false,
			requested: HashSet::new(),
		})
	}

	pub fn suspend(&mut self) {
		self.worker.cancel();
		self.scope = None;
		self.pending = None;
		self.retry_failed();
		self.arrival = None;
		self.requested.clear();
	}

	pub fn enter_world(&mut self, run: &str, generation: u64) {
		if self.has_scope(run, generation) {
			return;
		}
		self.suspend();
		self.scope = Some((run.to_owned(), generation));
	}

	/// Both native hosts must wake for a changed request, even in an idle world.
	pub fn needs_poll(&self, state: RegionStreamingState<'_>) -> bool {
		self.waiting()
			|| !self.has_scope(state.run_id, state.scene_generation)
			|| self.requested_regions_changed(state.requested)
	}

	pub fn sync_requests(&mut self, state: RegionStreamingState<'_>) {
		self.enter_world(state.run_id, state.scene_generation);
		self.set_requested_regions(state.requested);
	}

	pub fn set_requested_regions(&mut self, requested: &HashSet<SceneId>) {
		if self.requested_regions_changed(requested) {
			self.requested.clone_from(requested);
			self.recheck = true;
		}
	}

	pub fn requested_regions_changed(&self, requested: &HashSet<SceneId>) -> bool {
		&self.requested != requested
	}

	/// Request the arrival region before moving the controlled actor.
	pub fn prepare_arrival(&mut self, destination: [f32; 3]) -> Result<(), String> {
		if !destination.into_iter().all(f32::is_finite) {
			return Err("World arrival must be finite".into());
		}
		self.arrival = Some(destination);
		Ok(())
	}

	pub fn cancel_arrival(&mut self) {
		self.arrival = None;
	}

	pub fn arrival_ready(
		&self,
		project: &ProjectData,
		world: &SceneId,
		resident: &[SceneId],
	) -> bool {
		let Some(destination) = self.arrival else {
			return false;
		};
		let mut covering = project
			.proximity_regions_for(world)
			.filter(|region| region.bounds.distance_to(destination) == 0.);
		covering.next().is_some_and(|first| {
			resident.contains(&first.scene)
				&& covering.all(|region| resident.contains(&region.scene))
		})
	}

	pub fn has_scope(&self, run: &str, generation: u64) -> bool {
		self.scope
			.as_ref()
			.is_some_and(|(active, epoch)| active == run && *epoch == generation)
	}

	pub fn waiting(&self) -> bool {
		self.pending.is_some() || !self.deferred_detaches.is_empty() || self.recheck
	}

	pub fn pending_region(&self) -> Option<&SceneId> {
		self.pending.as_ref().map(|pending| &pending.key.scene)
	}

	pub fn has_failed_loads(&self) -> bool {
		!self.failed.is_empty()
	}

	pub fn has_deferred_detaches(&self) -> bool {
		!self.deferred_detaches.is_empty()
	}

	pub fn retry_region(&mut self, region: &SceneId) -> bool {
		let budget_failure = self
			.budget_failure
			.as_ref()
			.is_some_and(|failure| &failure.block.scene_id == region);
		if budget_failure {
			self.budget_failure = None;
		}
		self.failed.remove(region)
			| self.deferred_detaches.remove(region).is_some()
			| budget_failure
	}

	pub fn retry_failed(&mut self) {
		self.failed.clear();
		self.deferred_detaches.clear();
		self.budget_failure = None;
		self.budget_block = None;
		self.baseline_budget = None;
		self.recheck = false;
	}

	pub fn reject(&mut self, region: SceneId) {
		self.failed.insert(region);
	}

	pub fn reject_budget(
		&mut self,
		scene_id: SceneId,
		budget: ResidencyBudget,
		usage_after_rollback: ResidencyUsage,
	) {
		let block = RegionBudgetBlock { scene_id, budget };
		self.budget_block = Some(block.clone());
		self.budget_failure = Some(BudgetFailure {
			block,
			usage_after_rollback,
		});
		self.recheck = true;
	}

	pub fn budget_block(&self) -> Option<&RegionBudgetBlock> {
		self.budget_block.as_ref()
	}

	/// Current retained resources already exceed an explicit streaming cap.
	/// The live world stays active and future additions still need to fit.
	pub fn baseline_budget(&self) -> Option<ResidencyBudget> {
		self.baseline_budget
	}

	/// Give other region work a chance after failing to retire a resident region.
	pub fn defer_detach(&mut self, region: SceneId) {
		self.deferred_detaches
			.insert(region, Instant::now() + DETACH_RETRY_DELAY);
	}

	/// Consult the live world's retirement rules for out-of-range regions before
	/// selecting a detach. A pinned region still counts toward the resident limit.
	pub fn poll(
		&mut self,
		project: &ProjectData,
		world: &SceneId,
		focus: [f32; 3],
		resident: &[SceneId],
		mut can_detach: impl FnMut(&SceneId) -> bool,
	) -> Result<Option<RegionOperation>, String> {
		self.poll_with_usage(
			WorldStreamingView {
				project,
				world,
				focus,
				resident,
				usage: ResidencyUsage::default(),
			},
			|region, _| can_detach(region),
		)
	}

	/// Use the same accounted admission pressure and retirement ordering in
	/// native Editor and Player. The callback validates live ownership again.
	pub fn poll_with_usage(
		&mut self,
		view: WorldStreamingView<'_>,
		mut can_retire: impl FnMut(&SceneId, bool) -> bool,
	) -> Result<Option<RegionOperation>, String> {
		let WorldStreamingView {
			project,
			world,
			focus,
			resident,
			mut usage,
		} = view;
		usage.resident_cells = resident.len();
		self.recheck = false;
		self.budget_block = None;
		let Some((_, generation)) = &self.scope else {
			return Ok(None);
		};
		let generation = *generation;
		let arrival = self.arrival;
		let requested = &self.requested;
		let wanted = |region: &WorldRegion| {
			if project.has_region_control(&region.scene) {
				requested.contains(&region.scene)
			} else {
				Self::distance(region, focus, arrival) <= region.release_distance
			}
		};
		let limits = project.residency_for(world);
		self.baseline_budget = usage.exceeds_memory(limits);
		if self.budget_failure.as_ref().is_some_and(|failure| {
			let previous = failure.usage_after_rollback;
			usage.resident_cells < previous.resident_cells
				|| usage.retained_cpu_bytes < previous.retained_cpu_bytes
				|| usage.live_gpu_bytes < previous.live_gpu_bytes
				|| !project
					.regions_for(world)
					.any(|region| region.scene == failure.block.scene_id && wanted(region))
		}) {
			self.budget_failure = None;
		}
		if !self.deferred_detaches.is_empty() {
			let now = Instant::now();
			self.deferred_detaches
				.retain(|region, retry_at| *retry_at > now && resident.contains(region));
		}
		self.failed.retain(|id| {
			project
				.regions_for(world)
				.any(|region| &region.scene == id && wanted(region))
		});
		let next = next_region(
			project,
			world,
			focus,
			arrival,
			resident,
			&self.failed,
			requested,
		);
		self.budget_block = next.and_then(|region| {
			self.budget_failure
				.as_ref()
				.filter(|failure| failure.block.scene_id == region.scene)
				.map(|failure| failure.block.clone())
				.or_else(|| {
					usage
						.blocking_next_cell(limits)
						.map(|budget| RegionBudgetBlock {
							scene_id: region.scene.clone(),
							budget,
						})
				})
		});
		let pressure = self.budget_block.is_some();
		if let Some(pending) = &self.pending {
			let keep = project
				.regions_for(world)
				.any(|region| region.scene == pending.key.scene && wanted(region));
			let urgent = next.is_some_and(|region| {
				region.scene != pending.key.scene
					&& Self::distance(region, focus, arrival) <= region.preload_distance * 0.25
			});
			if !keep || urgent || pressure {
				self.worker.cancel();
				self.pending = None;
			} else if let Some(result) = self.worker.take_confirmed(&pending.key) {
				let pending = self.pending.take().expect("matched pending region");
				let region = pending.key.scene;
				// A failed cell must not strand other requests from the same input.
				// The failed set prevents retrying it until explicitly cleared.
				self.recheck = true;
				return match result {
					Ok(ready) => Ok(Some(RegionOperation::Attach {
						region,
						document: Arc::new(ready.document.data),
						animations: ready.region_animations,
						prefetch_elapsed: pending.queued_at.elapsed(),
					})),
					Err(error) => {
						self.failed.insert(region.clone());
						Err(format!(
							"Cannot prepare world region {}: {error}",
							region.as_str()
						))
					}
				};
			}
		}
		if let Some((region, reclaim)) = project
			.regions_for(world)
			.filter_map(|region| {
				let distance = Self::distance(region, focus, arrival);
				let explicit = project.has_region_control(&region.scene);
				let reclaim = !explicit && distance <= region.release_distance;
				let retire = if explicit {
					!requested.contains(&region.scene)
				} else {
					!reclaim
						|| (pressure
							&& limits.is_configured()
							&& distance > region.preload_distance)
				};
				(resident.contains(&region.scene)
					&& retire && !self.deferred_detaches.contains_key(&region.scene)
					&& can_retire(&region.scene, reclaim))
				.then_some((region, reclaim))
			})
			.max_by(|(left, _), (right, _)| {
				Self::distance(left, focus, arrival)
					.total_cmp(&Self::distance(right, focus, arrival))
					.then_with(|| right.scene.as_str().cmp(left.scene.as_str()))
			}) {
			let region = region.scene.clone();
			// Each poll returns at most one operation. A single unload action
			// can retire several cells even when there is nothing left to load.
			self.recheck = true;
			return Ok(Some(if reclaim {
				RegionOperation::Reclaim { region }
			} else {
				RegionOperation::Detach { region }
			}));
		}
		if self.pending.is_none()
			&& !pressure
			&& let Some(region) = next
		{
			let key = PrefetchKey {
				asset_root: self.root.clone(),
				scene: region.scene.clone(),
				source_generation: generation,
			};
			let path = project.scene_path(&region.scene).inspect_err(|_| {
				self.reject(region.scene.clone());
				self.recheck = true;
			})?;
			let queued_at = Instant::now();
			if self.worker.confirm_region(key.clone(), PathBuf::from(path)) {
				self.pending = Some(PendingRegion { key, queued_at });
			}
		}
		Ok(None)
	}

	/// Hold movement near an unavailable seam by one testable margin. The world
	/// author can use a gate at routes whose fastest movement needs a larger hold.
	pub fn entry_blocked(
		&self,
		project: &ProjectData,
		world: &SceneId,
		focus: [f32; 3],
		resident: &[SceneId],
	) -> bool {
		self.blocking_region(project, world, focus, resident)
			.is_some()
	}

	pub fn blocking_region<'a>(
		&self,
		project: &'a ProjectData,
		world: &SceneId,
		focus: [f32; 3],
		resident: &[SceneId],
	) -> Option<&'a SceneId> {
		project
			.proximity_regions_for(world)
			.find(|region| {
				!resident.contains(&region.scene)
					&& region.bounds.distance_to(focus) <= (region.preload_distance * 0.25).min(1.0)
			})
			.map(|region| &region.scene)
	}

	fn distance(region: &WorldRegion, focus: [f32; 3], arrival: Option<[f32; 3]>) -> f32 {
		let distance = region.bounds.distance_to(focus);
		arrival.map_or(distance, |arrival| {
			distance.min(region.bounds.distance_to(arrival))
		})
	}
}

fn next_region<'a>(
	project: &'a ProjectData,
	world: &SceneId,
	focus: [f32; 3],
	arrival: Option<[f32; 3]>,
	resident: &[SceneId],
	failed: &HashSet<SceneId>,
	requested: &HashSet<SceneId>,
) -> Option<&'a WorldRegion> {
	project
		.regions_for(world)
		.filter(|region| !resident.contains(&region.scene) && !failed.contains(&region.scene))
		.filter_map(|region| {
			if project.has_region_control(&region.scene) {
				return requested
					.contains(&region.scene)
					.then_some((false, 0.0, region));
			}
			let near = region.bounds.distance_to(focus);
			let landing = arrival.map_or(f32::INFINITY, |position| {
				region.bounds.distance_to(position)
			});
			let distance = near.min(landing);
			(distance <= region.preload_distance).then_some((landing == 0., distance, region))
		})
		.min_by(|(landing_a, distance_a, a), (landing_b, distance_b, b)| {
			landing_b
				.cmp(landing_a)
				.then(distance_a.total_cmp(distance_b))
				.then_with(|| a.scene.as_str().cmp(b.scene.as_str()))
		})
		.map(|(_, _, region)| region)
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::project::RegionBounds;

	#[test]
	fn retry_is_limited_to_one_cell_and_the_current_world_scope() {
		let mut stream = WorldStreaming::new(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
		let first = SceneId::new("first").unwrap();
		let second = SceneId::new("second").unwrap();

		stream.enter_world("run-one", 1);
		stream.reject(first.clone());
		stream.reject(second.clone());
		assert!(stream.retry_region(&first));
		assert!(!stream.retry_region(&first));
		assert!(stream.retry_region(&second));

		stream.defer_detach(first.clone());
		assert!(stream.retry_region(&first));
		stream.reject(first.clone());
		stream.enter_world("run-two", 2);
		assert!(!stream.retry_region(&first));
	}

	#[test]
	fn chooses_nearest_region_and_explicit_arrival_takes_priority() {
		let document = SceneData::from_json(include_str!(
			"../../../apps/game/assets/scenes/camera-room.json"
		))
		.unwrap();
		let world = SceneId::new("world").unwrap();
		let mut project =
			ProjectData::for_scene_with_id("World", world.clone(), "world.json", &document)
				.unwrap();
		for (id, x) in [("near", 10.), ("far", 50.)] {
			project.world_regions.push(WorldRegion {
				world: world.clone(),
				scene: SceneId::new(id).unwrap(),
				bounds: RegionBounds {
					min: [x, -2., -2.],
					max: [x + 10., 2., 2.],
				},
				preload_distance: 12.,
				release_distance: 18.,
			});
		}
		let failed = HashSet::new();
		assert_eq!(
			next_region(
				&project,
				&world,
				[1., 0., 0.],
				None,
				&[],
				&failed,
				&HashSet::new()
			)
			.unwrap()
			.scene
			.as_str(),
			"near"
		);
		assert_eq!(
			next_region(
				&project,
				&world,
				[1., 0., 0.],
				Some([55., 0., 0.]),
				&[],
				&failed,
				&HashSet::new(),
			)
			.unwrap()
			.scene
			.as_str(),
			"far"
		);
	}
}

#[cfg(test)]
#[path = "../tests/unit/world_streaming_stress.rs"]
mod stress_tests;
