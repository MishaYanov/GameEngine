//! Generate one common grid before splitting into immutable terrain tiles.
//! All surface projection uses the same triangle diagonals as the collider.
use super::{
	generate::{Assignment, Context},
	*,
};
use crate::terrain::{ThermalErosionSettings, WatershedGrid, compute_drainage, thermal_erode};
use glam::{Vec2, Vec3};
use std::sync::atomic::Ordering;

pub(super) struct Landscape {
	pub tiles: Vec<PlacedTile>,
	moisture: Vec<Vec<f32>>,
}
#[derive(Clone, Copy)]
pub(super) struct Surface<'a> {
	pub y: f32,
	pub normal: Vec3,
	pub moisture: f32,
	texture: Option<&'a AssetId>,
}

impl Surface<'_> {
	pub fn permits(&self, d: &Drawing, input: &GenerationInput) -> bool {
		let slope = self.normal.y.clamp(0., 1.).acos().to_degrees();
		(d.slope[0]..=d.slope[1]).contains(&slope)
			&& (d.elevation[0]..=d.elevation[1]).contains(&self.y)
			&& (d.moisture[0]..=d.moisture[1]).contains(&self.moisture)
			&& (d.surface.is_empty()
				|| self
					.texture
					.is_some_and(|id| input.textures.get(&d.surface) == Some(id)))
	}
}

impl Landscape {
	pub fn prepare(ctx: &Context<'_>, plan: &mut GenerationPlan) -> Result<Self, String> {
		if ctx.recipe.terrain {
			return generate_terrain(ctx);
		}
		if ctx
			.jobs
			.iter()
			.any(|j| matches!(j.bucket.kind.as_str(), "mountains" | "ground"))
		{
			plan.warnings.push(
				"Terrain is disabled. Existing elevations and painted ground will be preserved."
					.into(),
			);
		}
		let mut moisture = Vec::new();
		let mut remaining = crate::terrain::MAX_WATERSHED_SAMPLES;
		for t in &ctx.input.terrain {
			ctx.spend(t.tile.heights.len())?;
			remaining = remaining
				.checked_sub(t.tile.heights.len())
				.ok_or("Reduce the selected terrain for moisture sampling")?;
			t.tile.validate()?;
			let grid = WatershedGrid {
				columns: t.tile.columns,
				rows: t.tile.rows,
				cell_size: t.tile.cell_size,
				heights: &t.tile.heights,
			};
			moisture
				.push(compute_drainage(grid, &[], || ctx.cancel.load(Ordering::Relaxed))?.moisture);
		}
		Ok(Self {
			tiles: ctx.input.terrain.clone(),
			moisture,
		})
	}

