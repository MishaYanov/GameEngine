//! Revision-scoped watershed computation, preview, and immutable publication.

#[path = "watershed/overlay.rs"]
mod overlay;

use std::{
	collections::HashMap,
	path::PathBuf,
	sync::{
		atomic::{AtomicBool, Ordering},
		Arc, Mutex,
	},
};

use bridge::{editor::EditorSnapshotDto, terrain_asset::prepare_scene};
use renderer::{EditorLine, EditorVisuals};
use runtime::{
	asset_catalog::{AssetId, PersistentAsset},
	assets::project_assets::{prepare_drainage_revision, prepare_terrain_revisions},
	editor::TerrainTileRevision,
	scene_catalog::SceneId,
	terrain::{
		compute_drainage, thermal_erode, DrainageAsset, DrainageDirection, DrainageField,
		DrainageLayout, DrainageSource, ThermalErosionSettings, WatershedTileChange,
		WatershedTiles, MAX_DRAINAGE_OUTLETS,
	},
	EntityKey, SceneData,
};
use serde::{de, Deserialize, Serialize};

use super::{terrain::validate_candidate, EditorWorkspace};

static WORKER: Mutex<()> = Mutex::new(());

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WatershedPreviewRequest {
	scene_id: SceneId,
	expected_generation: u64,
	expected_revision: u64,
	terrain_key: EntityKey,
	erosion: Option<ThermalErosionSettings>,
	#[serde(deserialize_with = "read_outlets")]
	outlets: Vec<[u32; 2]>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WatershedDraftRequest {
	scene_id: SceneId,
	expected_generation: u64,
	expected_revision: u64,
	draft_id: AssetId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WatershedCancelRequest {
	scene_id: SceneId,
	expected_generation: u64,
	expected_revision: u64,
	draft_id: Option<AssetId>,
}

#[derive(Clone, Serialize)]
pub struct WatershedPreview {
	draft_id: AssetId,
	columns: u32,
	rows: u32,
	changed_tiles: usize,
	sinks: usize,
	max_accumulation: u32,
	discharged: u64,
}

pub(super) struct WatershedJob {
	id: AssetId,
	scene: SceneId,
	generation: u64,
	revision: u64,
	cancelled: Arc<AtomicBool>,
	draft: Option<WatershedDraft>,
}

impl WatershedJob {
	fn check_current(&self, workspace: &EditorWorkspace) -> Result<(), String> {
		workspace.check_terrain_scope(self.generation, &self.scene, self.revision)?;
		if workspace.terrain_brush.is_some() || workspace.water_preview.is_some() {
			return Err(
				"Finish the current terrain or water preview before reviewing watershed data"
					.into(),
			);
		}
		Ok(())
	}
}

impl Drop for WatershedJob {
	fn drop(&mut self) {
		self.cancelled.store(true, Ordering::Release);
	}
}

pub(crate) struct WatershedWork {
	id: AssetId,
	root: PathBuf,
	document: Arc<SceneData>,
	request: WatershedPreviewRequest,
	cancelled: Arc<AtomicBool>,
}

impl WatershedWork {
	pub(crate) fn id(&self) -> &AssetId {
		&self.id
	}

	pub(crate) fn prepare(self) -> Result<WatershedDraft, String> {
		let cancelled = || self.cancelled.load(Ordering::Acquire);
		if cancelled() {
			return Err("Watershed preview was cancelled".into());
		}
		let _slot = WORKER
			.try_lock()
			.map_err(|_| "A watershed calculation is already running")?;
		let mut tiles = prepare_scene(&self.root, &self.document)?;
		let identity = tiles
			.iter()
			.find(|record| record.entity_key == self.request.terrain_key)
			.map(|record| record.tile.terrain_id.clone())
			.ok_or("The selected terrain is outside the current Scene")?;
		tiles.retain(|record| record.tile.terrain_id == identity);
		tiles.sort_unstable_by_key(|record| [record.tile.grid[1], record.tile.grid[0]]);
		if cancelled() {
			return Err("Watershed preview was cancelled".into());
		}
		let mosaic = WatershedTiles::new(
			tiles
				.iter()
				.map(|record| (record.asset.id.clone(), Arc::clone(&record.tile)))
				.collect(),
		)?;
		let grid = mosaic.grid();
		let erosion = self.request.erosion;
		let outlets = self.request.outlets;
		let heights = erosion
			.map(|settings| thermal_erode(grid, settings, cancelled))
			.transpose()?;
		let field = compute_drainage(
			runtime::terrain::WatershedGrid {
				heights: heights.as_deref().unwrap_or(grid.heights),
				..grid
			},
			&outlets,
			cancelled,
		)?;
		let changes = heights
			.as_deref()
			.map(|heights| mosaic.changed_tiles(heights))
			.transpose()?
			.unwrap_or_default();
		let origin = tiles
			.first()
			.ok_or("Watershed has no terrain tiles")?
			.position;
		let mut lines = overlay::flow_lines(grid, &field, origin, &outlets);
		if let Some(heights) = &heights {
			overlay::append_erosion_deltas(&mut lines, grid, heights, origin);
		}
		let summary = WatershedPreview::from_field(&self.id, &field, changes.len());
		if cancelled() {
			return Err("Watershed preview was cancelled".into());
		}
		Ok(WatershedDraft {
			layout: mosaic.drainage_layout(),
			sources: tiles
				.into_iter()
				.map(|tile| (tile.entity_key, tile.asset))
				.collect(),
			erosion,
			outlets,
			field,
			changes,
			lines,
			summary,
		})
	}
}

pub(crate) struct WatershedDraft {
	layout: DrainageLayout,
	sources: Vec<(EntityKey, PersistentAsset)>,
	erosion: Option<ThermalErosionSettings>,
	outlets: Vec<[u32; 2]>,
	field: DrainageField,
	changes: Vec<WatershedTileChange>,
	lines: Vec<EditorLine>,
	summary: WatershedPreview,
}

impl WatershedPreview {
	fn from_field(id: &AssetId, field: &DrainageField, changed_tiles: usize) -> Self {
		let mut sinks = 0;
		let mut maximum = 0;
		let mut discharged = 0;
		for (&direction, &count) in field.directions.iter().zip(&field.accumulation) {
			maximum = maximum.max(count);
			match direction {
				DrainageDirection::Sink => sinks += 1,
				DrainageDirection::Outlet => discharged += u64::from(count),
				_ => {}
			}
		}
		Self {
			draft_id: id.clone(),
			columns: field.columns,
			rows: field.rows,
			changed_tiles,
			sinks,
			max_accumulation: maximum,
			discharged,
		}
	}
}

impl WatershedDraft {
	fn drainage(
		&self,
		changed: &HashMap<AssetId, PersistentAsset>,
	) -> Result<DrainageAsset, String> {
		let sources = self
			.sources
			.iter()
			.map(|(_, source)| {
				let current = changed.get(&source.id).unwrap_or(source);
				DrainageSource::new(current.id.clone(), &current.fingerprint)
			})
			.collect::<Result<Vec<_>, _>>()?;
		DrainageAsset::new(
			self.layout.clone(),
			sources,
			self.erosion,
			self.outlets.clone(),
			self.field.clone(),
		)
	}
}

impl EditorWorkspace {
	pub(crate) fn capture_watershed(
		&mut self,
		request: WatershedPreviewRequest,
	) -> Result<WatershedWork, String> {
		self.check_terrain_scope(
			request.expected_generation,
			&request.scene_id,
			request.expected_revision,
		)?;
		if self.terrain_brush.is_some() || self.water_preview.is_some() {
			return Err(
				"Finish the current terrain or water preview before computing watershed data"
					.into(),
			);
		}
		if self
			.watershed
			.as_ref()
			.is_some_and(|job| job.draft.is_none() && job.check_current(self).is_ok())
		{
			return Err("A watershed calculation is already running".into());
		}
		let document = self.backend.session().authored_document();
		if !document.entities.iter().any(|entity| {
			entity.key == request.terrain_key
				&& entity.active
				&& entity
					.terrain_tile
					.as_ref()
					.is_some_and(|tile| tile.enabled)
		}) {
			return Err("Select an active Terrain Tile before computing watershed data".into());
		}
		let id = AssetId::generate();
		let cancelled = Arc::new(AtomicBool::new(false));
		self.watershed = Some(WatershedJob {
			id: id.clone(),
			scene: request.scene_id.clone(),
			generation: request.expected_generation,
			revision: request.expected_revision,
			cancelled: Arc::clone(&cancelled),
			draft: None,
		});
		Ok(WatershedWork {
			id,
			root: self.asset_root.clone(),
			document,
			request,
			cancelled,
		})
	}

	pub(crate) fn finish_watershed(
		&mut self,
		id: &AssetId,
		outcome: Result<WatershedDraft, String>,
	) -> Result<WatershedPreview, String> {
		self.discard_stale_watershed();
		if self.watershed.as_ref().is_none_or(|job| &job.id != id) {
			return Err("Watershed preview belongs to a previous Scene or was cancelled".into());
		}
		match outcome {
			Ok(draft) => {
				let summary = draft.summary.clone();
				self.watershed
					.as_mut()
					.expect("matched watershed job")
					.draft = Some(draft);
				Ok(summary)
			}
			Err(error) => {
				self.watershed = None;
				Err(error)
			}
		}
	}

	fn current_watershed(&self, request: &WatershedDraftRequest) -> Result<&WatershedJob, String> {
		let job = self
			.watershed
			.as_ref()
			.filter(|job| {
				job.id == request.draft_id
					&& job.scene == request.scene_id
					&& job.generation == request.expected_generation
					&& job.revision == request.expected_revision
			})
			.ok_or("Watershed preview expired")?;
		job.check_current(self)?;
		Ok(job)
	}

	pub(crate) fn cancel_watershed(
		&mut self,
		request: WatershedCancelRequest,
	) -> Result<(), String> {
		let job = self
			.watershed
			.as_ref()
			.filter(|job| {
				job.scene == request.scene_id
					&& job.generation == request.expected_generation
					&& job.revision == request.expected_revision
					&& request
						.draft_id
						.as_ref()
						.map_or_else(|| job.draft.is_none(), |id| &job.id == id)
			})
			.ok_or("Watershed preview expired")?;
		job.check_current(self)?;
		self.cancel_active_watershed();
		Ok(())
	}

	pub(crate) fn has_watershed_preview(&self) -> bool {
		self.watershed
			.as_ref()
			.is_some_and(|job| job.check_current(self).is_ok())
	}

	pub(crate) fn cancel_active_watershed(&mut self) -> bool {
		self.watershed.take().is_some()
	}

	pub(crate) fn discard_stale_watershed(&mut self) -> bool {
		let stale = self
			.watershed
			.as_ref()
			.is_some_and(|job| job.check_current(self).is_err());
		if stale {
			self.watershed = None;
		}
		stale
	}

	pub(crate) fn append_watershed_overlay(&self, visuals: &mut EditorVisuals, dpi: f64) {
		let Some(draft) = self
			.watershed
			.as_ref()
			.filter(|job| job.check_current(self).is_ok())
			.and_then(|job| job.draft.as_ref())
		else {
			return;
		};
		overlay::append(&draft.lines, visuals, dpi);
	}

	pub(crate) fn commit_watershed(
		&mut self,
		request: WatershedDraftRequest,
	) -> Result<EditorSnapshotDto, String> {
		let draft = self
			.current_watershed(&request)?
			.draft
			.as_ref()
			.ok_or("Watershed calculation is still running")?;
		let current = prepare_scene(
			&self.asset_root,
			&self.backend.session().authored_document(),
		)?;
		let current_by_key: HashMap<_, _> = current
			.iter()
			.map(|tile| (&tile.entity_key, &tile.asset))
			.collect();
		if draft
			.sources
			.iter()
			.any(|(key, source)| current_by_key.get(key) != Some(&source))
		{
			return Err("Terrain asset revisions changed after the watershed preview".into());
		}
		if draft.changes.is_empty() {
			let drainage = draft.drainage(&HashMap::new())?;
			prepare_drainage_revision(&self.asset_root, &drainage)?.publish()?;
		} else {
			let source_keys: HashMap<_, _> = draft
				.sources
				.iter()
				.map(|(key, source)| (&source.id, key))
				.collect();
			let tiles: Vec<_> = draft
				.changes
				.iter()
				.map(|change| change.tile.clone())
				.collect();
			let mut prepared = prepare_terrain_revisions(&self.asset_root, &tiles)?;
			let pending: Vec<_> = prepared.entries().cloned().zip(tiles).collect();
			let mut revisions = Vec::with_capacity(pending.len());
			let mut changed = HashMap::with_capacity(pending.len());
			for (change, (entry, _)) in draft.changes.iter().zip(&pending) {
				let key = source_keys
					.get(&change.previous_asset_id)
					.ok_or("Watershed output references a different terrain revision")?;
				revisions.push(TerrainTileRevision {
					key: (*key).clone(),
					previous_asset_id: change.previous_asset_id.clone(),
					asset_id: entry.id.clone(),
				});
				changed.insert(change.previous_asset_id.clone(), entry.clone());
			}
			let drainage = draft.drainage(&changed)?;
			prepared.append_drainage(&drainage)?;
			self.backend
				.publish_terrain_tiles(
					&request.scene_id,
					request.expected_revision,
					Vec::new(),
					revisions,
					|candidate| {
						validate_candidate(candidate, current, pending)?;
						prepared.publish().map(|_| ())
					},
				)
				.map_err(|error| error.to_string())?;
		}
		self.watershed = None;
		self.scene_warming.invalidate_assets();
		self.backend.snapshot().map_err(|error| error.to_string())
	}
}

fn read_outlets<'de, D: serde::Deserializer<'de>>(
	deserializer: D,
) -> Result<Vec<[u32; 2]>, D::Error> {
	struct Outlets;
	impl<'de> de::Visitor<'de> for Outlets {
		type Value = Vec<[u32; 2]>;

		fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
			write!(
				formatter,
				"at most {MAX_DRAINAGE_OUTLETS} watershed outlet coordinates"
			)
		}

		fn visit_seq<A: de::SeqAccess<'de>>(self, mut entries: A) -> Result<Self::Value, A::Error> {
			let mut outlets = Vec::new();
			while let Some(point) = entries.next_element()? {
				if outlets.len() == MAX_DRAINAGE_OUTLETS {
					return Err(de::Error::custom("Watershed exceeds its outlet limit"));
				}
				outlets.push(point);
			}
			Ok(outlets)
		}
	}
	deserializer.deserialize_seq(Outlets)
}

#[cfg(test)]
#[path = "watershed/tests.rs"]
mod tests;
