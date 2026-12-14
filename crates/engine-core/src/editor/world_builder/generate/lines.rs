//! Ground-projected paths and length-constrained wall sockets.
use super::*;
use crate::{
	editor::trail::{self, TrailDraft},
	scene_catalog::SceneId,
};

/// Pass one interpolated centreline to surface paint, clearance and GLB
/// generation. Keep short turns and explicit segment boundaries exact.
pub(super) fn fit_curves(recipe: &WorldRecipe) -> Option<WorldRecipe> {
	let mut copy = None;
	for (index, d) in recipe.drawings.iter().enumerate() {
		if d.kind != "line"
			|| d.points.len() < 3
			|| d.points.len() > 64
			|| d.points
				.iter()
				.any(|p| !p.asset.is_empty() || !p.bucket.is_empty() || p.reroll != 0)
		{
			continue;
		}
		let layer = recipe.layers.iter().find(|l| l.id == d.layer)?;
		let id = if d.bucket.is_empty() {
			&layer.bucket
		} else {
			&d.bucket
		};
		if !layer.enabled || !recipe.bucket(id).is_some_and(|b| b.kind == "paths") {
			continue;
		}
		let mut points = vec![];
		let [x, z, x1, z1] = recipe.bounds;
		let steps = (127 / (d.points.len() - 1)).min(6);
		for (i, (a, b)) in segments(&d.points, false).enumerate() {
			let (p, q) = (a.xz(), b.xz());
			let before = d.points[i.saturating_sub(1)].xz();
			let after = d.points[(i + 2).min(d.points.len() - 1)].xz();
			let n = ((p.distance(q) / 1.25) as usize).clamp(1, steps);
			points.push(a.clone());
			// Hermite interpolation with tangents limited by segment length.
			let u = (q - before).normalize_or_zero() * p.distance(q);
			let v = (after - p).normalize_or_zero() * p.distance(q);
			for step in 1..n {
				let t = step as f32 / n as f32;
				let pt = p.lerp(q, t * t * (3. - 2. * t)) + (u * (1. - t) - v * t) * (t * (1. - t));
				if !(x..=x1).contains(&pt.x)
					|| !(z..=z1).contains(&pt.y)
					|| pt.distance(points.last().unwrap().xz()) < 0.5
					|| pt.distance(q) < 0.5
				{
					continue;
				}
				points.push(ControlPoint {
					id: format!("curve-{i}-{step}"),
					x: pt.x,
					z: pt.y,
					..Default::default()
				});
			}
		}
		points.push(d.points.last().unwrap().clone());
		copy.get_or_insert_with(|| recipe.clone()).drawings[index].points = points;
	}
	copy
}

