//! Stable portable seeds. The candidate lattice, palette selection, scale,
//! orientation and jitter use separate streams and no project IDs.
use super::{AssetBucket, BucketEntry};
use glam::Vec2;
use sha2::{Digest, Sha256};

#[derive(Clone, Copy)]
pub(super) struct Seed(pub u64);
impl Seed {
	pub fn drawing(seed: u32, layer: &str, drawing: &str) -> Self {
		let digest = Sha256::new()
			.chain_update(seed.to_le_bytes())
			.chain_update(layer)
			.chain_update([0])
			.chain_update(drawing)
			.finalize();
		Self(u64::from_le_bytes(digest[..8].try_into().unwrap()))
	}
	pub fn key(self, key: &str) -> Self {
		key.bytes().fold(self, |seed, b| seed.stream(u64::from(b)))
	}
	/// SplitMix64's finalizer with an independently indexed state.
	pub fn stream(self, index: u64) -> Self {
		let x = self
			.0
			.wrapping_add(index.wrapping_add(1).wrapping_mul(0x9e3779b97f4a7c15));
		let x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
		let x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
		Self(x ^ (x >> 31))
	}
	pub fn cell(self, x: i32, z: i32) -> Self {
		self.stream((x as u32 as u64) << 32 | (z as u32 as u64))
	}
	pub fn unit(self, index: u64) -> f32 {
		(self.stream(index).0 >> 40) as f32 / 16777216.
	}
	pub fn between(self, index: u64, [low, high]: [f32; 2]) -> f32 {
		low + (high - low) * self.unit(index)
	}
	pub fn noise(self, p: Vec2) -> f32 {
		let [x, z] = p.floor().as_ivec2().to_array();
		let t = p - p.floor();
		let t = t * t * (Vec2::splat(3.) - 2. * t);
		let a = self.cell(x, z).unit(0) * (1. - t.x) + self.cell(x + 1, z).unit(0) * t.x;
		let b = self.cell(x, z + 1).unit(0) * (1. - t.x) + self.cell(x + 1, z + 1).unit(0) * t.x;
		a * (1. - t.y) + b * t.y
	}
	pub fn pick(
		self,
		bucket: &AssetBucket,
		filter: impl Fn(&BucketEntry) -> bool,
	) -> Option<&BucketEntry> {
		let items = || bucket.entries.iter().filter(|item| filter(item));
		let total = items().map(|e| e.weight).sum::<f32>();
		let mut residual = total * self.unit(1);
		let mut last = None;
		for e in items() {
			residual -= e.weight;
			if residual < 0. {
				return Some(e);
			}
			last = Some(e);
		}
		last
	}
}
