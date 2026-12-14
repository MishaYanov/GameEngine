use super::{
	geometry::{check_area, segments},
	*,
};
use crate::terrain::MAX_WATERSHED_SAMPLES;
use std::collections::HashSet;

fn identifier(id: &str) -> bool {
	!id.is_empty()
		&& id.len() <= 64
		&& id
			.bytes()
			.all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
}
fn named(id: &str, name: &str) -> Result<(), String> {
	if !identifier(id) || name.len() > 120 || name.chars().any(char::is_control) {
		return Err("Use a 1–64 character identifier (letters, digits, - or _) and a printable name of up to 120 bytes".into());
	}
	Ok(())
}
fn range([a, b]: [f32; 2], min: f32, max: f32) -> bool {
	min <= a && a <= b && b <= max
}
fn texture(asset: &str) -> bool {
	matches!(
		asset,
		"starter:meadow" | "starter:dirt" | "starter:stone" | "starter:sand"
	) || AssetId::new(asset).is_ok()
}
impl AssetBucket {
	pub fn validate(&self) -> Result<(), String> {
		named(&self.id, &self.name)?;
		if !matches!(
			self.kind.as_str(),
			"ground"
				| "grass" | "trees"
				| "rocks" | "mountains"
				| "walls" | "paths"
				| "structures"
				| "custom"
		) {
			return Err(format!("{} has an unknown bucket type", self.id));
		}
		if self.entries.len() > crate::biome::MAX_BIOME_PALETTE_ITEMS {
			return Err(format!("{} exceeds eight entries", self.id));
		}
		let surface = matches!(self.kind.as_str(), "ground" | "paths");
		let mut entries = HashSet::new();
		for e in &self.entries {
			if !identifier(&e.id)
				|| !entries.insert(&e.id)
				|| !(0.000001..=1_000_000.).contains(&e.weight)
				|| !range(e.scale, 0.001, 100.)
				|| !range(e.yaw, -3600., 3600.)
				|| !(0.0..=128.).contains(&e.radius)
				|| !(0.05..=256.).contains(&e.length)
				|| !matches!(e.role.as_str(), "body" | "corner" | "end" | "gate")
			{
				return Err(format!(
					"{} needs distinct entry IDs, positive weight and valid dimensions for {}",
					self.id, e.id
				));
			}
			let catalog = AssetId::new(e.asset.as_str()).is_ok();
			if e.floors != 1
				&& !(e.floors == 2 && e.building().is_some_and(|[w, d]| w >= 6. && d >= 8.))
			{
				return Err(format!(
					"{} needs one floor or two floors with at least 6 m width and 8 m depth for stairs",
					e.id
				));
			}
			if let Some(size) = e.building() {
				if self.kind != "structures"
					|| !size.iter().all(|v| (4.0..=16.).contains(v))
					|| !range(e.scale, 0.9, 2.)
				{
					return Err(format!(
						"{} needs a Structures bucket, width and depth from 4 to 16 m and scale from 0.9 to 2",
						e.id
					));
				}
			} else if e.depth.is_some() {
				return Err(format!("{} supports a depth only for a building", e.id));
			}
			let starter =
				matches!(
					e.asset.as_str(),
					"starter:oak"
						| "starter:pine" | "starter:grass"
						| "starter:flowers"
						| "starter:rock" | "starter:boulder"
						| "starter:wall" | "starter:fence"
						| "starter:gate" | "starter:post"
						| "starter:crate" | "starter:cottage"
						| "starter:workshop"
				);
			let valid = if surface {
				texture(&e.asset)
			} else {
				catalog || starter || e.asset.strip_prefix("layout:").is_some_and(identifier)
			};
			if !valid
				|| e.mesh
					.as_ref()
					.is_some_and(|m| surface || !catalog || AssetId::new(m.as_str()).is_err())
			{
				return Err(format!(
					"Reconnect compatible {} asset {} in {}",
					self.kind, e.id, self.id
				));
			}
		}
		Ok(())
	}