pub(super) fn path(
	ctx: &Context<'_>,
	land: &Landscape,
	job: Assignment<'_>,
	plan: &mut GenerationPlan,
) -> Result<(), String> {
	let d = job.d;
	let stroke = job.stroke();
	if stroke.len() < 2 {
		return Err(format!("{} needs at least two trail points", d.id));
	}
	let asset = job.choice(job.seed).ok_or("Choose a path surface")?;
	let road = if d.road.is_empty() || d.road == "river" {
		None
	} else {
		Some(road_section(ctx, land, d, &stroke)?)
	};
	let mut sections = Vec::new();
	if road.is_some()
		|| !ctx
			.erasers
			.iter()
			.any(|(mask, all)| *all || mask.layer == d.layer)
	{
		sections.push(stroke);
	} else {
		let mut current = vec![];
		let mut cut = false;
		let mut remaining = 128 * 127usize;
		for edge in stroke.windows(2) {
			let delta = edge[1] - edge[0];
			let steps = (delta.length() / 0.5).floor().max(1.) as usize;
			remaining = remaining
				.checked_sub(steps)
				.ok_or("Split the path into shorter sections before erasing")?;
			ctx.spend(steps)?;
			for i in 0..=steps {
				let pt = edge[0] + delta * (i as f32 / steps as f32);
				if ctx.erased(d, pt)? {
					cut = true;
					if current.len() > 1 {
						sections.push(std::mem::take(&mut current));
					}
					current.clear();
				} else if current.last().is_none_or(|p: &Vec2| p.distance(pt) >= 0.5) {
					current.push(pt);
				}
			}
		}
		// A mask elsewhere must not change the original river banks, split
		// an untouched trail into new assets or change its identity.
		if !cut {
			sections.push(stroke);
		} else if current.len() > 1 {
			sections.push(current);
		}
	}
	// Long eraser cuts can require more samples than one TrailDraft permits.
	// Split with a shared endpoint so the reviewed ribbon has no missing edge.
	let sections = sections.into_iter().flat_map(|section| {
		let mut parts = vec![];
		for start in (0..section.len() - 1).step_by(127) {
			parts.push(section[start..(start + 128).min(section.len())].to_vec());
		}
		parts
	});
	for (k, section) in sections.enumerate() {
		if plan.trails.len() + plan.rivers.len() >= 128 {
			return Err("Use at most 128 projected trails in one world".into());
		}
		let mut drawing = d.id.clone();
		if let Some((p, _)) = job.segment {
			drawing.push_str(&format!(":{}", p.id));
		}
		if k > 0 {
			drawing.push_str(&format!(":{k}"));
		}
		if d.road == "river" {
			use crate::water::{RiverPoint, WaterRecipe, WaterShape};
			let points = section
				.iter()
				.map(|p| RiverPoint {
					position: [p.x, -0.01, p.y],
					width: d.width,
					speed: d.flow.unwrap_or(1.2),
				})
				.collect();
			let water = WaterRecipe {
				schema_version: 1,
				shape: WaterShape::River { points },
				color_linear: [0.035, 0.23, 0.29],
				opacity: 0.78,
				surface_pattern: None,
			};
			ctx.spend(water.geometry_work()? as usize)?;
			water
				.geometry_cancellable(|| ctx.cancel.load(Ordering::Relaxed))
				.map_err(|e| format!("{}: {e}", d.id))?
				.ok_or("World preview cancelled")?;
			plan.rivers.push(ProjectedRiver {
				id: drawing,
				drawing: d.id.clone(),
				water,
			});
			continue;
		}
		let mut draft = TrailDraft {
			world_id: SceneId::new(&ctx.input.world)?,
			object_key: None,
			name: format!("Trail {}", d.id),
			points: section.iter().map(|p| [p.x, 0., p.y]).collect(),
			width_metres: d.width,
			foliage_clearance_metres: (d.shoulder + d.road_margin()).min(100.),
		};
		draft.validate()?;
		let mut height = |p: Vec2| {
			if let Some(road) = &road {
				// The textured surface sits just above the rigid bridge deck.
				if road.bridge {
					return Ok(road.center[1]);
				}
			}
			land.surface(ctx, p)?.map(|s| s.y).ok_or_else(|| {
				format!(
					"No supporting ground for {} near {:.2}, {:.2}",
					d.id, p.x, p.y
				)
			})
		};
		for point in &mut draft.points {
			point[1] = height(Vec2::new(point[0], point[2]))?;
		}
		let ribbon = trail::ribbon(&draft, &section, &mut height)?;
		plan.trails.push(ProjectedTrail {
			id: drawing,
			drawing: d.id.clone(),
			asset: asset.asset.clone(),
			glb: ribbon.glb(&draft)?,
			section: road.clone(),
		});
	}
	Ok(())
}

/// Join adjacent edges once so projection and the sidewalk mesh use the same corners.
fn road_rows(d: &Drawing, stroke: &[Vec2]) -> Result<Vec<[Vec2; 5]>, String> {
	let inner = d.width * 0.5;
	let outer = inner + d.road_margin();
	let mut rows = Vec::with_capacity(stroke.len());
	let mut side = (stroke[1] - stroke[0]).normalize().perp();
	for (i, &p) in stroke.iter().enumerate() {
		let next = stroke
			.get(i + 1)
			.map_or(side, |&q| (q - p).normalize().perp());
		let miter = (side + next).normalize_or_zero();
		let dot = miter.dot(side);
		if dot < 0.6 {
			return Err(format!("Smooth the sharp bend in {}", d.id));
		}
		rows.push([-outer, -inner, 0., inner, outer].map(|offset| p + miter * (offset / dot)));
		side = next;
	}
	Ok(rows)
}

