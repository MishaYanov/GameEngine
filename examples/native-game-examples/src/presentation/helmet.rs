//! Camera-space steel sallet with a recessed eye slit and a side-hinged visor.

use std::sync::Arc;

use glam::{Mat4, Vec3, Vec4};

use renderer::{
	WindowRenderer,
	ui::ScreenCanvas,
	vulkan::{ModelPushConstants, RenderObject, VulkanMaterial, VulkanMesh},
};

type Color = [f32; 3];

const PADDING: Color = [0.010, 0.0084, 0.0071];
const DARK_STEEL: Color = [0.013, 0.012, 0.011];
const WORN_STEEL: Color = [0.030, 0.027, 0.025];
const LIP_STEEL: Color = [0.043, 0.039, 0.035];
const APERTURE_SHADOW: Color = [0.0058, 0.0052, 0.0049];

const PROFILE_SEGMENTS: usize = 72;
const PIVOT: Vec3 = Vec3::new(0.0, -0.20, 0.55);
const RAISED_ANGLE: f32 = 2.32;

/// Two reusable meshes for the worn shell and its independently moving visor.
pub struct HelmetOverlay {
	shell: VulkanMesh,
	visor: VulkanMesh,
	material: VulkanMaterial,
	closed: f32,
	light: [f32; 4],
}

impl HelmetOverlay {
	/// Zero raises the visor above the eyes. One lowers it in front of the eyes.
	/// The scene supplies linear RGB gains from zero (dark) to one (fully lit).
	pub fn prepare(
		slot: &mut Option<Self>,
		renderer: &WindowRenderer,
		closed: f32,
		light: Color,
	) -> Result<(), String> {
		if !closed.is_finite() || !(0.0..=1.0).contains(&closed) {
			return Err("Visor amount must be finite and between zero and one".into());
		}
		let light = Self::light_tint(light);
		if let Some(overlay) = slot.as_mut() {
			overlay.closed = closed;
			overlay.light = light;
		} else {
			let shell = upload(renderer, shell_interior())?;
			let visor = upload(renderer, visor_interior())?;
			let texture = renderer
				.upload_rgba8(1, 1, &[255; 4])
				.map_err(|error| error.to_string())?;
			*slot = Some(Self {
				shell,
				visor,
				material: VulkanMaterial::new(Arc::new(texture), true, [1.0; 4]),
				closed,
				light,
			});
		}
		Ok(())
	}

	/// Draw the fixed shell followed by the interior of the moving visor.
	pub fn objects(&self) -> [RenderObject<'_>; 2] {
		[
			RenderObject::new(&self.shell, &self.material, ModelPushConstants::identity()),
			RenderObject::new(&self.visor, &self.material, visor_pose(self.closed)),
		]
			.map(|object| {
				object
					.screen_space()
					.with_tint(self.light)
					.with_pass_visibility(true, false)
			})
	}

	fn light_tint([red, green, blue]: Color) -> [f32; 4] {
		let gain = |channel: f32| {
			if channel.is_finite() {
				channel.clamp(0.0, 1.0)
			} else {
				0.0
			}
		};
		[gain(red), gain(green), gain(blue), 1.0]
	}
}

fn upload(renderer: &WindowRenderer, canvas: ScreenCanvas) -> Result<VulkanMesh, String> {
	let mut mesh = renderer.create_dynamic_mesh(canvas.vertices().len(), canvas.indices().len())?;
	renderer.write_dynamic_mesh(&mut mesh, canvas.vertices(), canvas.indices())?;
	Ok(mesh)
}

fn visor_pose(closed: f32) -> ModelPushConstants {
	let ease = closed * closed * (3.0 - 2.0 * closed);
	let hinge = Mat4::from_translation(PIVOT)
		* Mat4::from_rotation_x(RAISED_ANGLE * (1.0 - ease))
		* Mat4::from_translation(-PIVOT);
	// The game overlay normally uses clip space directly. Project the curved
	// plate from the player's eye here, so it foreshortens around its hinge.
	let projection = Mat4::from_cols(Vec4::X, Vec4::Y, Vec4::new(0.0, 0.0, 0.5, 1.0), Vec4::ZERO);
	ModelPushConstants {
		model: (projection * hinge).to_cols_array(),
		..ModelPushConstants::identity()
	}
}

fn shell_interior() -> ScreenCanvas {
	let mut canvas = ScreenCanvas::new([2.0; 2]);
	// The recessed brow and the separate bevor stay with the wearer when the visor rises.
	for index in 0..PROFILE_SEGMENTS {
		let x = column_x(index);
		let next = column_x(index + 1);
		let brow = |x: f32| {
			let edge = -0.973 + 0.142 * x.powi(2) + 0.012 * x;
			let light = 0.78 - 0.29 * x.abs();
			[
				(-1.46, PADDING),
				(edge - 0.060, shade(PADDING, light)),
				(edge - 0.016, shade(WORN_STEEL, light)),
				(edge, APERTURE_SHADOW),
			]
		};
		let bevor = |x: f32| {
			let edge = 0.955 - 0.133 * x.powi(2) - 0.012 * x;
			let light = 0.65 - 0.21 * x.abs();
			[
				(edge, APERTURE_SHADOW),
				(edge + 0.018, shade(WORN_STEEL, light)),
				(edge + 0.079, shade(PADDING, light)),
				(1.45, PADDING),
			]
		};
		strip(&mut canvas, [x, next], brow(x), brow(next));
		strip(&mut canvas, [x, next], bevor(x), bevor(next));
	}
	canvas
}