	pub fn surface<'a>(
		&'a self,
		ctx: &Context<'_>,
		p: Vec2,
	) -> Result<Option<Surface<'a>>, String> {
		ctx.spend(
			1 + self.tiles.len()
				+ if ctx.recipe.terrain {
					0
				} else {
					ctx.input.floors.len()
				},
		)?;
		let mut best = None;
		if !ctx.recipe.terrain {
			ctx.spend(ctx.input.faces.len())?;
			for &face in &ctx.input.faces {
				if let Some((y, normal)) = super::support::project(p, face)
					&& best.is_none_or(|s: Surface<'_>| y > s.y)
				{
					best = Some(Surface {
						y,
						normal,
						moisture: 0.,
						texture: None,
					});
				}
			}
			for &[x, z, x1, z1, y] in &ctx.input.floors {
				if (x..=x1).contains(&p.x)
					&& (z..=z1).contains(&p.y)
					&& best.is_none_or(|s: Surface<'_>| y > s.y)
				{
					best = Some(Surface {
						y,
						normal: Vec3::Y,
						moisture: 0.,
						texture: None,
					});
				}
			}
		}
		for (placed, moisture) in self.tiles.iter().zip(&self.moisture) {
			let t = &placed.tile;
			let local =
				(p - Vec2::new(placed.origin[0], placed.origin[2])) / Vec2::from(t.cell_size);
			let span = Vec2::new((t.columns - 1) as f32, (t.rows - 1) as f32);
			if local.min_element() < -0.00001 || (local - span).max_element() > 0.00001 {
				continue;
			}
			let local = local.clamp(Vec2::ZERO, span);
			let x = (local.x as u32).min(t.columns - 2);
			let z = (local.y as u32).min(t.rows - 2);
			let fx = local.x - x as f32;
			let fz = local.y - z as f32;
			let mask = t.diagonals[(z * (t.columns - 1) + x) as usize];
			let (tri, weights) = if mask == 0 {
				if fz >= fx {
					(0, [1. - fz, fz - fx, fx])
				} else {
					(1, [1. - fx, fz, fx - fz])
				}
			} else if fx + fz <= 1. {
				(0, [1. - fx - fz, fz, fx])
			} else {
				(1, [1. - fz, 1. - fx, fx + fz - 1.])
			};
			let indices = t.cell_triangles(x, z).ok_or("Invalid terrain topology")?[tri];
			let [a, b, c] = indices
				.map(|i| Vec3::from(t.sample_position(i % t.columns, i / t.columns).unwrap()));
			let normal = (b - a).cross(c - a).normalize_or_zero();
			let mut y = placed.origin[1];
			let mut wet = 0.;
			let mut channels = [0.; 4];
			for (i, w) in indices.into_iter().zip(weights) {
				y += t.heights[i as usize] * w;
				wet += moisture[i as usize] * w;
				for (chan, value) in channels.iter_mut().zip(t.weights[i as usize]) {
					*chan += f32::from(value) * w;
				}
			}
			let index = (0..4)
				.max_by(|&a, &b| channels[a].total_cmp(&channels[b]))
				.unwrap();
			if best.is_none_or(|s| y > s.y) {
				best = Some(Surface {
					y,
					normal,
					moisture: wet.clamp(0., 1.),
					texture: t.layers.get(index),
				});
			}
		}
		Ok(best)
	}
}

struct Grid {
	start: Vec2,
	nx: usize,
	nz: usize,
	n: usize,
	width: usize,
	depth: usize,
	step: f32,
}

impl Grid {
	fn new(recipe: &WorldRecipe) -> Self {
		let [x, z, x1, z1] = recipe.bounds;
		let nx = ((x1 - x) / recipe.tile_size).round() as usize;
		let nz = ((z1 - z) / recipe.tile_size).round() as usize;
		let n = (recipe.tile_size / recipe.grid).round() as usize;
		Self {
			start: Vec2::new(x, z),
			nx,
			nz,
			n,
			width: nx * n + 1,
			depth: nz * n + 1,
			step: recipe.tile_size / (n as f32),
		}
	}
	fn watershed<'a>(&self, heights: &'a [f32]) -> WatershedGrid<'a> {
		WatershedGrid {
			columns: self.width as u32,
			rows: self.depth as u32,
			heights,
			cell_size: [self.step; 2],
		}
	}
	fn each(
		&self,
		ctx: &Context<'_>,
		job: Assignment<'_>,
		mut op: impl FnMut(usize, Vec2, f32),
	) -> Result<(), String> {
		let (lo, hi) = job.d.bounds();
		let extra = job.d.width + job.d.falloff;
		let [x0, z0] = ((lo - self.start - Vec2::splat(extra)) / self.step)
			.floor()
			.as_uvec2()
			.to_array();
		let [x1, z1] = ((hi - self.start + Vec2::splat(extra)) / self.step)
			.ceil()
			.as_uvec2()
			.to_array();
		for z in z0 as usize..=(z1 as usize).min(self.depth - 1) {
			for x in x0 as usize..=(x1 as usize).min(self.width - 1) {
				ctx.spend(job.cost())?;
				let p = self.start + Vec2::new(x as f32, z as f32) * self.step;
				let coverage = job.coverage(p);
				if coverage >= 0. && !ctx.erased(job.d, p)? {
					op(x + z * self.width, p, coverage);
				}
			}
		}
		Ok(())
	}
	fn indices(&self, x: usize, z: usize) -> impl Iterator<Item = usize> + '_ {
		(0..=self.n).flat_map(move |row| {
			let base = (z * self.n + row) * self.width + x * self.n;
			base..=base + self.n
		})
	}
	fn sculpt(&self, ctx: &Context<'_>, heights: &mut [f32]) -> Result<(), String> {
		let mut deltas = vec![None; heights.len()];
		for (&[x, z], tile) in &ctx.input.sculpt_deltas {
			if x < 0
				|| z < 0 || x as usize >= self.nx
				|| z as usize >= self.nz
				|| tile.len() != (self.n + 1).pow(2)
			{
				return Err(
					"Reconcile hand-sculpted tiles before changing terrain dimensions".into(),
				);
			}
			for (index, &delta) in self.indices(x as usize, z as usize).zip(tile) {
				if !delta.is_finite()
					|| deltas[index].is_some_and(|old: f32| (old - delta).abs() > 0.0001)
				{
					return Err("Conflicting sculpt deltas on a shared terrain edge".into());
				}
				deltas[index] = Some(delta);
			}
		}
		for (height, offset) in heights.iter_mut().zip(deltas) {
			*height += offset.unwrap_or_default();
		}
		Ok(())
	}
}

