//! Capture immutable scene inputs and publish only a current, validated canopy.
use super::{EditorSnapshotDto, EditorWorkspace, ProjectData, SceneData};
use compiler::world_canopy::CapturedCanopy;
use runtime::{
	assets::project_assets::{load_catalog, prepare_canopy_model, PreparedPrimitive},
	project::WorldCanopySource,
	scene_catalog::SceneId,
};
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, sync::Arc};

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldCanopyRequest {
	pub world: SceneId,
	pub cell: SceneId,
	pub expected_revision: u64,
	pub expected_generation: u64,
}

#[derive(Serialize)]
pub struct CanopyStatus {
	scene_id: SceneId,
	state: &'static str,
	placement_count: usize,
}

pub(crate) struct CanopyInputs {
	root: PathBuf,
	project: Arc<ProjectData>,
	cells: Vec<(SceneId, Arc<SceneData>)>,
}

pub(crate) struct CandidateCanopy {
	source: WorldCanopySource,
	bytes: Option<Vec<u8>>,
}

impl CanopyInputs {
	pub(crate) fn statuses(self) -> Result<Vec<CanopyStatus>, String> {
		let catalog = load_catalog(&self.root)?;
		self.cells
			.iter()
			.map(|(id, scene)| {
				let input = CapturedCanopy::capture(id, scene, &catalog)?;
				let previous = self
					.project
					.world_lods
					.iter()
					.find_map(|lod| lod.canopy.as_ref().filter(|source| source.scene == *id));
				let state =
					previous.map_or("missing", |source| source.status_against(&input.source));
				Ok(CanopyStatus {
					scene_id: id.clone(),
					state,
					placement_count: input.placement_count(),
				})
			})
			.collect()
	}

	pub(crate) fn build(self) -> Result<CandidateCanopy, String> {
		let (id, scene) = self.cells.first().ok_or("Select one registered cell")?;
		let catalog = load_catalog(&self.root)?;
		let input = CapturedCanopy::capture(id, scene, &catalog)?;
		let bytes = input.glb()?;
		Ok(CandidateCanopy {
			source: input.source,
			bytes,
		})
	}
}

impl EditorWorkspace {
	pub(crate) fn check_canopy_workspace(
		&self,
		generation: u64,
		revision: u64,
	) -> Result<(), String> {
		if self.generation != generation {
			return Err("The project changed before the canopy completed".into());
		}
		self.check_revision(revision)
	}

	pub(crate) fn capture_canopies(
		&self,
		world: &SceneId,
		only: Option<&SceneId>,
	) -> Result<CanopyInputs, String> {
		let session = self.backend.session();
		let project = session.project_document();
		let mut cells = project
			.regions_for(world)
			.filter(|region| only.is_none_or(|id| id == &region.scene))
			.map(|region| {
				session
					.scene_document(&region.scene)
					.map(|data| (region.scene.clone(), data))
			})
			.collect::<Result<Vec<_>, _>>()?;
		cells.sort_by(|(a, _), (b, _)| a.as_str().cmp(b.as_str()));
		Ok(CanopyInputs {
			root: self.asset_root.clone(),
			project,
			cells,
		})
	}

	pub(crate) fn apply_canopy_candidate(
		&mut self,
		request: &WorldCanopyRequest,
		candidate: CandidateCanopy,
	) -> Result<EditorSnapshotDto, String> {
		self.check_canopy_workspace(request.expected_generation, request.expected_revision)?;
		let session = self.backend.session();
		session.check_canopy_scope(request.expected_revision, &request.world, &request.cell)?;
		let scene = session.scene_document(&request.cell)?;
		let catalog = load_catalog(&self.asset_root)?;
		let current = CapturedCanopy::capture(&request.cell, &scene, &catalog)?;
		if current.source != candidate.source {
			return Err("A foliage model or placement changed. Rebuild the cell again.".into());
		}
		let prepared = candidate
			.bytes
			.as_deref()
			.map(|bytes| prepare_canopy_model(&self.asset_root, bytes))
			.transpose()?;
		if let Some(prepared) = &prepared {
			let asset = match prepared {
				PreparedPrimitive::Existing(asset) => asset,
				PreparedPrimitive::New(change) => change.asset(),
			};
			self.validate_asset_destination(&asset.path)?;
		}
		let apply = |asset: Option<&runtime::asset_catalog::PersistentAsset>| {
			self.backend
				.apply_world_canopy(
					request.expected_revision,
					&request.world,
					candidate.source,
					asset,
				)
				.map_err(|error| error.to_string())
		};
		match prepared {
			Some(PreparedPrimitive::Existing(asset)) => apply(Some(&asset))?,
			Some(PreparedPrimitive::New(change)) => {
				change.publish_new_with(|asset| apply(Some(asset)))?
			}
			None => apply(None)?,
		};
		self.scene_warming.invalidate_assets();
		self.cache_bounds();
		self.backend.snapshot().map_err(|error| error.to_string())
	}
}