#[derive(Clone, Copy)]
struct SightlineColumn {
	x: f32,
	brow: f32,
	lower: f32,
	light: f32,
}

impl SightlineColumn {
	fn new(x: f32) -> Self {
		// Trace rays from an eye between the eyes. The gap is narrower at the
		// temples, where the curved plate turns back out of the eye line.
		let u = (x - 0.012) / 0.847;
		let cap = ((1.0 - u.abs()) / 0.15).clamp(0.0, 1.0);
		let round_end = (cap * (2.0 - cap)).sqrt();
		let span = 0.176 * (1.0 - 0.31 * u.powi(2)) * round_end;
		let eye_line = -0.023 + 0.087 * u.powi(2) + 0.013 * u;
		let dim = (1.0 - 0.48 * (x + 0.17).powi(2)).clamp(0.36, 1.0);
		// Low, broad variation reads as a plate in shadow rather than a polished trim.
		let forged = 0.959 + 0.022 * (x * 23.5).sin() + 0.019 * (x * 49.3 + 0.6).sin();
		Self {
			x,
			brow: eye_line - span,
			lower: eye_line + span * (0.92 + 0.04 * u),
			light: dim * forged,
		}
	}

	fn crown(self) -> [(f32, Color); 7] {
		let top = -1.39 + 0.082 * self.x.powi(2);
		let height = self.brow - top;
		let light = self.light;
		[
			(top, shade(PADDING, light)),
			(top + height * 0.33, shade(DARK_STEEL, light * 0.69)),
			(top + height * 0.68, shade(WORN_STEEL, light * 0.74)),
			(self.brow - 0.095, shade(DARK_STEEL, light * 0.89)),
			(self.brow - 0.037, shade(PADDING, light * 0.92)),
			(self.brow - 0.011, shade(LIP_STEEL, light * 0.84)),
			(self.brow, APERTURE_SHADOW),
		]
	}

	fn jaw(self) -> [(f32, Color); 7] {
		let bottom = 1.42 - 0.12 * self.x.powi(2);
		let height = bottom - self.lower;
		let light = self.light;
		[
			(self.lower, APERTURE_SHADOW),
			(self.lower + 0.010, shade(LIP_STEEL, light * 0.63)),
			(self.lower + 0.033, shade(DARK_STEEL, light * 0.86)),
			(self.lower + 0.107, shade(WORN_STEEL, light * 0.84)),
			(self.lower + height * 0.47, shade(WORN_STEEL, light * 0.60)),
			(self.lower + height * 0.71, shade(DARK_STEEL, light * 0.63)),
			(bottom, shade(PADDING, light * 0.85)),
		]
	}
}

fn visor_interior() -> ScreenCanvas {
	let mut canvas = ScreenCanvas::new([2.0; 2]);
	let mut left = SightlineColumn::new(column_x(0));
	for index in 1..=PROFILE_SEGMENTS {
		let right = SightlineColumn::new(column_x(index));
		let span = [left.x, right.x];
		strip(&mut canvas, span, left.crown(), right.crown());
		strip(&mut canvas, span, left.jaw(), right.jaw());
		left = right;
	}
	for vertex in canvas.vertices_mut() {
		let [x, y, _] = vertex.position;
		let depth = 1.22 - 0.30 * x.powi(2);
		vertex.position = [x * depth, y * depth, depth];
	}
	canvas
}

fn column_x(index: usize) -> f32 {
	1.16 * (2.0 * index as f32 / PROFILE_SEGMENTS as f32 - 1.0)
}

fn strip<const N: usize>(
	canvas: &mut ScreenCanvas,
	x: [f32; 2],
	left: [(f32, Color); N],
	right: [(f32, Color); N],
) {
	for row in 0..N - 1 {
		let [(a0, c0), (a1, c3)] = [left[row], left[row + 1]];
		let [(b0, c1), (b1, c2)] = [right[row], right[row + 1]];
		canvas.push_quad(
			[
				[x[0] + 1.0, a0 + 1.0],
				[x[1] + 1.0, b0 + 1.0],
				[x[1] + 1.0, b1 + 1.0],
				[x[0] + 1.0, a1 + 1.0],
			],
			[[0.5; 2]; 4],
			[c0, c1, c2, c3],
		);
	}
}

fn shade(color: Color, light: f32) -> Color {
	color.map(|channel| channel * light)
}

#[cfg(test)]
mod tests {
	use super::*;
	use glam::Vec2;

