use super::{
	geometry::{segment_distance, segments},
	landscape::Landscape,
	random::Seed,
	*,
};
use glam::Vec2;
use std::{
	cell::Cell,
	collections::HashSet,
	sync::atomic::{AtomicBool, Ordering},
};

mod lines;
mod placement;
use placement::Candidates;

#[derive(Clone, Copy)]
pub(super) struct Assignment<'a> {
	pub d: &'a Drawing,
	pub bucket: &'a AssetBucket,
	pub asset: &'a str,
	pub layer: usize,
	pub segment: Option<(&'a ControlPoint, &'a ControlPoint)>,
	pub seed: Seed,
	pub base_seed: Seed,
	pub border: bool,
}
impl<'a> Assignment<'a> {
	pub fn coverage(self, pt: Vec2) -> f32 {
		if let Some((a, b)) = self.segment {
			self.d.width * 0.5 - segment_distance(pt, a.xz(), b.xz())
		} else if self.border {
			let mut distance = f32::INFINITY;
			for (a, b) in segments(&self.d.points, true) {
				distance = distance.min(segment_distance(pt, a.xz(), b.xz()));
			}
			self.d.width * 0.5 - distance
		} else {
			self.d.coverage(pt)
		}
	}
	pub fn cost(self) -> usize {
		if self.segment.is_some() {
			1
		} else {
			self.d.edge_count()
		}
	}
	pub fn choice(self, seed: Seed) -> Option<&'a BucketEntry> {
		if self.asset.is_empty() {
			seed.pick(self.bucket, |_| true)
		} else {
			self.bucket.entry(self.asset)
		}
	}
	pub fn stroke(self) -> Vec<Vec2> {
		if let Some((a, b)) = self.segment {
			return vec![a.xz(), b.xz()];
		}
		let mut stroke: Vec<Vec2> = self.d.points.iter().map(ControlPoint::xz).collect();
		if self.border {
			stroke.push(stroke[0]);
		}
		stroke
	}
}

pub(super) struct Context<'a> {
	pub recipe: &'a WorldRecipe,
	pub input: &'a GenerationInput,
	pub jobs: Vec<Assignment<'a>>,
	erasers: Vec<(&'a Drawing, bool)>,
	pub cancel: &'a AtomicBool,
	work: Cell<usize>,
}

