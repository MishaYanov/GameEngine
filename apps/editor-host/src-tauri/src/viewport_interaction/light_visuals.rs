//! World-space guides for the light shapes supported by the Scene viewport.
use std::f32::consts::TAU;

use bridge::viewport::ViewportProjection;
use glam::Vec3;
use renderer::{EditorLine, EditorVisuals, MAX_EDITOR_LINES};
use runtime::scene_data::{LightData, LightKind};

use super::EditorCamera;

const GUIDE_COLOR: [f32; 4] = [1.0, 0.82, 0.38, 0.85];
const DIRECTION_LENGTH_DIP: f32 = 72.0;
const RING_SEGMENTS: usize = 32;
const RING_PLANES: [(Vec3, Vec3); 3] = [(Vec3::X, Vec3::Y), (Vec3::X, Vec3::Z), (Vec3::Y, Vec3::Z)];

pub(super) fn append(
	visuals: &mut EditorVisuals,
	light: &LightData,
	camera: &EditorCamera,
	extent: [u32; 2],
	projection: ViewportProjection,
	dpi: f64,
) {
	if !dpi.is_finite() || dpi <= 0.0 {
		return;
	}
	let width = (1.45 * dpi as f32).clamp(0.1, 32.0);
	let origin = Vec3::from_array(light.position);
	match light.kind {
		LightKind::Point => {
			if light.range.is_finite() && light.range > 0.0 {
				let segments = range_segments(origin, light.range);
				append_segments(visuals, &segments, width);
			}
		}
		LightKind::Directional => {
			let direction_length = camera.gizmo_size(
				origin,
				extent,
				projection,
				DIRECTION_LENGTH_DIP * dpi as f32,
			);
			if let Some(segments) = aim_segments(origin, light.direction, direction_length) {
				append_segments(visuals, &segments, width);
			}
		}
		LightKind::Spot => {
			if let Some(cone) = light.spot {
				if let Some(segments) = cone_segments(origin, light.direction, light.range, cone.outer_degrees) {
					append_segments(visuals, &segments, width);
				}
			}
		}
	}
}

fn cone_segments(origin: Vec3, direction: [f32; 3], range: f32, degrees: f32) -> Option<[(Vec3, Vec3); RING_SEGMENTS + 4]> {
	let forward = Vec3::from_array(direction).try_normalize()?;
	let right = forward.any_orthonormal_vector();
	let up = forward.cross(right);
	let (radial, depth) = degrees.to_radians().sin_cos();
	let center = origin + forward * (range * depth);
	let ring = |index: usize| {
		let (sine, cosine) = (TAU * (index % RING_SEGMENTS) as f32 / RING_SEGMENTS as f32).sin_cos();
		center + (right * cosine + up * sine) * (range * radial)
	};
	Some(std::array::from_fn(|index| {
		if index < RING_SEGMENTS {
			(ring(index), ring(index + 1))
		} else {
			(origin, ring((index - RING_SEGMENTS) * (RING_SEGMENTS / 4)))
		}
	}))
}

fn range_segments(origin: Vec3, range: f32) -> [(Vec3, Vec3); RING_SEGMENTS * RING_PLANES.len()] {
	let ring: [(f32, f32); RING_SEGMENTS] = std::array::from_fn(|index| {
		let angle = TAU * index as f32 / RING_SEGMENTS as f32;
		angle.sin_cos()
	});
	std::array::from_fn(|index| {
		let (first, second) = RING_PLANES[index / RING_SEGMENTS];
		let point = |step: usize| {
			let (sin, cos) = ring[step % RING_SEGMENTS];
			origin + (first * cos + second * sin) * range
		};
		let step = index % RING_SEGMENTS;
		(point(step), point(step + 1))
	})
}

fn aim_segments(origin: Vec3, direction: [f32; 3], length: f32) -> Option<[(Vec3, Vec3); 5]> {
	if !length.is_finite() || length <= 0.0 {
		return None;
	}
	let forward = Vec3::from_array(direction).try_normalize()?;
	let tip = origin + forward * length;
	let head = origin + forward * (length * 0.73);
	let side = forward.any_orthonormal_vector();
	let up = forward.cross(side);
	let head_radius = length * 0.12;
	Some([
		(origin, tip),
		(tip, head + side * head_radius),
		(tip, head - side * head_radius),
		(tip, head + up * head_radius),
		(tip, head - up * head_radius),
	])
}

fn append_segments(visuals: &mut EditorVisuals, segments: &[(Vec3, Vec3)], width: f32) {
	if visuals.lines.len() + segments.len() > MAX_EDITOR_LINES
		|| segments
			.iter()
			.any(|(start, end)| !start.is_finite() || !end.is_finite())
	{
		return;
	}
	visuals
		.lines
		.extend(segments.iter().map(|(start, end)| EditorLine {
			start: start.to_array(),
			end: end.to_array(),
			color: GUIDE_COLOR,
			width,
			depth_test: false,
		}));
}
