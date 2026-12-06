use super::{documents::resolve_existing, EditorSnapshotDto, EditorWorkspace};
use runtime::{
	assets::project_assets::{prepare_trail_model, PreparedPrimitive},
	editor::trail::{is_trail_path, read_trail_recipe, TrailDraft, TrailPlan, MAX_TRAIL_BYTES},
	scene_catalog::SceneId,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fs::File, io::Read, path::Path};

const MAX_TRAILS_PER_WORLD: usize = 128;

pub(crate) fn read_world_trails(
	root: &Path,
	world: &SceneId,
	document: &runtime::SceneData,
) -> Result<Vec<(runtime::EntityKey, TrailDraft)>, String> {
	let mut trails = Vec::new();
	for entity in document
		.entities
		.iter()
		.filter(|entity| is_trail_path(&entity.model_path))
	{
		if trails.len() == MAX_TRAILS_PER_WORLD {
			return Err("This world has too many authored trail objects".into());
		}
		let path = resolve_existing(root, &entity.model_path)?;
		let mut contents = Vec::new();
		File::open(path)
			.map_err(|error| error.to_string())?
			.take((MAX_TRAIL_BYTES + 1) as u64)
			.read_to_end(&mut contents)
			.map_err(|error| error.to_string())?;
		let recipe = read_trail_recipe(&contents)?;
		// An object copied to a different world becomes local to that world.
		let recipe = TrailDraft {
			world_id: world.clone(),
			object_key: Some(entity.key.clone()),
			name: entity.name.clone(),
			..recipe
		};
		trails.push((entity.key.clone(), recipe));
	}
	Ok(trails)
}

#[derive(Debug, Deserialize, Serialize)]
pub struct TrailRequest {
	#[serde(flatten)]
	pub draft: TrailDraft,
	pub expected_revision: u64,
	pub expected_generation: u64,
}

#[derive(Debug, Serialize)]
pub struct TrailPreview {
	#[serde(flatten)]
	plan: TrailPlan,
	preview_hash: String,
}

#[derive(Serialize)]
pub struct SavedTrail {
	object_key: runtime::EntityKey,
	name: String,
	points: Vec<[f32; 3]>,
	width_metres: f32,
	foliage_clearance_metres: f32,
}

impl EditorWorkspace {
	pub(crate) fn list_world_trails(&self, world: &SceneId) -> Result<Vec<SavedTrail>, String> {
		Ok(self
			.world_trail_recipes(world)?
			.into_iter()
			.map(|(object_key, draft)| SavedTrail {
				object_key,
				name: draft.name,
				points: draft.points,
				width_metres: draft.width_metres,
				foliage_clearance_metres: draft.foliage_clearance_metres,
			})
			.collect())
	}

	pub(crate) fn world_trail_recipes(
		&self,
		world: &SceneId,
	) -> Result<Vec<(runtime::EntityKey, TrailDraft)>, String> {
		let document = self.backend.session().scene_document(world)?;
		read_world_trails(&self.asset_root, world, &document)
	}

	pub(crate) fn preview_world_trail(
		&self,
		request: &TrailRequest,
	) -> Result<TrailPreview, String> {
		if request.expected_generation != self.generation {
			return Err("The project changed before preparing the trail".into());
		}
		let session = self.backend.session();
		let plan = session.preview_world_trail(request.expected_revision, &request.draft)?;
		let bytes = plan.glb(&request.draft)?;
		let scope = serde_json::to_vec(&(request, plan.foliage_in_clearance))
			.map_err(|error| error.to_string())?;
		let preview_hash = format!(
			"{:x}",
			Sha256::new()
				.chain_update(scope)
				.chain_update(bytes)
				.finalize()
		);
		Ok(TrailPreview { plan, preview_hash })
	}

	pub(crate) fn apply_world_trail(
		&mut self,
		request: &TrailRequest,
		preview_hash: &str,
	) -> Result<EditorSnapshotDto, String> {
		if preview_hash.len() != 64 {
			return Err("Preview the trail before saving it".into());
		}
		let preview = self.preview_world_trail(request)?;
		if preview.preview_hash != preview_hash {
			return Err("The trail preview changed. Preview it again before saving".into());
		}
		if request.draft.object_key.is_none()
			&& self.world_trail_recipes(&request.draft.world_id)?.len() >= MAX_TRAILS_PER_WORLD
		{
			return Err("A persistent world can hold at most 128 authored trails".into());
		}
		let bytes = preview.plan.glb(&request.draft)?;
		let prepared = prepare_trail_model(&self.asset_root, &bytes)?;
		let asset = match &prepared {
			PreparedPrimitive::Existing(asset) => asset,
			PreparedPrimitive::New(change) => change.asset(),
		};
		self.validate_asset_destination(&asset.path)?;
		let mut apply = |asset: &runtime::asset_catalog::PersistentAsset| {
			self.backend
				.apply_world_trail(request.expected_revision, &request.draft, asset)
				.map_err(|error| error.to_string())
		};
		match prepared {
			PreparedPrimitive::Existing(asset) => apply(&asset)?,
			PreparedPrimitive::New(change) => change.publish_new_with(apply)?,
		};
		self.scene_warming.invalidate_assets();
		self.cache_bounds();
		self.backend.snapshot().map_err(|error| error.to_string())
	}
}