impl<'a> Context<'a> {
	fn new(
		recipe: &'a WorldRecipe,
		input: &'a GenerationInput,
		cancel: &'a AtomicBool,
	) -> Result<Self, String> {
		let mut result = Self {
			recipe,
			input,
			jobs: vec![],
			erasers: vec![],
			cancel,
			work: Cell::new(120_000_000),
		};
		for (i, layer) in recipe
			.layers
			.iter()
			.enumerate()
			.filter(|(_, layer)| layer.enabled)
		{
			let mut drawings: Vec<_> = recipe
				.drawings
				.iter()
				.filter(|d| d.layer == layer.id)
				.collect();
			drawings.sort_by_key(|d| &d.id);
			for d in drawings {
				let id = if d.bucket.is_empty() {
					&layer.bucket
				} else {
					&d.bucket
				};
				if d.kind == "erase" {
					result.erasers.push((d, id.is_empty()));
					continue;
				}
				let seed = Seed::drawing(recipe.seed, &d.layer, &d.id);
				let first = &d.points[0];
				let point = d.kind == "point";
				let id = if point && !first.bucket.is_empty() {
					&first.bucket
				} else {
					id
				};
				let entry = if point && !first.asset.is_empty() {
					&first.asset
				} else if point && !first.bucket.is_empty() {
					""
				} else {
					&d.asset
				};
				if !id.is_empty() {
					let bucket = recipe.bucket(id).unwrap();
					let border =
						d.kind == "area" && matches!(bucket.kind.as_str(), "walls" | "paths");
					if !border || d.border.is_empty() {
						result.push(Assignment {
							d,
							bucket,
							layer: i,
							asset: entry,
							segment: None,
							base_seed: seed,
							seed: seed.stream(d.reroll.into()),
							border,
						})?;
					}
					// An area needs no default border to accept one explicit
					// segment. Keep its fill and all other sides unchanged.
					if d.kind == "area" && !border && d.border.is_empty() {
						for (a, b) in segments(&d.points, true)
							.filter(|(p, _)| !p.bucket.is_empty() || !p.asset.is_empty())
						{
							let base_seed = seed.key("border").key(&a.id);
							let seed = base_seed.stream(d.reroll.into()).stream(a.reroll.into());
							result.jobs.push(Assignment {
								d,
								layer: i,
								asset: &a.asset,
								segment: Some((a, b)),
								base_seed,
								seed,
								border: true,
								bucket: if a.bucket.is_empty() {
									bucket
								} else {
									recipe.bucket(&a.bucket).unwrap()
								},
							});
						}
					}
				} else if d.border.is_empty() {
					return Err(format!("Assign a bucket to drawing {}", d.id));
				}
				if !d.border.is_empty() {
					let seed = seed.key("border");
					result.push(Assignment {
						d,
						bucket: recipe.bucket(&d.border).unwrap(),
						asset: "",
						layer: i,
						segment: None,
						seed: seed.stream(d.reroll.into()),
						base_seed: seed,
						border: true,
					})?;
				}
			}
		}
		Ok(result)
	}
	fn push(&mut self, job: Assignment<'a>) -> Result<(), String> {
		let d = job.d;
		if !job.asset.is_empty() && job.bucket.entry(job.asset).is_none() {
			return Err(format!(
				"{} cannot use asset {} in {}",
				d.id, job.asset, job.bucket.id
			));
		}
		if (job.border || d.kind == "line")
			&& (!matches!(job.bucket.kind.as_str(), "mountains" | "ground" | "paths")
				|| d.points
					.iter()
					.any(|p| !p.bucket.is_empty() || !p.asset.is_empty() || p.reroll != 0))
		{
			for (a, b) in segments(&d.points, job.border) {
				let bucket = if a.bucket.is_empty() {
					job.bucket
				} else {
					self.recipe.bucket(&a.bucket).unwrap()
				};
				let entry = if !a.asset.is_empty() {
					&a.asset
				} else if a.bucket.is_empty() {
					job.asset
				} else {
					""
				};
				let base_seed = job.base_seed.key(&a.id);
				let seed = base_seed.stream(d.reroll.into()).stream(a.reroll.into());
				self.jobs.push(Assignment {
					bucket,
					asset: entry,
					segment: Some((a, b)),
					base_seed,
					seed,
					..job
				});
			}
		} else {
			self.jobs.push(job);
		}
		Ok(())
	}
	pub fn spend(&self, amount: usize) -> Result<(), String> {
		if self.cancel.load(Ordering::Relaxed) {
			return Err("World preview cancelled".into());
		}
		self.work.set(self.work.get().checked_sub(amount).ok_or(
			"World preview exceeds the sampling budget. Reduce the extent or complexity of this recipe",
		)?);
		Ok(())
	}
	pub fn erased(&self, d: &Drawing, pt: Vec2) -> Result<bool, String> {
		for (eraser, all) in &self.erasers {
			self.spend(1)?;
			if *all || eraser.layer == d.layer {
				self.spend(eraser.edge_count())?;
				if eraser.coverage(pt) >= 0. {
					return Ok(true);
				}
			}
		}
		Ok(false)
	}
}

/// Evaluate a detached snapshot without opening assets or touching the editor's
/// session. Publication and grouping into reviewed edits are host concerns.
pub fn generate(
	recipe: &WorldRecipe,
	input: &GenerationInput,
	cancel: &AtomicBool,
) -> Result<GenerationPlan, String> {
	if cancel.load(Ordering::Relaxed) {
		return Err("World preview cancelled".into());
	}
	recipe.validate()?;
	let curves = lines::fit_curves(recipe);
	let recipe = curves.as_ref().unwrap_or(recipe);
	let context = Context::new(recipe, input, cancel)?;
	context.spend(1)?;
	let mut plan = GenerationPlan::default();
	let landscape = Landscape::prepare(&context, &mut plan)?;
	let mut candidates = Candidates::new(recipe);
	let mut empty = HashSet::new();
	for &job in &context.jobs {
		context.spend(1)?;
		let kind = job.bucket.kind.as_str();
		if job.bucket.entries.is_empty() {
			if kind != "mountains" && empty.insert(&job.bucket.id) {
				plan.blocked
					.push(format!("Add compatible entries to {}", job.bucket.id));
			}
			continue;
		}
		match kind {
			"ground" => {}
			"paths" => lines::path(&context, &landscape, job, &mut plan)?,
			"walls" if job.segment.is_some() => {
				lines::wall(&context, job, &mut candidates, &mut plan)?
			}
			_ => candidates.scatter(&context, job)?,
		}
	}
	candidates.resolve(&context, &landscape, &mut plan)?;
	if recipe.terrain {
		plan.tiles = landscape.tiles;
	}
	context.spend(1)?;
	Ok(plan)
}
