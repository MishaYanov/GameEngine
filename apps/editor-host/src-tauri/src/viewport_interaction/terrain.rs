//! Native interpretation of pointer input for the workspace's terrain draft.

use super::*;
use crate::editor::terrain::TerrainBrushDraft;
use bridge::viewport::TerrainBrushPhase;

const AIM_SEGMENTS: usize = 40;
const MAX_PREVIEW_EDGES: usize = 1_536;
const MAX_PREVIEW_CELLS: usize = 65_536;
const PREVIEW_COLOR: [f32; 4] = [0.2, 0.92, 0.82, 0.8];

impl ViewportInteraction {
	pub(super) fn terrain_drawing(&self) -> bool {
		self.terrain_state
			.as_ref()
			.is_some_and(|draft| draft.phase == TerrainBrushPhase::Drawing)
	}

	pub(super) fn sync_terrain(&mut self, workspace: &mut EditorWorkspace) {
		if workspace.terrain_brush.as_ref().is_some_and(|draft| {
			!draft.belongs_to(workspace) || self.settings.view != ViewportView::Scene
		}) {
			workspace.terrain_brush = None;
		}
		let state = workspace
			.terrain_brush
			.as_ref()
			.map(TerrainBrushDraft::state);
		if self.terrain_state != state {
			if state.is_none() {
				self.terrain_aim = None;
				self.terrain_preview.clear();
			}
			self.terrain_state = state;
			self.changed();
		}
	}

	pub(super) fn cancel_terrain(&mut self, workspace: &mut EditorWorkspace) {
		workspace.terrain_brush = None;
		self.sync_terrain(workspace);
	}

	pub(super) fn terrain_input(
		&mut self,
		input: &ViewportInputDto,
		workspace: &mut EditorWorkspace,
		extent: [u32; 2],
	) -> bool {
		if workspace.terrain_brush.is_none() {
			return false;
		}
		if input.kind == "key_down" && input.code.as_deref() == Some("Escape") {
			self.cancel_terrain(workspace);
			return true;
		}
		let Some(draft) = workspace.terrain_brush.as_mut() else {
			return false;
		};
		let left = input.button.as_deref() == Some("left");
		let finish = input.kind == "pointer_up" && left && draft.is_drawing();
		if input.kind == "pointer_leave" {
			draft.break_drag();
			if self.terrain_aim.take().is_some() {
				self.changed();
			}
			return true;
		}
		if draft.is_drawing() && input.kind == "pointer_down" {
			return true;
		}
		let session = workspace.backend.session();
		let targets_current =
			self.target_revision == Some((workspace.generation, session.scene_revision()));
		let primary = left && !input.modifiers.alt;
		let motion = input.kind == "pointer_move" && self.navigation.is_none();
		let stamp = input.kind == "pointer_down" && primary && self.navigation.is_none();
		if !motion && !stamp && !finish {
			return primary && input.kind == "pointer_up" && self.navigation.is_none();
		}
		let target = input
			.position
			.filter(|point| {
				targets_current
					&& (0..2)
						.all(|axis| point[axis] >= 0.0 && point[axis] < f64::from(extent[axis]))
			})
			.and_then(|point| {
				self.camera
					.ray(point, extent, self.settings.projection)
					.ok()
			})
			.and_then(|ray| pick_terrain(ray, draft, &self.targets));
		if target != self.terrain_aim {
			self.terrain_aim = target;
			self.changed();
		}
		let changed = match (stamp, target) {
			(true, Some((position, _))) => draft.begin_drag(position.to_array()),
			(true, None) if draft.preview.is_none() => {
				draft.error = Some("Aim at a visible surface of the selected terrain".into());
				false
			}
			(false, Some((position, _))) => draft.drag_to(position.to_array()),
			_ => {
				draft.break_drag();
				false
			}
		};
		if changed {
			self.terrain_preview = preview_lines(draft);
		}
		if finish {
			// Consume the release position before ending the draft. It can
			// be newer than the last coalesced move event.
			draft.end_drag();
		}
		if stamp || finish || draft.is_drawing() {
			self.sync_terrain(workspace);
		}
		true
	}

