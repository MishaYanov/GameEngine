//! Native asset validation and review tokens for deterministic foliage edits.

use super::{documents::resolve_existing, EditorSnapshotDto, EditorWorkspace};
use runtime::{
	asset_catalog::AssetCatalog,
	assets::project_assets::load_catalog,
	editor::foliage::{FoliageDraft, FoliagePlan},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, Deserialize)]
pub struct FoliageRequest {
	#[serde(flatten)]
	pub draft: FoliageDraft,
	pub expected_revision: u64,
	pub expected_generation: u64,
}

#[derive(Serialize)]
pub struct FoliagePreview {
	#[serde(flatten)]
	pub(super) plan: FoliagePlan,
	preview_hash: String,
}

impl EditorWorkspace {
	pub(crate) fn preview_foliage(
		&self,
		request: &FoliageRequest,
	) -> Result<FoliagePreview, String> {
		if self.generation != request.expected_generation {
			return Err("The project changed before preparing the foliage preview".into());
		}
		self.check_revision(request.expected_revision)?;
		let palette = request.draft.paint_assets()?;
		let catalog = if palette.is_empty() {
			AssetCatalog::default()
		} else {
			load_catalog(&self.asset_root)?
		};
		let plan = self.backend.session().preview_foliage(
			request.expected_revision,
			&request.draft,
			&catalog,
		)?;
		if !plan.placements.is_empty() {
			let project = self.backend.session().project();
			if let Some(cell) = project
				.world_regions
				.iter()
				.find(|cell| cell.scene == request.draft.scene_id)
			{
				let trails = self.world_trail_recipes(&cell.world)?;
				if trails.iter().any(|(_, trail)| {
					plan.placements
						.iter()
						.any(|plant| trail.is_clearance_point(plant.position))
				}) {
					return Err("The stroke crosses an authored trail clearance. Move the brush or reduce its radius".into());
				}
			}
		}
		let mut assets = Vec::with_capacity(palette.len());
		for item in palette {
			let record = catalog
				.by_id(&item.asset_id)
				.ok_or("A foliage model was removed")?;
			let file = resolve_existing(&self.asset_root, &record.path)?;
			let metadata = file.metadata().map_err(|error| error.to_string())?;
			if !metadata.is_file() || metadata.len() != record.bytes {
				return Err(format!(
					"Foliage model '{}' changed on disk. Reimport it first",
					record.path
				));
			}
			assets.push((record, metadata.modified().ok()));
		}
		let source = serde_json::to_vec(&(
			request.expected_generation,
			request.expected_revision,
			&request.draft,
			&assets,
			&plan,
		))
			.map_err(|error| error.to_string())?;
		Ok(FoliagePreview {
			plan,
			preview_hash: format!("{:x}", Sha256::digest(&source)),
		})
	}

	pub(crate) fn apply_foliage(
		&mut self,
		request: &FoliageRequest,
		preview_hash: &str,
	) -> Result<EditorSnapshotDto, String> {
		let receipt = self.apply_foliage_receipt(request, preview_hash)?;
		if receipt.changes.topology_changed || receipt.changes.full_resync {
			self.cache_bounds();
		}
		self.backend.snapshot().map_err(|error| error.to_string())
	}

	pub(super) fn review_foliage(
		&self,
		request: &FoliageRequest,
		preview_hash: &str,
	) -> Result<FoliagePreview, String> {
		if preview_hash.len() != 64 {
			return Err("Review the current foliage preview before applying".into());
		}
		let preview = self.preview_foliage(request)?;
		if preview.preview_hash != preview_hash {
			return Err(
				"The foliage preview changed. Review the refreshed positions before applying"
					.into(),
			);
		}
		Ok(preview)
	}

	pub(super) fn apply_foliage_receipt(
		&mut self,
		request: &FoliageRequest,
		preview_hash: &str,
	) -> Result<runtime::CommandReceipt, String> {
		let preview = self.review_foliage(request, preview_hash)?;
		self.backend
			.apply_foliage(request.expected_revision, preview.plan)
			.map_err(|error| error.to_string())
	}
}
