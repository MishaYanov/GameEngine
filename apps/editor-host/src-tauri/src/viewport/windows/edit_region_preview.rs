//! Read-only geometry for the cells sharing a boundary with the edited cell.

use super::{GpuState, Worker};
use bridge::viewport::{NeighborPreviewStateDto, ViewportView};
use renderer::{EditorLine, EditorVisuals};
use runtime::{
	project::RegionBounds,
	scene::Scene,
	scene_catalog::SceneId,
	scene_io,
	scene_prefetch::{PrefetchKey, ScenePrefetch},
};
use std::path::PathBuf;

const MAX_NEIGHBORS: usize = 4;
const MAX_PREVIEW_PARTS: usize = 8192;
const EDGE_TOLERANCE_METRES: f32 = 0.01;

#[derive(Clone, PartialEq)]
struct Neighbor {
	id: SceneId,
	path: PathBuf,
	bounds: RegionBounds,
}

#[derive(PartialEq)]
struct PreviewScope {
	generation: u64,
	asset_generation: u64,
	scene: SceneId,
	active_bounds: RegionBounds,
	regions: Vec<Neighbor>,
}

pub(super) struct EditRegionPreview {
	scope: PreviewScope,
	worker: ScenePrefetch,
	next: usize,
	pending: Option<PrefetchKey>,
	scenes: Vec<(SceneId, Scene)>,
	parts: usize,
	error: Option<String>,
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
			error: None,
		})
	}

	fn poll(&mut self, gpu: &mut GpuState) -> bool {
		if let Some(key) = self.pending.as_ref() {
			let Some(result) = self.worker.take_confirmed(key) else {
				return true;
			};
			let result = result.and_then(|loaded| {
				let (scene, _) =
					scene_io::instantiate(&loaded.document.data, &mut gpu.assets, &gpu.renderer)?;
				let count = scene.try_render_objects()?.len();
				if self.parts.saturating_add(count) > MAX_PREVIEW_PARTS {
					return Err(format!(
						"Neighbor previews support up to {MAX_PREVIEW_PARTS} mesh parts"
					));
				}
				self.parts += count;
				self.scenes.push((key.scene.clone(), scene));
				Ok(())
			});
			if let Err(error) = result {
				self.error = Some(format!("{}: {error}", key.scene.as_str()));
				gpu.assets.prune_unused();
			}
			self.pending = None;
		}
		if let Some(region) = self.scope.regions.get(self.next) {
			let key = PrefetchKey {
				asset_root: gpu.asset_root.clone(),
				scene: region.id.clone(),
				source_generation: self.scope.generation,
			};
			self.next += 1;
			if self.worker.confirm(key.clone(), region.path.clone()) {
				self.pending = Some(key);
			} else {
				self.error = Some(format!("Could not queue neighbor {}", region.id.as_str()));
			}
		}
		self.pending.is_some() || self.next < self.scope.regions.len()
	}

	fn status(&self) -> NeighborPreviewStateDto {
		let loading = self
			.pending
			.iter()
			.map(|key| key.scene.as_str().to_owned())
			.chain(
				self.scope.regions[self.next..]
					.iter()
					.map(|region| region.id.as_str().to_owned()),
			)
			.collect();
		NeighborPreviewStateDto {
			enabled: true,
			loading,
			loaded: self
				.scenes
				.iter()
				.map(|(id, _)| id.as_str().to_owned())
				.collect(),
			error: self.error.clone(),
		}
	}

	pub(super) fn matches(&self, generation: u64, scene_id: Option<&SceneId>) -> bool {
		self.scope.generation == generation && scene_id == Some(&self.scope.scene)
	}

	pub(super) fn scenes(&self) -> impl Iterator<Item=&Scene> {
		self.scenes.iter().map(|(_, scene)| scene)
	}

	pub(super) fn append_boundaries(&self, visuals: &mut EditorVisuals, y: f32) {
		for bounds in std::iter::once(self.scope.active_bounds)
			.chain(self.scope.regions.iter().map(|region| region.bounds))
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
	/// Poll the saved neighboring cells independently of the authored scene and Play.
	pub(super) fn poll_edit_region_preview(&mut self) -> bool {
		let enabled = self.interaction.neighbor_preview_enabled();
		let scope =
			(enabled && self.active() && self.interaction.settings.view == ViewportView::Scene)
				.then(|| self.edit_region_preview_scope())
				.flatten();
		let mut status = NeighborPreviewStateDto {
			enabled,
			..Default::default()
		};
		let Some(gpu) = self.gpu.as_mut() else {
			self.interaction.update_neighbor_preview(status);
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
					status.error = Some(error);
					self.interaction.update_neighbor_preview(status);
					return false;
				}
			}
			drop(preview.take());
			gpu.assets.prune_unused();
			self.dirty = true;
			if let Some(scope) = scope {
				match EditRegionPreview::new(scope) {
					Ok(next) => preview = Some(next),
					Err(error) => status.error = Some(error),
				}
			}
		}
		let loading = preview.as_mut().is_some_and(|preview| {
			let active = preview.poll(gpu);
			status = preview.status();
			active
		});
		gpu.edit_regions = preview;
		self.dirty |= self.interaction.update_neighbor_preview(status);
		loading
	}

	fn edit_region_preview_scope(&self) -> Option<PreviewScope> {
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
		let active = project
			.world_regions
			.iter()
			.find(|region| &region.scene == scene)?;
		let mut regions = project
			.regions_for(&active.world)
			.filter(|neighbor| {
				&neighbor.scene != scene && touches_edge(active.bounds, neighbor.bounds)
			})
			.filter_map(|region| {
				Some(Neighbor {
					id: region.scene.clone(),
					path: PathBuf::from(project.scene_path(&region.scene).ok()?),
					bounds: region.bounds,
				})
			})
			.collect::<Vec<_>>();
		regions.sort_by(|a, b| a.id.as_str().cmp(b.id.as_str()));
		regions.truncate(MAX_NEIGHBORS);
		Some(PreviewScope {
			generation: workspace.generation,
			asset_generation: workspace.scene_warming.context().asset_generation,
			scene: scene.clone(),
			active_bounds: active.bounds,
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
