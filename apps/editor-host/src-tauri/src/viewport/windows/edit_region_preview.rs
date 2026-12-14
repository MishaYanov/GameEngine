//! Reference geometry for the working Scene viewport.

use super::{GpuState, Worker};
use bridge::viewport::{NeighborPreviewStateDto, ViewportView};
use renderer::{EditorLine, EditorVisuals};
use runtime::{
	SceneData,
	project::RegionBounds,
	scene::Scene,
	scene_catalog::SceneId,
	scene_io,
	scene_prefetch::{PrefetchKey, ScenePrefetch},
};
use std::{path::PathBuf, sync::Arc};

const MAX_NEIGHBORS: usize = 4;
const MAX_PREVIEW_PARTS: usize = 8192;
const EDGE_TOLERANCE_METRES: f32 = 0.01;

#[derive(Clone)]
enum PreviewSource {
	Saved(PathBuf),
	Draft(Arc<SceneData>),
}

impl PartialEq for PreviewSource {
	fn eq(&self, other: &Self) -> bool {
		match (self, other) {
			(Self::Saved(left), Self::Saved(right)) => left == right,
			(Self::Draft(left), Self::Draft(right)) => Arc::ptr_eq(left, right),
			_ => false,
		}
	}
}

#[derive(Clone, PartialEq)]
struct Neighbor {
	id: SceneId,
	source: PreviewSource,
	bounds: Option<RegionBounds>,
}

impl Neighbor {
	fn additive(&self) -> bool {
		matches!(self.source, PreviewSource::Draft(_))
	}
}

#[derive(PartialEq)]
struct PreviewScope {
	generation: u64,
	asset_generation: u64,
	scene: SceneId,
	active_bounds: Option<RegionBounds>,
	regions: Vec<Neighbor>,
}

pub(super) struct EditRegionPreview {
	scope: PreviewScope,
	worker: ScenePrefetch,
	next: usize,
	pending: Option<PrefetchKey>,
	scenes: Vec<(SceneId, Scene)>,
	parts: usize,
	errors: Vec<(SceneId, String)>,
}

impl EditRegionPreview {
	fn new(scope: PreviewScope) -> Result<Self, String> {
		Ok(Self {
			scope,
			worker: ScenePrefetch::new().map_err(|error| error.to_string())?,
			next: 0,
			pending: None,
			scenes: Vec::new(),
			parts: 0,
			errors: Vec::new(),
		})
	}

	fn poll(&mut self, gpu: &mut GpuState) -> bool {
		if let Some(key) = self.pending.clone() {
			let Some(result) = self.worker.take_confirmed(&key) else {
				return true;
			};
			let result =
				result.and_then(|loaded| self.install(gpu, &key.scene, &loaded.document.data));
			if let Err(error) = result {
				self.errors.push((key.scene, error));
				gpu.assets.prune_unused();
			}
			self.pending = None;
		}
		if let Some(region) = self.scope.regions.get(self.next).cloned() {
			self.next += 1;
			match region.source {
				PreviewSource::Saved(path) => {
					let key = PrefetchKey {
						asset_root: gpu.asset_root.clone(),
						scene: region.id.clone(),
						source_generation: self.scope.generation,
					};
					if self.worker.confirm(key.clone(), path) {
						self.pending = Some(key);
					} else {
						self.errors
							.push((region.id, "Could not queue the preview".into()));
					}
				}
				PreviewSource::Draft(data) => {
					if let Err(error) = self.install(gpu, &region.id, &data) {
						self.errors.push((region.id, error));
						gpu.assets.prune_unused();
					}
				}
			}
		}
		self.pending.is_some() || self.next < self.scope.regions.len()
	}

	fn install(
		&mut self,
		gpu: &mut GpuState,
		id: &SceneId,
		data: &SceneData,
	) -> Result<(), String> {
		let (scene, _) = scene_io::instantiate(data, &mut gpu.assets, &gpu.renderer)?;
		let count = scene.try_render_objects()?.len();
		if self.parts.saturating_add(count) > MAX_PREVIEW_PARTS {
			return Err(format!(
				"Scene previews support up to {MAX_PREVIEW_PARTS} mesh parts"
			));
		}
		self.parts += count;
		self.scenes.push((id.clone(), scene));
		Ok(())
	}

