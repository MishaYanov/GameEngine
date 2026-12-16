//! Renderer-independent scheduling of validated camera-occlusion geometry.

use std::time::Instant;

use engine_core::{
	Bounds3, EntityKey,
	visibility::{
		Frustum, VisibilitySettings,
		occlusion::{OccluderFacing, OcclusionGrid, OcclusionStats},
	},
};
use glam::{Mat3, Mat4};

use super::{Scene, mesh_lod::MeshLodSelection};
use crate::scene::SceneEntry;

mod index;
use index::{MAX_INDEX_ENTRIES, StaticBoundsIndex};

const GRID_SIZE: [u32; 2] = [64, 36];

pub(super) struct CameraOcclusion {
	grid: OcclusionGrid,
	index: StaticBoundsIndex,
	index_revision: Option<u64>,
	contributors: Vec<usize>,
	index_skipped: usize,
	build_us: u64,
}

pub(super) struct OcclusionInputs<'a> {
	pub camera: Mat4,
	pub physical: [u32; 2],
	pub revision: u64,
	pub settings: &'a VisibilitySettings,
	pub visible: &'a Frustum,
	pub hidden: &'a std::collections::HashSet<&'a EntityKey>,
}

impl CameraOcclusion {
	pub(super) fn new() -> Self {
		Self {
			grid: OcclusionGrid::new(GRID_SIZE[0], GRID_SIZE[1])
				.expect("bounded camera occlusion grid"),
			index: StaticBoundsIndex::default(),
			index_revision: None,
			contributors: Vec::new(),
			index_skipped: 0,
			build_us: 0,
		}
	}

	pub(super) fn build(
		&mut self,
		scene: &Scene,
		matrices: &[Mat4],
		input: OcclusionInputs<'_>,
		mut lod: Option<&mut MeshLodSelection>,
	) {
		let started = Instant::now();
		self.contributors.clear();
		self.index_skipped = 0;
		self.build_us = 0;
		if !self.grid.begin_frame(input.camera, input.physical) {
			return;
		}
		if self.index_revision != Some(input.revision) {
			let bounds = scene
				.entries
				.iter()
				.zip(matrices)
				.take(MAX_INDEX_ENTRIES)
				.enumerate()
				.filter_map(|(index, (entry, matrix))| {
					if !ordinary_static_mesh(scene, entry) {
						return None;
					}
					let bounds = entry.instance.model().bounds()?.transformed(*matrix).ok()?;
					Some((index, bounds))
				});
			self.index.rebuild(scene.entries.len(), bounds);
			self.index_revision = Some(input.revision);
		}
		self.index_skipped = self.index.select_visible(input.visible);
		for (index, (entry, matrix)) in scene
			.entries
			.iter()
			.zip(matrices.iter().copied())
			.take(MAX_INDEX_ENTRIES)
			.enumerate()
		{
			if self.grid.stats().budget_exhausted {
				break;
			}
			if !self.index.should_test(index)
				|| !ordinary_static_mesh(scene, entry)
				|| !opaque_model(scene, entry)
				|| entry
					.key
					.as_ref()
					.is_some_and(|key| input.hidden.contains(key))
			{
				continue;
			}
			let mut geometry = entry.occlusion_geometry().peekable();
			if geometry.peek().is_none()
				|| !input
					.settings
					.occluders
					.iter()
					.any(|mesh| entry.matches_lod_mesh(mesh))
			{
				continue;
			}
			let model = entry.instance.model();
			let bounds = model
				.bounds()
				.and_then(|bounds| bounds.transformed(matrix).ok());
			if !bounds.is_some_and(|bounds| input.visible.intersects(bounds)) {
				continue;
			}
			if lod
				.as_deref_mut()
				.is_some_and(|lod| lod.select(entry, input.settings, bounds) != 0)
			{
				continue;
			}
			let mut contributed = false;
			let reflected = Mat3::from_mat4(matrix).determinant() < 0.0;
			for (positions, indices, facing) in geometry {
				let before = self.grid.stats().projected_triangles;
				self.grid.add_indexed_occluder(
					matrix,
					positions,
					indices,
					mesh_facing(facing, reflected),
				);
				contributed |= self.grid.stats().projected_triangles > before;
			}
			if contributed {
				self.contributors.push(index);
			}
		}
		self.build_us = elapsed_us(started);
	}

	/// Every contributing source remains in the camera pass; additional draw
	/// decisions cannot remove the very depths that supported this rejection.
	pub(super) fn occluded(
		&mut self,
		scene: &Scene,
		index: usize,
		entry: &SceneEntry,
		matrix: Mat4,
		bounds: Option<Bounds3>,
	) -> bool {
		self.index.should_test(index)
			&& self.contributors.binary_search(&index).is_err()
			&& ordinary_static_mesh(scene, entry)
			&& opaque_model(scene, entry)
			&& bounds.is_some_and(|bounds| self.grid.occludes_bounds(matrix, bounds))
	}

	pub(super) fn stats(&self) -> (OcclusionStats, usize, usize, u64) {
		(
			self.grid.stats(),
			self.index.indexed_count(),
			self.index_skipped,
			self.build_us,
		)
	}

	pub(super) fn has_coverage(&self) -> bool {
		let stats = self.grid.stats();
		stats.covered_cells != 0 && !stats.budget_exhausted
	}
}

fn ordinary_static_mesh(scene: &Scene, entry: &SceneEntry) -> bool {
	entry.is_renderable()
		&& entry.terrain_tile.is_none()
		&& entry.water_surface.is_none()
		&& entry.asset_id.is_some()
		&& entry.mesh_id.is_some()
		&& entry.instance.model().animation_asset().is_none()
		&& entry.instance.animation_palette().is_none()
		&& entry.character_controller.is_none()
		&& entry.native_behaviors.is_empty()
		&& entry.scripts.is_empty()
		&& entry
			.key
			.as_ref()
			.is_none_or(|key| !scene.presentation_matrices.contains_key(key))
}

fn opaque_model(scene: &Scene, entry: &SceneEntry) -> bool {
	// Coverage changes every tick without changing the spatial index.
	let (_, controls) = scene.surface_controls(entry);
	if controls.dissolve > 0.0 || controls.transparency > 0.0 || controls.displacement > 0.0 {
		return false;
	}
	entry
		.material
		.as_ref()
		.is_none_or(|material| material.base_color_factor[3] >= 1.0)
		&& entry
			.instance
			.model()
			.parts()
			.iter()
			.all(|part| part.material().is_opaque_depth_surface())
}

fn mesh_facing(facing: OccluderFacing, reflected: bool) -> OccluderFacing {
	match (facing, reflected) {
		(OccluderFacing::Clockwise, true) => OccluderFacing::CounterClockwise,
		(OccluderFacing::CounterClockwise, true) => OccluderFacing::Clockwise,
		_ => facing,
	}
}

fn elapsed_us(start: Instant) -> u64 {
	start.elapsed().as_micros().min(u128::from(u64::MAX)) as u64
}
