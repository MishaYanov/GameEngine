//! Native review for a cross-cell foliage clearance.
use super::{EditorSnapshotDto, EditorWorkspace};
use runtime::editor::world_edit::{WorldClearDraft, WorldClearPlan};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Deserialize)]
pub struct WorldClearRequest {
	#[serde(flatten)]
	pub draft: WorldClearDraft,
	pub expected_revision: u64,
	pub expected_generation: u64,
}

#[derive(Serialize)]
pub struct WorldClearPreview {
	#[serde(flatten)]
	plan: WorldClearPlan,
	preview_hash: String,
}

impl EditorWorkspace {
	pub(crate) fn preview_world_clear(
		&self,
		request: &WorldClearRequest,
	) -> Result<WorldClearPreview, String> {
		if self.generation != request.expected_generation {
			return Err("The project changed before preparing the clearance preview".into());
		}
		self.check_revision(request.expected_revision)?;
		let plan = self
			.backend
			.session()
			.preview_world_clear(request.expected_revision, &request.draft)?;
		let bytes = serde_json::to_vec(&(
			request.expected_generation,
			request.expected_revision,
			&request.draft,
			&plan,
		))
			.map_err(|error| error.to_string())?;
		Ok(WorldClearPreview {
			plan,
			preview_hash: format!("{:x}", Sha256::digest(&bytes)),
		})
	}

	pub(crate) fn apply_world_clear(
		&mut self,
		request: &WorldClearRequest,
		preview_hash: &str,
	) -> Result<EditorSnapshotDto, String> {
		if preview_hash.len() != 64
			|| self.preview_world_clear(request)?.preview_hash != preview_hash
		{
			return Err(
				"The clearance preview changed. Review the current cells before applying.".into(),
			);
		}
		let receipt = self
			.backend
			.apply_world_clear(request.expected_revision, &request.draft)
			.map_err(|error| error.to_string())?;
		if receipt.changes.topology_changed || receipt.changes.full_resync {
			self.cache_bounds();
		}
		self.backend.snapshot().map_err(|error| error.to_string())
	}
}