	fn status(
		&self,
		enabled: bool,
		includes: impl Fn(&Neighbor) -> bool,
	) -> NeighborPreviewStateDto {
		let selected = |id: &SceneId| {
			self.scope
				.regions
				.iter()
				.any(|region| &region.id == id && includes(region))
		};
		let loading = self
			.pending
			.iter()
			.map(|key| &key.scene)
			.chain(
				self.scope.regions[self.next..]
					.iter()
					.map(|region| &region.id),
			)
			.filter(|id| selected(id))
			.map(|id| id.as_str().to_owned())
			.collect();
		NeighborPreviewStateDto {
			enabled,
			loading,
			loaded: self
				.scenes
				.iter()
				.filter(|(id, _)| selected(id))
				.map(|(id, _)| id.as_str().to_owned())
				.collect(),
			error: self
				.errors
				.iter()
				.find(|(id, _)| selected(id))
				.map(|(id, error)| format!("{}: {error}", id.as_str())),
		}
	}

	pub(super) fn matches(&self, generation: u64, scene_id: Option<&SceneId>) -> bool {
		self.scope.generation == generation && scene_id == Some(&self.scope.scene)
	}

	pub(super) fn scenes(&self) -> impl Iterator<Item = &Scene> {
		self.scenes.iter().map(|(_, scene)| scene)
	}

	pub(super) fn append_boundaries(&self, visuals: &mut EditorVisuals, y: f32) {
		for bounds in self
			.scope
			.active_bounds
			.into_iter()
			.chain(self.scope.regions.iter().filter_map(|region| region.bounds))
		{
			let [left, bottom, north] = bounds.min;
			let [right, top, south] = bounds.max;
			let height = y.clamp(bottom, top);
			let corners = [
				[left, height, north],
				[right, height, north],
				[right, height, south],
				[left, height, south],
			];
			if visuals.lines.len() + 4 > renderer::MAX_EDITOR_LINES {
				break;
			}
			for index in 0..4 {
				visuals.lines.push(EditorLine {
					start: corners[index],
					end: corners[(index + 1) % 4],
					color: [0.28, 0.83, 0.72, 0.80],
					width: 1.5,
					depth_test: false,
				});
			}
		}
	}
}

impl Worker {
	/// Poll saved world neighbors and retained, explicitly shown scene documents.
	pub(super) fn poll_edit_region_preview(&mut self) -> bool {
		let enabled = self.interaction.neighbor_preview_enabled();
		let scope = (self.active() && self.interaction.settings.view == ViewportView::Scene)
			.then(|| self.edit_region_preview_scope(enabled))
			.flatten();
		let mut status = NeighborPreviewStateDto {
			enabled,
			..Default::default()
		};
		let additive_enabled = scope
			.as_ref()
			.is_some_and(|scope| scope.regions.iter().any(Neighbor::additive));
		let mut additive = NeighborPreviewStateDto {
			enabled: additive_enabled,
			..Default::default()
		};
		let Some(gpu) = self.gpu.as_mut() else {
			self.interaction.update_neighbor_preview(status);
			self.interaction.update_additive_preview(additive);
			return false;
		};
		let mut preview = gpu.edit_regions.take();
		if preview.as_ref().map(|preview| &preview.scope) != scope.as_ref() {
			if preview
				.as_ref()
				.is_some_and(|preview| !preview.scenes.is_empty())
			{
				if let Err(error) = gpu.renderer.wait_idle() {
					gpu.edit_regions = preview;
					status.error = enabled.then(|| error.clone());
					additive.error = additive_enabled.then_some(error);
					self.interaction.update_neighbor_preview(status);
					self.interaction.update_additive_preview(additive);
					return false;
				}
			}
			drop(preview.take());
			gpu.assets.prune_unused();
			self.dirty = true;
			if let Some(scope) = scope {
				match EditRegionPreview::new(scope) {
					Ok(next) => preview = Some(next),
					Err(error) => {
						status.error = enabled.then(|| error.clone());
						additive.error = additive_enabled.then_some(error);
					}
				}
			}
		}
		let loading = preview.as_mut().is_some_and(|preview| {
			let active = preview.poll(gpu);
			status = preview.status(enabled, |region| region.bounds.is_some());
			additive = preview.status(additive_enabled, Neighbor::additive);
			active
		});
		gpu.edit_regions = preview;
		self.dirty |= self.interaction.update_neighbor_preview(status);
		self.dirty |= self.interaction.update_additive_preview(additive);
		loading
	}

