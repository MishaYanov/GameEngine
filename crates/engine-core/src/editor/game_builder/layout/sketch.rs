//! Deterministic row-major rectangle packing. A floor run can cross cell
//! boundaries underneath walls and markers to avoid collision seams.
use super::*;

pub(super) fn validate_grid(grid: &[String], require_paint: bool) -> Result<(), String> {
	let width = grid.first().map_or(0, |row| row.len());
	if grid.len() > 64
		|| !(1..=64).contains(&width)
		|| grid
			.iter()
			.any(|row| row.len() != width || !row.bytes().all(|byte| b".fwesngo".contains(&byte)))
	{
		return Err(
			"Sketch a rectangular map with up to 64 rows and columns using supported brushes"
				.into(),
		);
	}
	if grid
		.iter()
		.flat_map(|line| line.bytes())
		.filter(|&cell| cell == b's')
		.count()
		> 1
	{
		return Err("Choose a single starting cell in the sketch".into());
	}
	if require_paint && !grid.iter().any(|row| row.bytes().any(|cell| cell != b'.')) {
		return Err("Paint at least one tile in the map sketch".into());
	}
	Ok(())
}

pub(super) fn generate(draft: &GameBuilderDraft) -> (Vec<CapturedObject>, Option<Vec3>) {
	let grid = &draft.grid;
	let width = grid[0].len();
	let depth = grid.len();
	let size = draft.cell_size;
	let mut parts = Vec::new();
	let mut spawn = None;
	let centre = |x: usize, z: usize, w: usize, d: usize| {
		[
			(x as f32 + (w as f32 - width as f32) * 0.5) * size,
			(z as f32 + (d as f32 - depth as f32) * 0.5) * size,
		]
	};
	for (paint, name, height, color) in [
		(b'f', "Floor", 0.25, FLOOR),
		(b'w', "Wall", draft.wall_height, WALL),
		(b'o', "Obstacle", 0.8, ACCENT),
	] {
		let mut open: Vec<_> = grid
			.iter()
			.flat_map(|row| row.bytes())
			.map(|cell| {
				if paint == b'f' {
					cell != b'.'
				} else {
					cell == paint
				}
			})
			.collect();
		for z in 0..depth {
			for x in 0..width {
				let start = z * width + x;
				if !open[start] {
					continue;
				}
				let mut w = 1;
				while x + w < width && open[start + w] {
					w += 1;
				}
				let mut d = 1;
				while z + d < depth
					&& open[start + d * width..start + d * width + w]
						.iter()
						.all(|value| *value)
				{
					d += 1;
				}
				for row in z..z + d {
					open[row * width + x..row * width + x + w].fill(false);
				}
				let [cx, cz] = centre(x, z, w, d);
				let y = if paint == b'f' {
					-height * 0.5
				} else {
					height * 0.5
				};
				parts.push(block(
					name,
					[cx, y, cz],
					[size * w as f32, height, size * d as f32],
					color,
				));
			}
		}
	}
	for (z, row) in grid.iter().enumerate() {
		for (x, cell) in row.bytes().enumerate() {
			let [cx, cz] = centre(x, z, 1, 1);
			let (name, color) = match cell {
				b's' => {
					spawn = Some(Vec3::new(cx, 0., cz));
					("Start point", [0.12, 0.81, 0.47, 1.])
				}
				b'e' => ("Entrance", [0.91, 0.71, 0.21, 1.]),
				b'n' => ("NPC marker", [0.22, 0.51, 0.93, 1.]),
				b'g' => ("Objective marker", ACCENT),
				_ => continue,
			};
			let mut marker = block(
				name,
				[cx, 0.01, cz],
				[size * 0.40, 0.02, size * 0.40],
				color,
			);
			marker.collider = None;
			parts.push(marker);
		}
	}
	(parts, spawn)
}