	pub(super) fn entry(&self, id: &str) -> Option<&BucketEntry> {
		self.entries.iter().find(|e| e.id == id)
	}
}
impl WorldRecipe {
	pub(super) fn bucket(&self, id: &str) -> Option<&AssetBucket> {
		self.buckets.iter().find(|b| b.id == id)
	}
	fn assignment(&self, id: &str, asset: &str) -> Result<(), String> {
		if id.is_empty() && asset.is_empty() {
			return Ok(());
		}
		let bucket = self
			.bucket(id)
			.ok_or_else(|| format!("Unknown bucket {id}"))?;
		if !asset.is_empty() && bucket.entry(asset).is_none() {
			return Err(format!("Reconnect entry {asset} in bucket {id}"));
		}
		Ok(())
	}

	pub fn validate(&self) -> Result<(), String> {
		if self.schema_version != 1 {
			return Err("Unsupported World Builder recipe version".into());
		}
		named(&self.id, &self.name)?;
		let [x, z, right, bottom] = self.bounds;
		if !(x < right && z < bottom)
			|| self.bounds.iter().any(|v| v.abs() > 100_000.)
			|| !(0.01..=1024.).contains(&self.grid)
			|| !(0.1..=4096.).contains(&self.tile_size)
			|| self.erosion > u32::from(crate::terrain::MAX_THERMAL_ITERATIONS)
		{
			return Err("Choose ordered world bounds, valid grid spacing, tile size and 0–128 erosion passes".into());
		}
		if self.terrain {
			let counts = [
				(right - x) / self.tile_size,
				(bottom - z) / self.tile_size,
				self.tile_size / self.grid,
			];
			if counts
				.iter()
				.any(|n| n.round() < 1. || n.round() > 1024. || (n - n.round()).abs() > 0.0001)
			{
				return Err(
					"Use whole terrain tiles and 1–1024 equal grid intervals per tile".into(),
				);
			}
			let [cols, rows, n] = counts.map(|v| v.round() as usize);
			if cols * rows > crate::terrain::MAX_WATERSHED_TILES
				|| (n * cols + 1).saturating_mul(n * rows + 1) > MAX_WATERSHED_SAMPLES
			{
				return Err("Terrain exceeds the watershed budget. Reduce the extent or increase the grid size".into());
			}
		}
		if self.buckets.len() > 64
			|| self.layers.len() > 64
			|| self.drawings.len() > 2048
			|| self.pins.len() > 8192
			|| self.drawings.iter().map(Drawing::edge_count).sum::<usize>() > 16384
		{
			return Err("Split this world into at most 64 buckets and layers, 2048 drawings, 16384 points and 8192 pins per recipe".into());
		}
		let mut ids = HashSet::new();
		for b in &self.buckets {
			b.validate()?;
			if !ids.insert(&b.id) {
				return Err("World repeats a bucket ID".into());
			}
		}
		let mut layers = HashMap::new();
		for l in &self.layers {
			named(&l.id, &l.name)?;
			self.assignment(&l.bucket, "")?;
			if layers.insert(&l.id, l).is_some() {
				return Err("World repeats a layer ID".into());
			}
		}
		let mut drawings = HashSet::new();
		for d in &self.drawings {
			if !identifier(&d.id) || !drawings.insert(&d.id) {
				return Err("Use distinct drawing IDs".into());
			}
			let layer = layers
				.get(&d.layer)
				.ok_or_else(|| format!("{} needs a layer", d.id))?;
			let fill = if d.bucket.is_empty() {
				layer.bucket.as_str()
			} else {
				&d.bucket
			};
			self.assignment(fill, &d.asset)?;
			self.assignment(&d.border, "")?;
			if d.road == "river"
				&& (!self.terrain || !(0.2..=4.).contains(&d.height) || d.width < self.grid * 2.)
			{
				return Err(format!(
					"{} needs terrain, a river depth from 0.2 to 4 m and a width of at least two grid cells",
					d.id
				));
			}
			if !d.road.is_empty()
				&& (!matches!(d.road.as_str(), "bridge" | "street" | "river")
					|| d.kind != "line"
					|| (d.road == "bridge" && d.points.len() != 2)
					|| !(2.0..=8.).contains(&d.width)
					|| !self.bucket(fill).is_some_and(|b| b.kind == "paths")
					|| d.points
						.iter()
						.any(|p| !p.bucket.is_empty() && p.bucket != fill))
			{
				return Err(format!(
					"{} needs a 2–8 m wide path. Bridges require two points",
					d.id
				));
			}
			if !(0.25..=40.).contains(&d.width)
				|| !(0.0..=100.).contains(&d.shoulder)
				|| d.flow.is_some_and(|v| !(0.0..=30.).contains(&v))
				|| !(0.0..=16.).contains(&d.density)
				|| !(0.0..=128.).contains(&d.spacing)
				|| !(-1000.0..=1000.).contains(&d.height)
				|| !(0.01..=128.).contains(&d.falloff)
				|| !(0.0..=128.).contains(&d.transition)
				|| !(0.0..=1.).contains(&d.roughness)
				|| !(0.0..=128.).contains(&d.cluster)
				|| !range(d.slope, 0., 90.)
				|| !range(d.elevation, -100_000., 100_000.)
				|| !range(d.moisture, 0., 1.)
				|| (!d.surface.is_empty() && !texture(&d.surface))
			{
				return Err(format!(
					"Check widths, density, elevation and surface filters for {}",
					d.id
				));
			}
			let sizes = match d.kind.as_str() {
				"point" => 1..=1,
				"line" => 2..=128,
				"area" => 3..=128,
				"erase" | "brush" => 1..=512,
				_ => return Err(format!("{} has an unknown drawing tool", d.id)),
			};
			let closed = d.kind == "area";
			if !sizes.contains(&d.points.len())
				|| (!closed && (!d.holes.is_empty() || !d.border.is_empty()))
				|| d.holes.len() > 16
				|| d.holes.iter().any(|h| !(3..=128).contains(&h.len()))
			{
				return Err(format!("Check point count, border and holes for {}", d.id));
			}
			let mut points = HashSet::new();
			let base = if d.border.is_empty() { fill } else { &d.border };
			for ring in std::iter::once(&d.points).chain(&d.holes) {
				for pt in ring {
					if !identifier(&pt.id)
						|| !points.insert(&pt.id)
						|| !(x..=right).contains(&pt.x)
						|| !(z..=bottom).contains(&pt.z)
					{
						return Err(format!(
							"{} needs unique points inside world bounds at {}",
							d.id, pt.id
						));
					}
					self.assignment(
						if pt.bucket.is_empty() {
							base
						} else {
							&pt.bucket
						},
						&pt.asset,
					)?;
				}
				for (a, b) in segments(ring, closed) {
					if a.xz().distance_squared(b.xz()) < 1e-8 {
						return Err(format!("{} has a zero-length segment at {}", d.id, a.id));
					}
				}
			}
			if closed {
				check_area(d)?;
			}
		}
		let mut pins = HashSet::new();
		for p in &self.pins {
			if !drawings.contains(&p.drawing)
				|| p.id.is_empty()
				|| p.id
					.split_once(':')
					.is_none_or(|(owner, slot)| owner != p.drawing || slot.is_empty())
				|| p.id.len() > 256
				|| !p
					.id
					.bytes()
					.all(|b| b.is_ascii_alphanumeric() || b"_-:".contains(&b))
				|| !pins.insert(&p.id)
				|| (!p.entry.is_empty() && !identifier(&p.entry))
				|| p.scale.is_some_and(|v| !(0.001..=100.).contains(&v))
				|| p.yaw.is_some_and(|v| !(-3600.0..=3600.).contains(&v))
				|| p.position.is_some_and(|[a, y, b]| {
					!(x..=right).contains(&a)
						|| !(z..=bottom).contains(&b)
						|| !(-100_000.0..=100_000.).contains(&y)
				}) {
				return Err(
					"Check selected placements, owning drawings and pin coordinates".into(),
				);
			}
		}
		Ok(())
	}
}
