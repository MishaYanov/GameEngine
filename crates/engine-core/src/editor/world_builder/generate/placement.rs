//! Stable candidate generation, pin precedence, spacing and ownership.
use super::*;
use glam::vec2;

pub(super) struct Candidates<'a> {
	pending: Vec<Candidate<'a>>,
	pub(super) pins: HashMap<&'a str, &'a Pin>,
	detached: Vec<(Vec2, f32)>,
}

struct Candidate<'a> {
	job: Assignment<'a>,
	id: String,
	point: Vec2,
	entry: &'a BucketEntry,
	seed: Seed,
	heading: Option<f32>,
	fixed: bool,
	pinned_y: Option<f32>,
	pin: Option<&'a Pin>,
}
impl Candidate<'_> {
	fn stage(&self) -> u8 {
		match self.job.bucket.kind.as_str() {
			"walls" => 0,
			"grass" => 3,
			"trees" | "rocks" | "mountains" => 2,
			_ => 1,
		}
	}

	/// Front doors face local +Z. An explicit angle range or pin takes precedence.
	fn yaw(&self, ctx: &Context<'_>, paths: &[&Assignment<'_>]) -> Result<f32, String> {
		if let Some(angle) = self
			.heading
			.or_else(|| self.pin.filter(|p| p.fixed).and_then(|p| p.yaw))
		{
			return Ok(angle);
		}
		if self.entry.building().is_some() && self.entry.yaw == [0., 360.] {
			let mut best = f32::INFINITY;
			let mut facing = 0.;
			for trail in paths.iter().filter(|j| j.d.road != "river") {
				ctx.spend(trail.cost())?;
				for edge in trail.stroke().windows(2) {
					let v = edge[1] - edge[0];
					let t = (self.point - edge[0]).dot(v) / v.length_squared().max(1e-8);
					let nearest = edge[0] + t.clamp(0., 1.) * v;
					let delta = nearest - self.point;
					if delta.length_squared() < best && !ctx.erased(trail.d, nearest)? {
						best = delta.length_squared();
						facing = delta.x.atan2(delta.y).to_degrees();
					}
				}
			}
			return Ok(facing);
		}
		Ok(self.seed.between(4, self.entry.yaw))
	}
}

struct Footprint<'a> {
	drawing: &'a str,
	centre: Vec2,
	axis: Vec2,
	radius: f32,
	separation: f32,
	wall: bool,
}