	fn occludes(canvas: &ScreenCanvas, transform: Mat4, point: Vec2) -> bool {
		let clip: Vec<_> = canvas
			.vertices()
			.iter()
			.map(|vertex| transform * Vec3::from_array(vertex.position).extend(1.0))
			.collect();
		occludes_clip(canvas.indices(), &clip, point)
	}

	fn occludes_clip(indices: &[u32], clip: &[Vec4], point: Vec2) -> bool {
		indices.chunks_exact(3).any(|triangle| {
			let [a, b, c] = [
				clip[triangle[0] as usize],
				clip[triangle[1] as usize],
				clip[triangle[2] as usize],
			];
			// Solve the ray/triangle hit before dividing by w. A tilted triangle
			// can cross the eye plane and still cover a sample in front of it.
			let [ab, bb, cb] = [a, b, c].map(|v| Vec2::new(v.x, v.y) - point * v.w);
			let weights = [bb.perp_dot(cb), cb.perp_dot(ab), ab.perp_dot(bb)];
			let total = weights.iter().sum::<f32>();
			total.abs() > 1.0e-8
				&& weights.iter().all(|&weight| (weight * total) >= 0.0)
				&& (a.w * weights[0] + b.w * weights[1] + c.w * weights[2]) / total > 0.0
		})
	}

	fn plate_pose(closed: f32) -> Mat4 {
		Mat4::from_cols_array(&visor_pose(closed).model)
	}

	#[test]
	fn helmet_lighting_preserves_color_channels_and_opaque_coverage() {
		assert_eq!(HelmetOverlay::light_tint([0.0; 3]), [0.0, 0.0, 0.0, 1.0]);
		assert_eq!(
			HelmetOverlay::light_tint([0.73, 0.48, 0.26]),
			[0.73, 0.48, 0.26, 1.0]
		);
		assert_eq!(
			HelmetOverlay::light_tint([f32::NAN, -0.1, 1.2]),
			[0.0, 0.0, 1.0, 1.0]
		);
	}

	#[test]
	fn lowered_visor_has_one_continuous_eye_line() {
		let visor = visor_interior();
		let transform = plate_pose(1.0);
		for i in -19..=19 {
			let x = i as f32 * 0.04;
			assert!(
				!occludes(&visor, transform, Vec2::new(x, 0.025)),
				"eye line blocked at {x}"
			);
		}
		for x in [-0.96, -0.65, 0.0, 0.65, 0.96] {
			for y in [-0.92, -0.37, 0.42, 0.94] {
				assert!(
					occludes(&visor, transform, Vec2::new(x, y)),
					"leak at {x}, {y}"
				);
			}
		}
		for x in [-0.95, 0.95] {
			assert!(
				occludes(&visor, transform, Vec2::new(x, 0.025)),
				"open temple at {x}"
			);
		}
	}

	#[test]
	fn closed_view_is_narrow_and_raised_view_stays_open() {
		let shell = shell_interior();
		let visor = visor_interior();
		let clip = |canvas: &ScreenCanvas, transform: Mat4| {
			canvas
				.vertices()
				.iter()
				.map(|vertex| transform * Vec3::from_array(vertex.position).extend(1.0))
				.collect::<Vec<_>>()
		};
		let shell_clip = clip(&shell, Mat4::IDENTITY);
		let opening_fraction = |closed| {
			let visor_clip = clip(&visor, plate_pose(closed));
			let mut clear = 0;
			for y in 0..30 {
				for x in 0..48 {
					let point =
						Vec2::new((x as f32 + 0.5) / 24.0 - 1.0, (y as f32 + 0.5) / 15.0 - 1.0);
					if !occludes_clip(shell.indices(), &shell_clip, point)
						&& !occludes_clip(visor.indices(), &visor_clip, point)
					{
						clear += 1;
					}
				}
			}
			clear as f32 / (48.0 * 30.0)
		};
		let raised = opening_fraction(0.0);
		let lowered = opening_fraction(1.0);
		assert!(
			raised >= 0.86,
			"only {raised:.3} of the raised view is open"
		);
		assert!(
			(0.11..=0.16).contains(&lowered),
			"lowered visible fraction {lowered:.3}"
		);
	}

	#[test]
	fn visor_pivots_over_the_fixed_brow_when_raised() {
		let visor = visor_interior();
		let hinge = plate_pose(1.0) * PIVOT.extend(1.0);
		for closed in [0.0, 0.25, 0.5, 0.75, 1.0] {
			assert!((plate_pose(closed) * PIVOT.extend(1.0)).abs_diff_eq(hinge, 1.0e-6));
		}
		for x in [-0.8, -0.4, 0.0, 0.4, 0.8] {
			for y in [-0.65, -0.20, 0.3, 0.80] {
				assert!(
					!occludes(&visor, plate_pose(0.0), Vec2::new(x, y)),
					"{x}, {y}"
				);
			}
		}
		assert!(occludes(&visor, plate_pose(0.52), Vec2::new(0.0, -0.26)));
		assert!(!occludes(&visor, plate_pose(0.52), Vec2::new(0.0, 0.64)));
	}
}
