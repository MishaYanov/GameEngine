//! View-local projected mesh selection with hysteresis.

use std::collections::HashMap;

use engine_core::{
	Bounds3,
	visibility::{VisibilitySettings, detail::projected_height_px},
};
use glam::Mat4;

use crate::scene::{EntityId, SceneEntry};

#[derive(Default)]
pub struct MeshLodSelection {
	levels: HashMap<EntityId, usize>,
	projection: Option<Mat4>,
	previous_view: Option<([u32; 2], u64, [f32; 4])>,
}

impl MeshLodSelection {
	pub fn new() -> Self {
		Self::default()
	}

	pub(super) fn begin_frame(
		&mut self,
		projection: Mat4,
		viewport: [u32; 2],
		scene_revision: u64,
	) {
		if !projection.is_finite() || viewport.contains(&0) {
			self.clear();
			return;
		}
		// Translation affects the projection's last column. Row magnitudes of
		// the basis retain the lens scaling as the camera rotates.
		let lens = projection
			.transpose()
			.to_cols_array_2d()
			.map(|row| glam::Vec3::from_slice(&row[..3]).length());
		let unchanged = self.previous_view.is_some_and(
			|(previous_extent, previous_revision, previous_lens)| {
				previous_extent == viewport
					&& previous_revision == scene_revision
					&& previous_lens.iter().zip(lens).all(|(before, now)| {
						(*before - now).abs() <= 1e-5 * before.abs().max(now.abs()).max(1.0)
					})
			},
		);
		if !unchanged {
			self.levels.clear();
		}
		self.projection = Some(projection);
		self.previous_view = Some((viewport, scene_revision, lens));
	}

	pub(super) fn clear(&mut self) {
		self.levels.clear();
		self.projection = None;
		self.previous_view = None;
	}

	pub(super) fn select(
		&mut self,
		entry: &SceneEntry,
		settings: &VisibilitySettings,
		bounds: Option<Bounds3>,
	) -> usize {
		let Some((projection, (viewport, ..))) = self.projection.zip(self.previous_view) else {
			return 0;
		};
		let Some(chain) = settings
			.mesh_lods
			.iter()
			.find(|chain| entry.matches_lod_mesh(&chain.base))
		else {
			return 0;
		};
		let height = bounds.and_then(|bounds| projected_height_px(bounds, projection, viewport[1]));
		let candidate = chain.select(height, self.levels.get(&entry.id).copied());
		let level = if entry.lod_variant(candidate).is_some() {
			candidate
		} else {
			0
		};
		self.levels.insert(entry.id, level);
		level
	}
}
