//! External sources explicitly selected by the user for this workspace.
use runtime::{asset_catalog::AssetId, assets::project_assets::ReviewedStaticGlbPack};
use std::{
	collections::HashMap,
	path::{Path, PathBuf},
};

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub(crate) enum AssetSourceKind {
	Glb,
	Wav,
	SkyPng,
	ParticlePng,
}

#[derive(Default)]
pub(crate) struct AssetSources {
	selected: HashMap<AssetSourceKind, PathBuf>,
	glb_pack: Vec<PathBuf>,
	pending_glb_review: Option<AssetId>,
	approved_glb_review: Option<ApprovedGlbReview>,
	approved_reimports: Option<(AssetId, u64, Vec<ReviewedGlbReimport>)>,
	applying_reimport: Option<AssetId>,
	reimport_retry: Option<GlbReimportRetry>,
}

pub(crate) struct GlbReimportSource {
	pub(crate) path: PathBuf,
	pub(crate) asset_id: Option<AssetId>,
}

struct GlbReimportRetry {
	id: AssetId,
	sources: Vec<(PathBuf, AssetId)>,
}

pub(crate) struct ReviewedGlbReimport {
	pub(crate) asset_id: AssetId,
	pub(crate) source: PathBuf,
	pub(crate) asset_fingerprint: String,
	pub(crate) source_fingerprint: String,
	pub(crate) destination: String,
}

struct ApprovedGlbReview {
	id: AssetId,
	revision: u64,
	plan: ReviewedStaticGlbPack,
}

impl AssetSources {
	pub(crate) fn select(&mut self, kind: AssetSourceKind, path: PathBuf) {
		self.selected.insert(kind, path);
	}

	pub(crate) fn require(&self, kind: AssetSourceKind, requested: &Path) -> Result<(), String> {
		if self
			.selected
			.get(&kind)
			.is_some_and(|path| path == requested)
		{
			Ok(())
		} else {
			Err("Choose the source file in this project's file picker".into())
		}
	}

	pub(crate) fn select_glb_pack(&mut self, paths: Vec<PathBuf>) {
		self.glb_pack = paths;
		self.pending_glb_review = None;
		self.approved_glb_review = None;
		self.approved_reimports = None;
		self.applying_reimport = None;
		self.reimport_retry = None;
	}

	pub(crate) fn begin_glb_review(&mut self) -> Result<(AssetId, Vec<PathBuf>), String> {
		let id = self.start_glb_review()?;
		Ok((id, self.glb_pack.clone()))
	}

	pub(crate) fn begin_glb_reimport_review(
		&mut self,
		retry_id: Option<&AssetId>,
	) -> Result<(AssetId, Vec<GlbReimportSource>), String> {
		let sources = match (retry_id, &self.reimport_retry) {
			(Some(id), Some(retry)) if &retry.id == id => retry.sources.iter()
				.map(|(path, asset_id)| GlbReimportSource {
					path: path.clone(),
					asset_id: Some(asset_id.clone()),
				})
				.collect(),
			(None, None) => self.glb_pack.iter().cloned()
				.map(|path| GlbReimportSource { path, asset_id: None })
				.collect(),
			(None, Some(_)) => return Err("Review the failed and skipped files or choose a new GLB pack.".into()),
			_ => return Err("The reimport recovery expired. Choose the remaining GLBs again.".into()),
		};
		Ok((self.start_glb_review()?, sources))
	}

	fn start_glb_review(&mut self) -> Result<AssetId, String> {
		if self.applying_reimport.is_some() {
			return Err("Wait for the current GLB reimport to finish.".into());
		}
		if self.glb_pack.is_empty() {
			return Err("Choose the GLB pack files in this project's file picker".into());
		}
		let id = AssetId::generate();
		self.approved_glb_review = None;
		self.approved_reimports = None;
		self.pending_glb_review = Some(id.clone());
		Ok(id)
	}

	pub(crate) fn require_glb_reimport_source(&self, id: &AssetId, source: &Path) -> Result<(), String> {
		if self.applying_reimport.as_ref() != Some(id) || !self.glb_pack.iter().any(|selected| selected == source) {
			return Err("The source is no longer selected in this project's GLB picker".into());
		}
		Ok(())
	}

	pub(crate) fn finish_reimport_review(
		&mut self,
		id: AssetId,
		revision: u64,
		reimports: Vec<ReviewedGlbReimport>,
	) -> Result<Option<String>, String> {
		if self.pending_glb_review.as_ref() != Some(&id) {
			return Err("The selected pack changed during review".into());
		}
		self.pending_glb_review = None;
		if reimports.is_empty() {
			return Ok(None);
		}
		let token = id.as_str().to_owned();
		self.approved_reimports = Some((id, revision, reimports));
		Ok(Some(token))
	}

	pub(crate) fn take_reimport_review(
		&mut self,
		id: &AssetId,
		revision: u64,
	) -> Result<Vec<ReviewedGlbReimport>, String> {
		if !self.approved_reimports.as_ref().is_some_and(|(expected, at, _)| {
			expected == id && *at == revision
		}) {
			return Err("The reimport review is missing, stale, or already used".into());
		}
		let (_, _, reimports) = self.approved_reimports
			.take()
			.ok_or("The reimport review is no longer available")?;
		self.applying_reimport = Some(id.clone());
		self.reimport_retry = None;
		Ok(reimports)
	}