fn road_section(
	ctx: &Context<'_>,
	land: &Landscape,
	d: &Drawing,
	stroke: &[Vec2],
) -> Result<RoadSection, String> {
	let (a, b) = (stroke[0], stroke[1]);
	let bridge = d.road == "bridge";
	let edge = b - a;
	let length: f32 = stroke.windows(2).map(|w| w[0].distance(w[1])).sum();
	let max = if bridge { 24. } else { 128. };
	if !(2.0..=max).contains(&length) {
		return Err(format!("{} needs a road from 2 to {max} m", d.id));
	}
	let rows = road_rows(d, stroke)?;
	let mut low = f32::INFINITY;
	let mut high = f32::NEG_INFINITY;
	let mut peak = f32::NEG_INFINITY;
	for pair in rows.windows(2) {
		let (from, to) = (pair[0], pair[1]);
		let direction = to[2] - from[2];
		let mut span = direction.length();
		for i in [0, 4] {
			let edge = to[i] - from[i];
			// The inside of a short, wide turn can fold even at a gentle angle.
			if edge.dot(direction) <= 0. {
				return Err(format!("Widen the turn or narrow the road in {}", d.id));
			}
			span = span.max(edge.length());
		}
		let steps = (span * 2.).ceil().max(1.) as usize;
		for i in 0..=steps {
			for (start, end) in from.into_iter().zip(to) {
				let p = start.lerp(end, i as f32 / steps as f32);
				if ctx.erased(d, p)? {
					return Err(format!(
						"{} intersects an erase mask. Shorten the road or move the mask",
						d.id
					));
				}
				let support = !bridge || i == 0 || i == steps;
				let Some(surface) = land.surface(ctx, p)? else {
					if support {
						return Err(format!(
							"{} needs solid ground beneath both ends and the full sidewalk width",
							d.id
						));
					}
					continue;
				};
				peak = peak.max(surface.y);
				if support {
					low = low.min(surface.y);
					high = high.max(surface.y);
				}
			}
		}
	}
	if high - low > 0.12 || peak > high + 0.08 {
		return Err(format!(
			"{} needs level sidewalks or bridge banks within 12 cm and a clear span",
			d.id
		));
	}
	let sidewalks = if rows.len() > 2 {
		rows.into_iter()
			.map(|[a, b, _, c, d]| [a, b, c, d].map(|p| [p.x, high + 0.1, p.y]))
			.collect()
	} else {
		Vec::new()
	};
	let center = (a + b) * 0.5;
	Ok(RoadSection {
		bridge,
		center: [center.x, high + if bridge { 0.13 } else { 0.10 }, center.y],
		yaw: -edge.y.atan2(edge.x),
		length,
		width: d.width,
		sidewalks,
	})
}

pub(super) fn wall<'a>(
	ctx: &Context<'a>,
	job: Assignment<'a>,
	candidates: &mut Candidates<'a>,
	plan: &mut GenerationPlan,
) -> Result<(), String> {
	let (a, b) = job.segment.unwrap();
	let edge = b.xz() - a.xz();
	let length = edge.length();
	let direction = edge.normalize();
	let yaw = -edge.y.atan2(edge.x).to_degrees();
	let id = format!("{}:{}", job.d.id, a.id);
	let specific = job.bucket.entry(job.asset);
	if let Some(entry) = specific.filter(|e| e.role != "body") {
		if entry.length > length + 0.001 {
			plan.blocked.push(format!("{id} cannot fit {}", entry.id));
			return Ok(());
		}
		let flank = (length - entry.length) * 0.5;
		candidates.push(
			job,
			format!("{id}:0"),
			a.xz() + edge * 0.5,
			Some(yaw),
			Some(entry),
		)?;
		if flank > 0.001 {
			let mut group = Modules {
				ctx,
				job: Assignment { asset: "", ..job },
				candidates,
				plan,
				direction,
				yaw,
				slot: 1,
				id: &id,
			};
			group.fit(a.xz(), flank)?;
			group.fit(b.xz() - direction * flank, flank)?;
		}
	} else {
		Modules {
			ctx,
			job,
			candidates,
			plan,
			direction,
			yaw,
			slot: 0,
			id: &id,
		}
		.fit(a.xz(), length)?;
	}
	let points = &job.d.points;
	let i = points.iter().position(|p| p.id == a.id).unwrap();
	let start = i == 0 && !job.border;
	let prev = points[(i + points.len() - 1) % points.len()].xz();
	let corner = !start && (a.xz() - prev).normalize().dot(direction) < 0.9999;
	if start || corner {
		let role = if start { "end" } else { "corner" };
		if let Some(entry) = job.seed.pick(job.bucket, |e| e.role == role) {
			candidates.push(job, format!("{id}:{role}"), a.xz(), Some(yaw), Some(entry))?;
		}
	}
	if !job.border
		&& i + 2 == points.len()
		&& let Some(entry) = job.seed.pick(job.bucket, |e| e.role == "end")
	{
		candidates.push(job, format!("{id}:last"), b.xz(), Some(yaw), Some(entry))?;
	}
	Ok(())
}