	pub(super) fn append_terrain_preview(
		&self,
		visuals: &mut EditorVisuals,
		workspace: &EditorWorkspace,
		dpi: f64,
	) {
		let Some(draft) = &workspace.terrain_brush else {
			return;
		};
		let width = (dpi as f32 * 1.25).clamp(0.5, 4.0);
		if !self.terrain_preview.is_empty() {
			visuals.lines.extend(
				self.terrain_preview
					.iter()
					.map(|line| EditorLine { width, ..*line }),
			);
		}
		if let Some((center, normal)) = self.terrain_aim {
			let u = normal.any_orthonormal_vector();
			let v = normal.cross(u);
			let center = center + normal * 0.015;
			let point = |index: usize| {
				let angle = index as f32 * std::f32::consts::TAU / AIM_SEGMENTS as f32;
				(center + (u * angle.cos() + v * angle.sin()) * draft.brush.radius).to_array()
			};
			visuals
				.lines
				.extend((0..AIM_SEGMENTS).map(|index| EditorLine {
					start: point(index),
					end: point(index + 1),
					color: PREVIEW_COLOR,
					width,
					depth_test: true,
				}));
		}
	}
}

fn pick_terrain(
	mut ray: tools::Ray,
	draft: &TerrainBrushDraft,
	targets: &[PickTarget],
) -> Option<(Vec3, Vec3)> {
	let mut hit = None;
	for surface in &draft.surfaces {
		if let Some((distance, normal)) = surface.ray(ray.origin, ray.direction, ray.max_distance) {
			ray.max_distance = distance;
			hit = Some((ray.origin + ray.direction * distance, normal));
		}
	}
	let hit = hit?;
	let covered = tools::pick_named_contact(ray, targets, |target| {
		!draft.surface_keys.contains(&target.key)
	})
	.is_some();
	(!covered).then_some(hit)
}

/// Draw the actual proposed triangles. Paint preview marks the edited footprint
/// using the changed layer weights. The saved mesh remains installed until Commit.
fn preview_lines(draft: &TerrainBrushDraft) -> Vec<EditorLine> {
	let mut lines = Vec::new();
	let (Some(preview), Some([low, high])) = (&draft.preview, draft.preview_extent) else {
		return lines;
	};
	let mut remaining_cells = MAX_PREVIEW_CELLS;
	for (index, tile) in &preview.tiles {
		let original = &draft.tiles[*index];
		let position = Vec3::from_array(original.position);
		let limit = [tile.columns - 2, tile.rows - 2];
		let bounds = [0, 1].map(|axis| {
			[
				low[axis] - original.position[axis * 2] - draft.brush.radius,
				high[axis] - original.position[axis * 2] + draft.brush.radius,
			]
		});
		let min =
			[0, 1].map(|axis| (bounds[axis][0] / tile.cell_size[axis]).floor().max(0.0) as u32);
		let max = [0, 1]
			.map(|axis| ((bounds[axis][1] / tile.cell_size[axis]).floor() as u32).min(limit[axis]));
		for z in min[1]..=max[1] {
			for x in min[0]..=max[0] {
				if remaining_cells == 0 {
					return lines;
				}
				remaining_cells -= 1;
				let Some(triangles) = tile.cell_triangles(x, z) else {
					continue;
				};
				for triangle in triangles {
					if triangle.iter().all(|&i| {
						let i = i as usize;
						tile.heights[i] == original.tile.heights[i]
							&& tile.weights[i] == original.tile.weights[i]
					}) {
						continue;
					}
					let points = triangle.map(|i| {
						let sample = tile
							.sample_position(i % tile.columns, i / tile.columns)
							.expect("prepared terrain triangle references a valid sample");
						(position + Vec3::from_array(sample) + Vec3::Y * 0.015).to_array()
					});
					for edge in 0..3 {
						lines.push(EditorLine {
							start: points[edge],
							end: points[(edge + 1) % 3],
							color: PREVIEW_COLOR,
							width: 1.25,
							depth_test: false,
						});
					}
					if lines.len() >= MAX_PREVIEW_EDGES {
						return lines;
					}
				}
			}
		}
	}
	lines
}