	fn edit_region_preview_scope(&self, neighbors_enabled: bool) -> Option<PreviewScope> {
		let gpu = self.gpu.as_ref()?;
		let guard = self.shared.lock().ok()?;
		let workspace = guard.as_ref()?;
		let session = workspace.backend.session();
		if workspace.generation != gpu.generation
			|| workspace.asset_root != gpu.asset_root
			|| session.is_playing()
			|| workspace.prop_preview_active()
		{
			return None;
		}
		let scene = session.active_scene_id();
		let project = session.project();
		let active = neighbors_enabled
			.then(|| {
				project
					.world_regions
					.iter()
					.find(|region| &region.scene == scene)
			})
			.flatten();
		let mut regions: Vec<_> = workspace
			.additive_scene_documents()
			.into_iter()
			.map(|(id, data)| Neighbor {
				id,
				source: PreviewSource::Draft(data),
				bounds: None,
			})
			.collect();
		if let Some(active) = active {
			let mut neighbors: Vec<_> = project
				.regions_for(&active.world)
				.filter(|neighbor| {
					&neighbor.scene != scene && touches_edge(active.bounds, neighbor.bounds)
				})
				.collect();
			neighbors.sort_by(|first, second| first.scene.as_str().cmp(second.scene.as_str()));
			for neighbor in neighbors.into_iter().take(MAX_NEIGHBORS) {
				if let Some(reference) = regions
					.iter_mut()
					.find(|region| region.id == neighbor.scene)
				{
					reference.bounds = Some(neighbor.bounds);
				} else if let Ok(path) = project.scene_path(&neighbor.scene) {
					regions.push(Neighbor {
						id: neighbor.scene.clone(),
						source: PreviewSource::Saved(path.into()),
						bounds: Some(neighbor.bounds),
					});
				}
			}
		}
		if active.is_none() && regions.is_empty() {
			return None;
		}
		Some(PreviewScope {
			generation: workspace.generation,
			asset_generation: workspace.scene_warming.context().asset_generation,
			scene: scene.clone(),
			active_bounds: active.map(|region| region.bounds),
			regions,
		})
	}
}

fn touches_edge(a: RegionBounds, b: RegionBounds) -> bool {
	let shared = |axis: usize| {
		(a.max[axis] - b.min[axis]).abs() <= EDGE_TOLERANCE_METRES
			|| (b.max[axis] - a.min[axis]).abs() <= EDGE_TOLERANCE_METRES
	};
	let overlap = |axis: usize| a.max[axis].min(b.max[axis]) - a.min[axis].max(b.min[axis]);
	overlap(1) > 0.0
		&& ((shared(0) && overlap(2) > EDGE_TOLERANCE_METRES)
			|| (shared(2) && overlap(0) > EDGE_TOLERANCE_METRES))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn adjacent_cells_share_a_horizontal_edge_with_height_overlap() {
		let active = RegionBounds {
			min: [0.0, -8.0, 0.0],
			max: [500.0, 40.0, 500.0],
		};
		let neighbor = |x, y, z| RegionBounds {
			min: [x, y, z],
			max: [x + 500.0, y + 48.0, z + 500.0],
		};
		assert!(touches_edge(active, neighbor(0.0, -8.0, 500.0)));
		assert!(touches_edge(active, neighbor(500.0, -8.0, 250.0)));
		assert!(!touches_edge(active, neighbor(500.0, -8.0, 500.0)));
		assert!(!touches_edge(active, neighbor(500.0, 41.0, 0.0)));
		assert!(!touches_edge(active, neighbor(502.0, -8.0, 0.0)));
	}
}