struct Modules<'a, 'b> {
	ctx: &'b Context<'a>,
	job: Assignment<'a>,
	candidates: &'b mut Candidates<'a>,
	plan: &'b mut GenerationPlan,
	direction: Vec2,
	yaw: f32,
	slot: usize,
	id: &'b str,
}
fn millimetres(metres: f32) -> usize {
	(metres * 1000.).round() as usize
}
fn gcd(mut a: usize, mut b: usize) -> usize {
	while b != 0 {
		(a, b) = (b, a % b);
	}
	a
}
impl Modules<'_, '_> {
	fn fit(&mut self, start: Vec2, length: f32) -> Result<(), String> {
		let valid = |e: &BucketEntry| {
			e.role == "body" && (self.job.asset.is_empty() || e.id == self.job.asset)
		};
		let sizes: Vec<_> = self
			.job
			.bucket
			.entries
			.iter()
			.filter(|e| valid(e))
			.map(|e| millimetres(e.length))
			.collect();
		if sizes.is_empty() {
			self.plan
				.blocked
				.push(format!("{} needs a straight section", self.id));
			return Ok(());
		}
		// Only choose lengths that leave a packable suffix. This avoids a
		// random pick stranding an otherwise exactly fillable piece of wall.
		let unit = sizes.iter().copied().reduce(gcd).unwrap();
		let max = millimetres(length) / unit;
		if max > 2_000_000 {
			return Err("Split long wall segments or use compatible module lengths".into());
		}
		self.ctx.spend(max * sizes.len())?;
		let mut reachable = vec![false; max + 1];
		reachable[0] = true;
		for i in 1..=max {
			if i % 4096 == 0 {
				self.ctx.spend(1)?;
			}
			reachable[i] = sizes
				.iter()
				.any(|size| i >= size / unit && reachable[i - size / unit]);
		}
		let mut left = reachable.iter().rposition(|&ok| ok).unwrap();
		let gap = length - (left * unit) as f32 / 1000.;
		if gap > 0.001 {
			self.plan
				.warnings
				.push(format!("{} has an unmatched gap of {:.3} m", self.id, gap));
		}
		let mut offset = 0.;
		while left > 0 {
			let key = format!("{}:{}", self.id, self.slot);
			let seed = self.job.seed.stream(self.slot as u64).stream(
				self.candidates
					.pins
					.get(key.as_str())
					.map_or(0, |p| u64::from(p.reroll)),
			);
			let entry = seed
				.pick(self.job.bucket, |e| {
					let required = millimetres(e.length) / unit;
					valid(e) && required <= left && reachable[left - required]
				})
				.ok_or("Wall socket no longer fits this module")?;
			self.candidates.push(
				self.job,
				key,
				start + self.direction * (offset + entry.length * 0.5),
				Some(self.yaw),
				Some(entry),
			)?;
			left -= millimetres(entry.length) / unit;
			offset += entry.length;
			self.slot += 1;
		}
		Ok(())
	}
}