impl Footprint<'_> {
	fn hits_path(&self, trail: Assignment<'_>, clear: f32) -> bool {
		if self.axis == Vec2::ZERO {
			return trail.coverage(self.centre) > -clear;
		}
		let a = self.centre - self.axis;
		let b = self.centre + self.axis;
		let intersects = |(start, end): (&ControlPoint, &ControlPoint)| {
			let c = start.xz();
			let d = end.xz();
			let radius = trail.d.width * 0.5 + clear;
			super::super::geometry::crosses(a.as_dvec2(), b.as_dvec2(), c.as_dvec2(), d.as_dvec2())
				|| self
					.gap(c)
					.min(self.gap(d))
					.min(segment_distance(a, c, d))
					.min(segment_distance(b, c, d))
					< radius
		};
		if let Some(edge) = trail.segment {
			intersects(edge)
		} else {
			segments(&trail.d.points, trail.border).any(intersects)
		}
	}
	fn gap(&self, p: Vec2) -> f32 {
		if self.axis == Vec2::ZERO {
			self.centre.distance(p)
		} else {
			segment_distance(p, self.centre - self.axis, self.centre + self.axis)
		}
	}

	fn collides(&self, other: &Self) -> bool {
		if self.wall && other.wall {
			// Neighbouring drawings can share a socket. Do not discard
			// alternate sections of a Game Builder wall drawn cell by cell.
			let a = [self.centre - self.axis, self.centre + self.axis];
			let b = [other.centre - other.axis, other.centre + other.axis];
			for end in a {
				if b.iter().any(|&point| end.distance_squared(point) < 1e-6)
					&& self.centre.distance_squared(other.centre) > 1e-6
					&& (self.centre - end)
						.normalize_or_zero()
						.dot((other.centre - end).normalize_or_zero())
						< 0.99999
				{
					return false;
				}
			}
			if self.drawing == other.drawing {
				return false;
			}
		}
		let spacing = if self.drawing == other.drawing {
			self.separation.max(other.separation)
		} else {
			0.
		};
		let minimum = spacing.max(self.radius + other.radius);
		if self.axis == Vec2::ZERO {
			return other.gap(self.centre) < minimum;
		}
		if other.axis == Vec2::ZERO {
			return self.gap(other.centre) < minimum;
		}
		let a = self.centre - self.axis;
		let b = self.centre + self.axis;
		let c = other.centre - other.axis;
		let d = other.centre + other.axis;
		super::super::geometry::crosses(a.as_dvec2(), b.as_dvec2(), c.as_dvec2(), d.as_dvec2())
			|| self
				.gap(c)
				.min(self.gap(d))
				.min(other.gap(a))
				.min(other.gap(b))
				< minimum
	}

	fn protected(&self, [x, z, x1, z1]: [f32; 4]) -> bool {
		let min = vec2(x, z) - Vec2::splat(self.radius);
		let max = vec2(x1, z1) + Vec2::splat(self.radius);
		if self.centre.cmpge(min).all() && self.centre.cmple(max).all() {
			return true;
		}
		if self.axis == Vec2::ZERO {
			return false;
		}
		let a = self.centre - self.axis;
		let b = self.centre + self.axis;
		let corners = [min, vec2(max.x, min.y), max, vec2(min.x, max.y)];
		(0..4).any(|i| {
			super::super::geometry::crosses(
				a.as_dvec2(),
				b.as_dvec2(),
				corners[i].as_dvec2(),
				corners[(i + 1) % 4].as_dvec2(),
			)
		})
	}
}

/// Index expanded footprints in world coordinates so spacing across tile and
/// cell boundaries costs local neighbour checks rather than all prior objects.
#[derive(Default)]
struct Occupancy<'a> {
	shapes: Vec<Footprint<'a>>,
	cells: HashMap<[i32; 2], Vec<usize>>,
	broad: Vec<usize>,
}

impl<'a> Occupancy<'a> {
	fn try_place(&mut self, ctx: &Context<'_>, shape: Footprint<'a>) -> Result<bool, String> {
		let extent = shape.axis.abs() + Vec2::splat(shape.radius.max(shape.separation * 0.5));
		let [x0, z0] = ((shape.centre - extent) / 4.).floor().as_ivec2().to_array();
		let [x1, z1] = ((shape.centre + extent) / 4.).floor().as_ivec2().to_array();
		let cells = || (x0..=x1).flat_map(|x| (z0..=z1).map(move |z| [x, z]));
		let next = self.shapes.len();
		if i64::from(x1 - x0 + 1) * i64::from(z1 - z0 + 1) > 64 {
			ctx.spend(self.shapes.len())?;
			if self.shapes.iter().any(|old| shape.collides(old)) {
				return Ok(false);
			}
			self.broad.push(next);
		} else {
			ctx.spend(self.broad.len())?;
			if self.broad.iter().any(|&i| shape.collides(&self.shapes[i])) {
				return Ok(false);
			}
			for pos in cells() {
				let Some(prior) = self.cells.get(&pos) else {
					continue;
				};
				ctx.spend(prior.len())?;
				if prior.iter().any(|&i| shape.collides(&self.shapes[i])) {
					return Ok(false);
				}
			}
			for pos in cells() {
				self.cells.entry(pos).or_default().push(next);
			}
		}
		self.shapes.push(shape);
		Ok(true)
	}
}

impl<'a> Candidates<'a> {
	pub fn new(recipe: &'a WorldRecipe) -> Self {
		Self {
			pending: vec![],
			pins: recipe.pins.iter().map(|p| (p.id.as_str(), p)).collect(),
			detached: vec![],
		}
	}