	pub(crate) fn finish_glb_reimport(
		&mut self,
		id: &AssetId,
		sources: Vec<(PathBuf, AssetId)>,
	) -> Option<String> {
		if self.applying_reimport.as_ref() != Some(id) {
			return None;
		}
		self.applying_reimport = None;
		if sources.is_empty() {
			return None;
		}
		let id = AssetId::generate();
		let token = id.as_str().to_owned();
		self.reimport_retry = Some(GlbReimportRetry { id, sources });
		Some(token)
	}

	pub(crate) fn finish_glb_review(
		&mut self,
		id: AssetId,
		revision: u64,
		plan: Option<ReviewedStaticGlbPack>,
	) -> Result<Option<String>, String> {
		if self.pending_glb_review.as_ref() != Some(&id) {
			return Err("The selected pack changed during review".into());
		}
		self.pending_glb_review = None;
		self.approved_glb_review = plan.map(|plan| ApprovedGlbReview { id, revision, plan });
		Ok(self
			.approved_glb_review
			.as_ref()
			.map(|review| review.id.as_str().into()))
	}

	pub(crate) fn take_glb_review(
		&mut self,
		id: &AssetId,
		revision: u64,
	) -> Result<ReviewedStaticGlbPack, String> {
		if !self
			.approved_glb_review
			.as_ref()
			.is_some_and(|review| &review.id == id && review.revision == revision)
		{
			return Err("The GLB pack review is missing, stale, or already used".into());
		}
		self.approved_glb_review
			.take()
			.map(|review| review.plan)
			.ok_or_else(|| "The GLB pack review is no longer available".into())
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn reviewed(source: PathBuf, asset_id: AssetId) -> ReviewedGlbReimport {
		ReviewedGlbReimport {
			asset_id,
			source,
			asset_fingerprint: "asset".into(),
			source_fingerprint: "source".into(),
			destination: "model.glb".into(),
		}
	}

	#[test]
	fn retry_uses_only_unfinished_assets_and_keeps_rejected_reviews_recoverable() {
		let mut selected = AssetSources::default();
		let complete = PathBuf::from("complete.glb");
		let pending = PathBuf::from("pending.glb");
		let target = AssetId::generate();
		selected.select_glb_pack(vec![complete.clone(), pending.clone()]);
		let (first, picked) = selected.begin_glb_reimport_review(None).unwrap();
		assert_eq!(picked.len(), 2);
		selected.finish_reimport_review(first.clone(), 5, vec![
			reviewed(complete.clone(), AssetId::generate()), reviewed(pending.clone(), target.clone()),
		]).unwrap();
		selected.take_reimport_review(&first, 5).unwrap();
		assert!(selected.begin_glb_reimport_review(None).is_err());
		assert!(selected.require_glb_reimport_source(&first, &complete).is_ok());
		let retry = selected.finish_glb_reimport(&first, vec![(pending.clone(), target.clone())]).unwrap();
		let retry = AssetId::new(retry).unwrap();
		assert!(selected.begin_glb_reimport_review(None).is_err());
		assert!(selected.begin_glb_reimport_review(Some(&AssetId::generate())).is_err());

		let (review, sources) = selected.begin_glb_reimport_review(Some(&retry)).unwrap();
		assert_eq!(sources.len(), 1);
		assert_eq!(sources[0].path, pending);
		assert_eq!(sources[0].asset_id.as_ref(), Some(&target));
		assert!(selected.finish_reimport_review(review, 8, vec![]).unwrap().is_none());
		let (fresh, _) = selected.begin_glb_reimport_review(Some(&retry)).unwrap();
		selected.finish_reimport_review(fresh.clone(), 9, vec![reviewed(pending, target)]).unwrap();
		assert!(selected.take_reimport_review(&fresh, 8).is_err());
		assert_eq!(selected.take_reimport_review(&fresh, 9).unwrap().len(), 1);
		assert!(selected.finish_glb_reimport(&fresh, vec![]).is_none());
		assert!(selected.begin_glb_reimport_review(Some(&retry)).is_err());
		selected.select_glb_pack(vec![complete]);
		assert_eq!(selected.begin_glb_reimport_review(None).unwrap().1.len(), 1);
	}

	#[test]
	fn a_new_picker_prevents_an_older_batch_from_creating_recovery_state() {
		let mut selected = AssetSources::default();
		let original = PathBuf::from("original.glb");
		let target = AssetId::generate();
		selected.select_glb_pack(vec![original.clone()]);
		let (review, _) = selected.begin_glb_reimport_review(None).unwrap();
		selected.finish_reimport_review(review.clone(), 1, vec![reviewed(original.clone(), target.clone())]).unwrap();
		selected.take_reimport_review(&review, 1).unwrap();
		selected.select_glb_pack(vec![original.clone()]);
		assert!(selected.require_glb_reimport_source(&review, &original).is_err());
		assert!(selected.finish_glb_reimport(&review, vec![(original, target)]).is_none());
		assert!(selected.begin_glb_reimport_review(None).is_ok());
	}
}
