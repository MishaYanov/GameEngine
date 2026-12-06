//! Inspect the actual prepared native palettes at a region publication boundary.

use engine_core::{
	EntityKey,
	animation::{AnimationBank, AnimationPose},
	scene_catalog::SceneId,
	simulation_session::PreparedRegionChange,
};
use sha2::{Digest, Sha256};

use crate::scene::Scene;

pub struct RegionAnimationEvidence {
	region: SceneId,
	clip_boundaries: Vec<LoopBoundary>,
}

impl RegionAnimationEvidence {
	pub fn inspect(
		prepared: &PreparedRegionChange,
		live: &Scene,
		candidate: &Scene,
		live_bank: Option<&AnimationBank>,
	) -> Self {
		let ordinary = prepared.animations();
		let attached = prepared.added_entities().iter().filter_map(|entity| {
			let pose = ordinary?.pose(&entity.key)?;
			LoopBoundary::inspect(candidate, &entity.key, pose, true)
		});
		let retired = prepared.retiring_loop_ticks().filter_map(|(key, elapsed)| {
			let pose = live_bank?
				.pose(key)
				.filter(|pose| pose.elapsed_ticks == elapsed)?;
			LoopBoundary::inspect(live, key, pose, false)
		});
		Self {
			region: prepared.scene_id().clone(),
			clip_boundaries: attached.chain(retired).collect(),
		}
	}

	/// Publish diagnostics only after both native and underlying region commits.
	pub fn log(self) {
		for entry in self.clip_boundaries {
			engine_logger::debug!(target: "world_region_animation", "{}", serde_json::json!({
				"scene_id": self.region,
				"entity_key": entry.key,
				"attaching": entry.attaching,
				"elapsed_ticks": entry.elapsed,
				"pose_sha256": entry.pose_sha256,
				"native_pose_sha256": entry.native_pose_sha256,
			}));
		}
	}
}

struct LoopBoundary {
	key: EntityKey,
	attaching: bool,
	elapsed: u64,
	pose_sha256: String,
	native_pose_sha256: String,
}

impl LoopBoundary {
	fn inspect(
		scene: &Scene,
		key: &EntityKey,
		pose: &AnimationPose,
		attaching: bool,
	) -> Option<Self> {
		let instance = scene.get(scene.entity_by_key(key)?)?;
		let pose_sha256 = pose_digest(
			pose.mesh_matrix.to_cols_array().into_iter().chain(
				pose.palette
					.iter()
					.flat_map(|matrix| matrix.to_cols_array()),
			),
		);
		let native_pose_sha256 = pose_digest(
			instance
				.animation_mesh_matrix()
				.to_cols_array()
				.into_iter()
				.chain(instance.animation_palette()?.iter().flatten().copied()),
		);
		Some(Self {
			key: key.clone(),
			attaching,
			elapsed: pose.elapsed_ticks,
			pose_sha256,
			native_pose_sha256,
		})
	}
}

fn pose_digest(values: impl Iterator<Item = f32>) -> String {
	let mut hash = Sha256::new();
	for value in values {
		hash.update(value.to_le_bytes());
	}
	format!("{:x}", hash.finalize())
}