fn generate_terrain(ctx: &Context<'_>) -> Result<Landscape, String> {
	let terrain_id = ctx
		.input
		.terrain_id
		.as_ref()
		.ok_or("Generated terrain needs an identity")?;
	let g = Grid::new(ctx.recipe);
	let mut heights = vec![0.; g.width * g.depth];
	for &job in ctx.jobs.iter().filter(|j| j.bucket.kind == "mountains") {
		let d = job.d;
		g.each(ctx, job, |i, p, distance| {
			let t = (distance / (d.width * 0.5)).clamp(0., 1.).powf(d.falloff);
			let rough = job.seed.noise(p / d.cluster.max(0.1)) * 2. - 1.;
			heights[i] += d.height * t * t * (3. - 2. * t) * (1. + d.roughness * rough);
		})?;
	}
	let stop = || ctx.cancel.load(Ordering::Relaxed);
	if ctx.recipe.erosion != 0 {
		heights = thermal_erode(
			g.watershed(&heights),
			ThermalErosionSettings {
				talus_degrees: 28.,
				strength: 0.75,
				iterations: ctx.recipe.erosion as u16,
			},
			stop,
		)?;
	}
	// Carve on the shared grid before splitting tiles. Keep hand-sculpted
	// offsets and drainage calculations downstream of river generation.
	for &job in ctx.jobs.iter().filter(|j| j.d.road == "river") {
		g.each(ctx, job, |i, _, distance| {
			let t = (distance / (job.d.width * 0.5)).clamp(0., 1.);
			let bed = -job.d.height * t * (2. - t);
			heights[i] = heights[i].min(bed);
		})?;
	}
	if !ctx.input.sculpt_deltas.is_empty() {
		g.sculpt(ctx, &mut heights)?
	}
	let wet = compute_drainage(g.watershed(&heights), &[], stop)?.moisture;
	let (layers, weights) = paint(ctx, &g, &heights, &wet)?;
	let mut landscape = Landscape {
		tiles: vec![],
		moisture: vec![],
	};
	for z in 0..g.nz {
		for x in 0..g.nx {
			ctx.spend((g.n + 1).pow(2))?;
			let tile = TerrainTile {
				terrain_id: terrain_id.clone(),
				grid: [x as i32, z as i32],
				columns: (g.n + 1) as u32,
				rows: (g.n + 1) as u32,
				cell_size: [g.step; 2],
				layers: layers.clone(),
				heights: g.indices(x, z).map(|i| heights[i]).collect(),
				weights: g.indices(x, z).map(|i| weights[i]).collect(),
				diagonals: vec![0; g.n * g.n].into(),
			};
			tile.validate()?;
			landscape
				.moisture
				.push(g.indices(x, z).map(|i| wet[i]).collect());
			let origin = g.start + Vec2::new(x as f32, z as f32) * ctx.recipe.tile_size;
			landscape.tiles.push(PlacedTile {
				origin: [origin.x, 0., origin.y],
				tile,
			});
		}
	}
	Ok(landscape)
}