	pub fn push(
		&mut self,
		job: Assignment<'a>,
		id: String,
		point: Vec2,
		heading: Option<f32>,
		entry: Option<&'a BucketEntry>,
	) -> Result<(), String> {
		if self.pending.len() >= 32_768 {
			return Err("Preview exceeds 32,768 candidate locations. Split the drawing or reduce its density".into());
		}
		let pin = self.pins.remove(id.as_str());
		if pin.is_some_and(|p| p.drawing != job.d.id) {
			return Err("A placement pin belongs to another drawing".into());
		}
		let fixed = pin.is_some_and(|p| p.fixed);
		let stable = if job.segment.is_some() {
			job.base_seed.stream(0).stream(0)
		} else {
			job.base_seed.stream(0)
		};
		let seed = if fixed { stable } else { job.seed }
			.key(&id)
			.stream(pin.map_or(0, |p| p.reroll.into()));
		let selected = if let Some(pin) = pin.filter(|p| !p.entry.is_empty()) {
			let chosen = job.bucket.entry(&pin.entry).ok_or_else(|| {
				format!("Reconnect fixed entry {} in {}", pin.entry, job.bucket.id)
			})?;
			if job.bucket.kind == "walls"
				&& entry.is_some_and(|old| (old.length - chosen.length).abs() > 0.001)
			{
				return Err(format!("{} cannot fit the selected wall slot", chosen.id));
			}
			chosen
		} else {
			entry
				.or_else(|| job.choice(seed))
				.ok_or("Choose a compatible bucket entry")?
		};
		let position = pin.and_then(|p| p.position);
		let point = position.map_or(point, |[x, _, z]| vec2(x, z));
		if pin.is_some_and(|p| p.detached) {
			self.detached.push((
				point,
				selected.footprint_radius()
					* pin.and_then(|p| p.scale).unwrap_or(selected.scale[1]),
			));
			return Ok(());
		}
		self.pending.push(Candidate {
			job,
			id,
			point,
			entry: selected,
			seed,
			heading,
			fixed,
			pinned_y: position.map(|p| p[1]),
			pin,
		});
		Ok(())
	}

	pub fn scatter(&mut self, ctx: &Context<'a>, job: Assignment<'a>) -> Result<(), String> {
		let d = job.d;
		if d.kind == "point" {
			return self.push(job, format!("{}:point", d.id), d.points[0].xz(), None, None);
		}
		if d.density == 0. {
			return Ok(());
		}
		if (job.border || d.kind == "line") && job.bucket.kind != "mountains" {
			let pitch = d.spacing.max(1. / (d.density * d.width));
			let mut scatter = |a: &'a ControlPoint, b: &'a ControlPoint| -> Result<(), String> {
				let edge = b.xz() - a.xz();
				let count = (edge.length() / pitch).floor().max(1.) as usize;
				ctx.spend(count)?;
				for i in 0..count {
					let distance = if count == 1 {
						edge.length() * 0.5
					} else {
						(i as f32 + 0.5) * pitch
					};
					let pt = a.xz() + edge.normalize() * distance;
					self.push(
						Assignment {
							segment: Some((a, b)),
							..job
						},
						format!("{}:{}:{i}", d.id, a.id),
						pt,
						None,
						None,
					)?;
				}
				Ok(())
			};
			if let Some((a, b)) = job.segment {
				scatter(a, b)?;
			} else {
				for (a, b) in segments(&d.points, job.border) {
					scatter(a, b)?;
				}
			}
			return Ok(());
		}
		// Anchor cells in world coordinates. Bounds edits do not shift the lattice.
		let step = d.density.sqrt().recip();
		let (lo, hi) = d.bounds();
		let [x0, z0] = (lo / step).floor().as_ivec2().to_array();
		let [x1, z1] = (hi / step).ceil().as_ivec2().to_array();
		let work = (x1 - x0) as usize * (z1 - z0) as usize;
		ctx.spend(work.saturating_mul(job.cost()))?;
		let [xmin, zmin, xmax, zmax] = ctx.recipe.bounds;
		for z in z0..z1 {
			ctx.spend(1)?;
			for x in x0..x1 {
				let seed = job.seed.cell(x, z);
				let pt = (vec2(x as f32, z as f32) + vec2(seed.unit(2), seed.unit(3))) * step;
				if !(xmin..=xmax).contains(&pt.x)
					|| !(zmin..=zmax).contains(&pt.y)
					|| job.coverage(pt) < 0.
				{
					continue;
				}
				let id = if let Some((segment, _)) = job.segment {
					format!("{}:{}:fill:{x}:{z}", d.id, segment.id)
				} else {
					format!("{}:fill:{x}:{z}", d.id)
				};
				if job.bucket.kind == "grass"
					&& d.cluster > 0.
					&& !self.pins.contains_key(id.as_str())
				{
					let patch = job.seed.noise(pt / d.cluster.max(0.01));
					let probability = ((patch - 0.23) * 2.35).clamp(0., 1.);
					if seed.unit(4) > probability {
						continue;
					}
				}
				self.push(job, id, pt, None, None)?;
			}
		}
		Ok(())
	}

