//! The floor, wall openings and collision share the same dimensions.
//! Models are built once per bucket entry, then instanced by normal scene stamping.
use super::*;

type Solid = (&'static str, Vec3, Vec3);

fn rise(workshop: bool) -> f32 {
	if workshop {
		3.6
	} else {
		3.
	}
}
const RUN: f32 = 4.8;
const STAIR_WIDTH: f32 = 1.65;

/// A continuous collision ramp keeps the controller grounded on the stairs.
/// A 1 cm lip keeps the projected bottom edge clear of the landing even
/// after transform rounding. A coplanar edge can clip the navigation ramp.
pub(in super::super) fn stair_ramp([width, _]: [f32; 2], workshop: bool) -> (glam::Mat4, [f32; 3]) {
	let h = rise(workshop);
	(
		glam::Mat4::from_rotation_translation(
			glam::Quat::from_rotation_x(h.atan2(RUN)),
			vec3((width - STAIR_WIDTH) * 0.5 - 0.2, h * 0.5 + 0.11, 0.),
		),
		[STAIR_WIDTH, 0.15, h.hypot(RUN)],
	)
}

pub(in super::super) fn house(
	[width, depth]: [f32; 2],
	workshop: bool,
	floors: u8,
) -> Result<(Vec<u8>, Vec<Solid>), String> {
	let mut m = Model::default();
	let mut solids = Vec::new();
	let (x, z) = (width * 0.5, depth * 0.5);
	let h = rise(workshop) * f32::from(floors);
	let door = if workshop { 2.5 } else { 1.55 };
	let opening = if workshop { 2.8 } else { 2.35 };
	let plaster = if workshop {
		[0.45, 0.32, 0.19]
	} else {
		[0.8, 0.675, 0.45]
	};
	let roof = if workshop {
		[0.09, 0.13, 0.16]
	} else {
		[0.37, 0.089, 0.039]
	};
	let mut solid = |name, tint, center, size| {
		m.block(tint, center, size);
		solids.push((name, center, size));
	};
	solid("Floor", STONE, vec3(0., -0.05, 0.), vec3(width, 0.3, depth));
	solid(
		"Back wall",
		plaster,
		vec3(0., h * 0.5, -z + 0.1),
		vec3(width, h, 0.2),
	);
	solid(
		"Lintel",
		plaster,
		vec3(0., (h + opening) * 0.5, z - 0.1),
		vec3(door, h - opening, 0.2),
	);
	for side in [-1., 1.] {
		solid(
			"Side wall",
			plaster,
			vec3(side * (x - 0.1), h * 0.5, 0.),
			vec3(0.2, h, depth - 0.4),
		);
		solid(
			"Front wall",
			plaster,
			vec3(side * (x + door * 0.5) * 0.5, h * 0.5, z - 0.1),
			vec3(x - door * 0.5, h, 0.2),
		);
	}
	solid("Ceiling", WOOD, vec3(0., h, 0.), vec3(width, 0.12, depth));
	if floors == 2 {
		let level = rise(workshop);
		let gap = STAIR_WIDTH + 0.2;
		let landing = (depth - RUN) * 0.5;
		solid(
			"Upper floor",
			WOOD,
			vec3(-gap * 0.5, level, 0.),
			vec3(width - gap, 0.20, depth),
		);
		for side in [-1., 1.] {
			solid(
				"Landing",
				WOOD,
				vec3(x - gap * 0.5, level, side * (z - landing * 0.5)),
				vec3(gap, 0.20, landing),
			);
		}
		let steps = 18;
		for i in 0..steps {
			let t = (i as f32 + 0.5) / steps as f32;
			m.block(
				if i % 2 == 0 {
					WOOD
				} else {
					[0.36, 0.18, 0.065]
				},
				vec3(
					x - 0.2 - STAIR_WIDTH * 0.5,
					0.1 + level * t - 0.11,
					RUN * (0.5 - t),
				),
				vec3(STAIR_WIDTH, 0.22, RUN / steps as f32),
			);
		}
		for side in [-1., 1.] {
			m.block(BARK, vec3(0., level, side * z), vec3(width, 0.18, 0.14));
			for window in [-1., 1.] {
				let pos = vec3(window * x * 0.48, level + 1.55, side * (z + 0.05));
				m.block(BARK, pos, vec3(1.3, 1.55, 0.15));
				m.block(
					[0.075, 0.155, 0.185],
					pos + Vec3::Z * side * 0.085,
					vec3(1.08, 1.32, 0.04),
				);
				m.block(WOOD, pos + Vec3::Z * side * 0.12, vec3(0.07, 1.32, 0.04));
			}
		}
	}
	let peak = h + (width * 0.28).min(2.6);
	for side in [-1., 1.] {
		// Gable end faces and timber corner posts.
		m.tri(
			plaster,
			vec3(-x, h, side * z),
			vec3(x, h, side * z),
			vec3(0., peak, side * z),
		);
		for corner in [-1., 1.] {
			m.block(
				BARK,
				vec3(corner * (x - 0.06), h * 0.5, side * (z - 0.06)),
				vec3(0.21, h, 0.21),
			);
		}
		m.block(BARK, vec3(0., h, side * z), vec3(width, 0.15, 0.12));
		m.block(
			BARK,
			vec3(side * (door * 0.5 + 0.06), opening * 0.5, z),
			vec3(0.14, opening, 0.18),
		);
		// Repeated framed windows, including a low sill and a vertical mullion.
		let bays = (depth / 2.5).floor() as usize;
		for j in 0..bays {
			let centre = (j as f32 + 0.5) * depth / bays as f32 - z;
			let front = side * (x + 0.026);
			m.block(BARK, vec3(front, 1.68, centre), vec3(0.075, 1.28, 1.39));
			m.block(
				[0.075, 0.155, 0.185],
				vec3(side * (x + 0.07), 1.68, centre),
				vec3(0.03, 1.08, 1.2),
			);
			m.block(
				WOOD,
				vec3(side * (x + 0.09), 1.68, centre),
				vec3(0.09, 1.11, 0.07),
			);
			m.block(WOOD, vec3(front, 1.01, centre), vec3(0.29, 0.11, 1.53));
		}
		// Overhanging roof panels have solid eaves rather than paper-thin edges.
		let end = vec3(side * (x + 0.25), h - 0.25 * (peak - h) / x, 0.);
		let top = Vec3::Y * peak;
		let edge = Vec3::Z * (z + 0.28);
		let thickness = Vec3::Y * 0.16;
		m.quad(roof, top - edge, end - edge, end + edge, top + edge);
		m.quad(
			roof,
			top - edge + thickness,
			top + edge + thickness,
			end + edge + thickness,
			end - edge + thickness,
		);
		m.quad(
			BARK,
			end + edge,
			end - edge,
			end - edge + thickness,
			end + edge + thickness,
		);
		for sign in [-1., 1.] {
			let a = top + edge * sign;
			let b = end + edge * sign;
			m.quad(BARK, a, b, b + thickness, a + thickness);
		}
	}
	m.block(
		BARK,
		vec3(0., opening + 0.045, z),
		vec3(door + 0.36, 0.16, 0.23),
	);
	let chimney = vec3(-x * 0.58, peak + 0.48, -z * 0.53);
	m.block(
		STONE,
		chimney - Vec3::Y * (peak - h + 0.5) * 0.5,
		vec3(0.55, peak - h + 0.5, 0.55),
	);
	m.block(BARK, chimney, vec3(0.72, 0.18, 0.72));
	let bytes = m.glb(if workshop { "Workshop" } else { "Cottage" })?;
	Ok((bytes, solids))
}