fn paint(
	ctx: &Context<'_>,
	g: &Grid,
	heights: &[f32],
	wet: &[f32],
) -> Result<(Vec<AssetId>, Vec<[u8; 4]>), String> {
	let mut layers = Vec::new();
	let mut weights = vec![[255, 0, 0, 0]; heights.len()];
	for kind in ["ground", "paths"] {
		// A path must never paint the entire neutral landscape just because
		// it happens to be its only material. The projected ribbon remains.
		if kind == "paths" && layers.is_empty() {
			continue;
		}
		for &job in ctx.jobs.iter().filter(|j| {
			j.bucket.kind == kind && !j.bucket.entries.is_empty() && j.d.road != "bridge"
		}) {
			let mut indices = HashMap::new();
			for entry in &job.bucket.entries {
				if !job.asset.is_empty() && job.asset != entry.id {
					continue;
				}
				let id = ctx
					.input
					.textures
					.get(&entry.asset)
					.ok_or_else(|| format!("Reconnect texture {}", entry.asset))?;
				let index = if let Some(i) = layers.iter().position(|v| v == id) {
					i
				} else {
					layers.push(id.clone());
					layers.len() - 1
				};
				if index >= 4 {
					return Err(
						"Terrain supports four ground and path textures per connected tile set"
							.into(),
					);
				}
				indices.insert(entry.asset.as_str(), index);
			}
			let d = job.d;
			g.each(ctx, job, |i, p, distance| {
				let adjacent = if i % g.width == g.width - 1 {
					i - 1
				} else {
					i + 1
				};
				let next = if i + g.width >= heights.len() {
					i - g.width
				} else {
					i + g.width
				};
				let normal = Vec3::new(
					heights[i] - heights[adjacent],
					g.step,
					heights[i] - heights[next],
				)
				.normalize();
				let existing = (0..4).max_by_key(|&slot| weights[i][slot]).unwrap();
				let sample = Surface {
					y: heights[i],
					normal,
					moisture: wet[i],
					texture: layers.get(existing),
				};
				if !sample.permits(d, ctx.input) {
					return;
				}
				let fade = if d.transition > 0. {
					d.transition
				} else {
					d.falloff
				};
				let gain = (distance / fade).clamp(0., 1.);
				let retain = 1. - gain * gain * (3. - 2. * gain);
				let mut mix = weights[i].map(|w| f32::from(w) * retain);
				let remainder = if kind == "ground"
					&& job.asset.is_empty()
					&& indices.len() > 1
					&& d.cluster > 0.
				{
					// Blend the same weighted corners on both sides of a tile edge.
					// A small warp breaks the square patches of the placement lattice.
					let q = p / d.cluster.max(0.1);
					let warp = Vec2::new(job.seed.stream(6).noise(q), job.seed.stream(7).noise(q))
						- Vec2::splat(0.5);
					let q = q + warp * 0.6;
					let [x, z] = q.floor().as_ivec2().to_array();
					let t = q - q.floor();
					let t = t * t * (Vec2::splat(3.) - 2. * t);
					for (dx, wx) in [(0, 1. - t.x), (1, t.x)] {
						for (dz, wz) in [(0, 1. - t.y), (1, t.y)] {
							let sample = job.choice(job.seed.cell(x + dx, z + dz)).unwrap();
							mix[indices[sample.asset.as_str()]] += 255. * wx * wz * (1. - retain);
						}
					}
					(0..4).max_by(|&a, &b| mix[a].total_cmp(&mix[b])).unwrap()
				} else {
					let seed = if kind == "ground" {
						let [x, z] = (p / d.cluster.max(0.1)).floor().as_ivec2().to_array();
						job.seed.cell(x, z)
					} else {
						job.seed
					};
					indices[job.choice(seed).unwrap().asset.as_str()]
				};
				// Assign rounding to the painted channel (strongest for blends)
				// so every texel sums to exactly 255.
				let mut left = 255;
				for (k, value) in weights[i].iter_mut().enumerate() {
					if k != remainder {
						*value = mix[k].round() as u8;
						left -= *value;
					}
				}
				weights[i][remainder] = left;
			})?;
		}
	}
	Ok((layers, weights))
}