	pub fn resolve(
		mut self,
		ctx: &Context<'a>,
		land: &Landscape,
		plan: &mut GenerationPlan,
	) -> Result<(), String> {
		// A changed density or edited outline may no longer sample a pinned
		// lattice location. Keep an explicitly placed, still-compatible pin.
		for pin in &ctx.recipe.pins {
			if !self.pins.contains_key(pin.id.as_str()) || !pin.fixed {
				continue;
			}
			if let Some([x, _, z]) = pin.position {
				if let Some(&job) = ctx.jobs.iter().find(|job| {
					job.d.id == pin.drawing
						&& !matches!(job.bucket.kind.as_str(), "paths" | "ground")
						&& (job.segment.is_none()
							|| job
								.segment
								.is_some_and(|(p, _)| pin.id.split(':').nth(1) == Some(&p.id)))
						&& (pin.entry.is_empty() || job.bucket.entry(&pin.entry).is_some())
				}) {
					self.push(job, pin.id.clone(), vec2(x, z), None, None)?;
				} else if ctx.jobs.iter().any(|job| job.d.id == pin.drawing) && !pin.detached {
					plan.blocked
						.push(format!("{} no longer matches its segment or asset", pin.id));
				}
			}
		}
		self.pending.sort_by(|a, b| {
			let key = |c: &Candidate<'a>| {
				(
					!c.fixed,
					c.stage(),
					c.job.layer,
					c.job.d.id.as_str(),
					c.seed.0,
				)
			};
			key(a).cmp(&key(b)).then_with(|| a.id.cmp(&b.id))
		});
		let paths: Vec<_> = ctx
			.jobs
			.iter()
			.filter(|j| j.bucket.kind == "paths")
			.collect();
		let mut occupied = Occupancy::default();
		let mut reasons = std::collections::BTreeMap::new();
		for c in self.pending {
			if ctx.input.protected_ids.contains(&c.id) {
				continue;
			}
			let d = c.job.d;
			let wall = c.job.bucket.kind == "walls";
			let gate = wall && c.entry.role == "gate";
			let fixed = c.pin.filter(|p| p.fixed);
			let yaw = c.yaw(ctx, &paths)?;
			let scale = if c.heading.is_some() {
				1.
			} else {
				fixed
					.and_then(|p| p.scale)
					.unwrap_or_else(|| c.seed.between(5, c.entry.scale))
			};
			let radius = (c.entry.footprint_radius() * scale).max(0.005);
			let axis = if wall && matches!(c.entry.role.as_str(), "body" | "gate") {
				Vec2::from_angle(-yaw.to_radians()) * (c.entry.length / 2.)
			} else {
				Vec2::ZERO
			};
			let shape = Footprint {
				drawing: &d.id,
				centre: c.point,
				radius,
				axis,
				separation: d.spacing,
				wall,
			};
			let mut skip = |reason: &'static str| {
				plan.skipped += 1;
				if c.fixed || (d.kind == "point" && reason != "erased") {
					plan.blocked.push(format!("{} — {reason}", c.id));
				} else {
					*reasons.entry((&d.id, reason)).or_insert(0usize) += 1;
				}
			};
			if !c.fixed && d.kind == "area" && d.transition > 0. && !c.job.border {
				ctx.spend(c.job.cost())?;
				let t = (c.job.coverage(c.point) / d.transition).clamp(0., 1.);
				if c.seed.unit(97) >= t * t * (3. - 2. * t) {
					plan.skipped += 1;
					continue;
				}
			}
			if ctx.erased(d, c.point)? {
				skip("erased");
				continue;
			}
			let Some(surface) = land.surface(ctx, c.point)? else {
				skip("no supporting ground");
				continue;
			};
			if !surface.permits(d, ctx.input) {
				skip("outside surface filters");
				continue;
			}
			if let Some([width, depth]) = c.entry.building() {
				// Keep the floor grounded along all four walls. The small foundation
				// extends down 20 cm and the threshold sits 10 cm above grade.
				let x = Vec2::from_angle(-yaw.to_radians()) * (width * scale * 0.5);
				let z = x.perp() * (depth / width);
				let mut supported = (0.9..=2.).contains(&scale);
				for offset in [x + z, x - z, -x + z, -x - z, x, -x, z, -z] {
					let p = c.point + offset;
					if (d.kind == "area" && !c.job.border && c.job.coverage(p) < 0.)
						|| ctx.erased(d, p)?
						|| !land.surface(ctx, p)?.is_some_and(|s| {
							(s.y - c.pinned_y.unwrap_or(surface.y)).abs() <= 0.08 * scale
						}) {
						supported = false;
						break;
					}
				}
				if !supported {
					skip("building needs a level footprint inside the lot and scale from 0.9 to 2");
					continue;
				}
			}
			if axis != Vec2::ZERO {
				let from = land.surface(ctx, c.point - axis)?;
				let to = land.surface(ctx, c.point + axis)?;
				if let Some((a, b)) = from.zip(to) {
					let incline = (a.y - b.y).abs().atan2(c.entry.length).to_degrees();
					if incline > d.slope[1] {
						skip("wall incline exceeds limit");
						continue;
					}
				} else {
					skip("wall end unsupported");
					continue;
				}
			}
			ctx.spend(ctx.input.exclusions.len() + self.detached.len() + ctx.input.spawns.len())?;
			if ctx.input.spawns.iter().any(|&origin| {
				let spawn = Vec2::from(origin);
				if gate {
					// Reserve the pillars, not the traversable opening beneath
					// the lintel. A standard player has a 35cm clearance radius.
					let pillar = axis.normalize_or_zero() * (axis.length() - 0.14).max(0.);
					[c.point - pillar, c.point + pillar]
						.into_iter()
						.any(|p| spawn.distance(p) < 0.6)
				} else {
					shape.gap(spawn) < radius + 1.25
				}
			}) {
				skip("reserved spawn");
				continue;
			}
			if ctx.input.exclusions.iter().any(|&r| shape.protected(r))
				|| self
					.detached
					.iter()
					.any(|&(pt, r)| shape.gap(pt) < r + radius)
			{
				skip("overlaps protected object");
				continue;
			}
			let mut path = false;
			for trail in &paths {
				if gate && trail.d.road.is_empty() {
					continue;
				}
				ctx.spend(trail.cost())?;
				let clear = trail.d.shoulder + trail.d.road_margin() + radius;
				if shape.hits_path(**trail, clear) && !ctx.erased(trail.d, c.point)? {
					path = true;
					break;
				}
			}
			if path {
				skip("path clearance");
				continue;
			}
			if !occupied.try_place(ctx, shape)? {
				skip("overlap or spacing");
				continue;
			}
			let y = c.pinned_y.unwrap_or(surface.y);
			plan.placements.push(Placement {
				id: c.id,
				drawing: d.id.clone(),
				segment: c
					.job
					.segment
					.map_or_else(String::new, |(a, _)| a.id.clone()),
				bucket: c.job.bucket.id.clone(),
				entry: c.entry.id.clone(),
				position: [c.point.x, y, c.point.y],
				normal: surface.normal.to_array(),
				scale,
				yaw,
			});
		}
		for ((drawing, reason), count) in reasons {
			plan.warnings
				.push(format!("{drawing} skipped {count} — {reason}"));
		}
		Ok(())
	}
}
