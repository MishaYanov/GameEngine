//! Draft and publish an authored river or water body in the active Scene.

use std::collections::HashMap;

use bridge::{editor::EditorSnapshotDto, water_asset};
use glam::Vec3;
use renderer::EditorLine;
use runtime::{
	asset_catalog::{AssetId, PersistentAsset},
	assets::project_assets::prepare_water_revision,
	components::WaterSurfaceSettings,
	editor::WaterSurfaceEdit,
	scene_catalog::SceneId,
	water::{WaterGeometry, WaterRecipe},
	EntityKey, SceneData,
};
use serde::{Deserialize, Serialize};

use super::EditorWorkspace;

const MAX_PREVIEW_LINES: usize = 1_536;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WaterPreviewRequest {
	scene_id: SceneId,
	expected_generation: u64,
	expected_revision: u64,
	key: Option<EntityKey>,
	name: String,
	position: [f32; 3],
	recipe: WaterRecipe,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WaterPreviewScope {
	scene_id: SceneId,
	expected_generation: u64,
	expected_revision: u64,
	draft_id: AssetId,
}

#[derive(Serialize)]
pub struct WaterPreviewDto {
	draft_id: AssetId,
	vertices: usize,
	triangles: usize,
	bounds: PreviewBounds,
}

#[derive(Serialize)]
struct PreviewBounds {
	min: [f32; 3],
	max: [f32; 3],
}

pub(crate) struct WaterPreview {
	id: AssetId,
	request: WaterPreviewRequest,
	previous: Option<PersistentAsset>,
	pattern: Option<PersistentAsset>,
	lines: Vec<EditorLine>,
}

impl WaterPreview {
	fn is_current(&self, workspace: &EditorWorkspace) -> bool {
		workspace
			.check_terrain_scope(
				self.request.expected_generation,
				&self.request.scene_id,
				self.request.expected_revision,
			)
			.is_ok()
	}
}

impl EditorWorkspace {
	pub(crate) fn discard_stale_water_preview(&mut self) -> bool {
		if self
			.water_preview
			.as_ref()
			.is_some_and(|draft| !draft.is_current(self))
		{
			self.water_preview = None;
			return true;
		}
		false
	}

	pub(crate) fn water_preview_lines(&self) -> &[EditorLine] {
		self.water_preview
			.as_ref()
			.filter(|draft| draft.is_current(self))
			.map_or(&[], |draft| draft.lines.as_slice())
	}

	pub(crate) fn create_water_preview(
		&mut self,
		request: WaterPreviewRequest,
	) -> Result<WaterPreviewDto, String> {
		self.check_terrain_scope(
			request.expected_generation,
			&request.scene_id,
			request.expected_revision,
		)?;
		if self.terrain_brush.is_some() || self.has_watershed_preview() {
			return Err(
				"Finish the current terrain or watershed edit before previewing water".into(),
			);
		}
		if request.name.trim().is_empty()
			|| request.name.len() > 128
			|| request.name.chars().any(char::is_control)
		{
			return Err("Use a water surface name from 1 to 128 bytes".into());
		}
		let previous = request
			.key
			.as_ref()
			.map(|key| {
				let document = self.backend.session().authored_document();
				let entity = document
					.entities
					.iter()
					.find(|entity| &entity.key == key)
					.ok_or("Water Surface no longer exists")?;
				let surface = entity
					.water_surface
					.as_ref()
					.ok_or("Select an authored Water Surface")?;
				if entity.transform.position != request.position {
					return Err(
						"Edit the recipe's points to move the water relative to its origin".into(),
					);
				}
				water_asset::load_project(&self.asset_root, &surface.settings.asset_id)
					.map(|(asset, _)| asset)
			})
			.transpose()?;
		let mesh = request.recipe.geometry()?;
		let bounds = water_asset::world_bounds(mesh.bounds, request.position)?;
		let pattern = request
			.recipe
			.surface_pattern
			.as_ref()
			.map(|id| water_asset::read_pattern(&self.asset_root, id).map(|(record, _)| record))
			.transpose()?;
		let lines = mesh_outline(&mesh, request.position);
		let draft_id = AssetId::generate();
		let dto = WaterPreviewDto {
			draft_id: draft_id.clone(),
			vertices: mesh.vertices.len(),
			triangles: mesh.indices.len() / 3,
			bounds: PreviewBounds {
				min: bounds.min(),
				max: bounds.max(),
			},
		};
		self.water_preview = Some(WaterPreview {
			id: draft_id,
			request,
			previous,
			pattern,
			lines,
		});
		Ok(dto)
	}

	pub(crate) fn apply_water_preview(
		&mut self,
		scope: WaterPreviewScope,
	) -> Result<EditorSnapshotDto, String> {
		let draft = self.scoped_water_preview(&scope)?;
		if let Some(pattern) = &draft.pattern {
			let (current, _) = water_asset::read_pattern(&self.asset_root, &pattern.id)?;
			if current != *pattern {
				return Err("Water surface pattern changed after preview".into());
			}
		}
		let document = self.backend.session().authored_document();
		let existing = water_asset::prepare_scene(&self.asset_root, &document)?;
		if let (Some(key), Some(previous)) = (draft.request.key.as_ref(), draft.previous.as_ref()) {
			if existing
				.iter()
				.find(|record| &record.entity_key == key)
				.is_none_or(|record| record.asset != *previous)
			{
				return Err("Water recipe changed after preview".into());
			}
		}
		let recipe = draft.request.recipe.clone();
		let pending = prepare_water_revision(&self.asset_root, &recipe)?;
		let asset = pending
			.entries()
			.next()
			.ok_or("Water recipe publication returned no revision")?
			.clone();
		let edit = match (&draft.request.key, &draft.previous) {
			(Some(key), Some(previous)) => WaterSurfaceEdit::Replace {
				key: key.clone(),
				previous_asset_id: previous.id.clone(),
				asset_id: asset.id.clone(),
			},
			(None, None) => WaterSurfaceEdit::Place {
				key: EntityKey::generate(),
				name: draft.request.name.trim().into(),
				position: draft.request.position,
				settings: WaterSurfaceSettings {
					asset_id: asset.id.clone(),
				},
			},
			_ => return Err("Water preview no longer has a consistent owner".into()),
		};
		let mut resolved: HashMap<_, _> = existing
			.into_iter()
			.map(|record| {
				(
					record.asset.id.clone(),
					(record.asset, record.recipe.as_ref().clone()),
				)
			})
			.collect();
		resolved.insert(asset.id.clone(), (asset, recipe));
		self.backend
			.publish_water_surface(
				&scope.scene_id,
				scope.expected_revision,
				edit,
				|candidate| {
					validate_water_placement(candidate, &resolved)?;
					pending.publish().map(|_| ())
				},
			)
			.map_err(|error| error.to_string())?;
		self.water_preview = None;
		self.scene_warming.invalidate_assets();
		self.backend.snapshot().map_err(|error| error.to_string())
	}

	pub(crate) fn cancel_water_preview(&mut self, scope: WaterPreviewScope) -> Result<(), String> {
		self.scoped_water_preview(&scope)?;
		self.water_preview = None;
		Ok(())
	}

	pub(crate) fn water_recipe(
		&self,
		scene: &SceneId,
		generation: u64,
		revision: u64,
		key: &EntityKey,
	) -> Result<WaterRecipe, String> {
		self.check_terrain_scope(generation, scene, revision)?;
		let document = self.backend.session().authored_document();
		let recipe = document
			.entities
			.iter()
			.find(|entity| &entity.key == key)
			.and_then(|entity| entity.water_surface.as_ref())
			.ok_or("Select an authored Water Surface")?;
		water_asset::load_project(&self.asset_root, &recipe.settings.asset_id)
			.map(|(_, recipe)| recipe)
	}

	fn scoped_water_preview(&self, scope: &WaterPreviewScope) -> Result<&WaterPreview, String> {
		self.check_terrain_scope(
			scope.expected_generation,
			&scope.scene_id,
			scope.expected_revision,
		)?;
		self.water_preview
			.as_ref()
			.filter(|draft| draft.id == scope.draft_id && draft.is_current(self))
			.ok_or_else(|| "Water Surface preview expired".into())
	}
}

fn validate_water_placement(
	candidate: &SceneData,
	resolved: &HashMap<AssetId, (PersistentAsset, WaterRecipe)>,
) -> Result<(), String> {
	water_asset::prepare_scene_with(candidate, |id| {
		resolved
			.get(id)
			.cloned()
			.ok_or_else(|| "Water recipe changed while preparing a scene edit".into())
	})?;
	Ok(())
}

fn mesh_outline(mesh: &WaterGeometry, origin: [f32; 3]) -> Vec<EditorLine> {
	let mut lines = Vec::new();
	let origin = Vec3::from_array(origin) + Vec3::Y * 0.015;
	for triangle in mesh
		.indices
		.as_chunks::<3>()
		.0
		.iter()
		.take(MAX_PREVIEW_LINES / 3)
	{
		let points = triangle.map(|index| {
			(Vec3::from_array(mesh.vertices[index as usize].position) + origin).to_array()
		});
		for edge in 0..3 {
			lines.push(EditorLine {
				start: points[edge],
				end: points[(edge + 1) % 3],
				color: [0.32, 0.75, 1.0, 0.9],
				width: 1.4,
				depth_test: true,
			});
		}
	}
	lines
}

#[cfg(test)]
mod tests {
	use std::{fs, path::PathBuf};

	use bridge::editor::{EditorCommandDto, EditorCommandRequest};
	use runtime::water::WaterShape;

	use super::*;

	struct ProjectFixture(PathBuf);

	impl Drop for ProjectFixture {
		fn drop(&mut self) {
			let _ = fs::remove_dir_all(&self.0);
		}
	}

	#[test]
	fn water_preview_cancels_own_draft_and_never_publishes_after_scene_change() {
		let id = AssetId::generate();
		let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
			.join("../../../target")
			.join(format!("water-preview-{}", id.as_str()));
		fs::create_dir(&root).unwrap();
		let fixture = ProjectFixture(root);
		let scene = SceneData {
			schema_version: runtime::scene_data::CURRENT_SCHEMA_VERSION,
			bindings: Default::default(),
			entities: Vec::new(),
			camera: Default::default(),
			default_game_camera: None,
			environment: Default::default(),
			lights: Vec::new(),
			organization: Default::default(),
			navigation: None,
		};
		fs::write(fixture.0.join("main.json"), scene.to_json().unwrap()).unwrap();
		let mut editor = EditorWorkspace::open(fixture.0.to_str().unwrap(), "main.json").unwrap();
		let scope = |editor: &EditorWorkspace, id| WaterPreviewScope {
			scene_id: editor.backend.session().active_scene_id().clone(),
			expected_generation: editor.generation,
			expected_revision: editor.backend.session().revision(),
			draft_id: id,
		};
		let request = |editor: &EditorWorkspace| WaterPreviewRequest {
			scene_id: editor.backend.session().active_scene_id().clone(),
			expected_generation: editor.generation,
			expected_revision: editor.backend.session().revision(),
			key: None,
			name: "Pond".into(),
			position: [2.0, 1.0, 3.0],
			recipe: WaterRecipe {
				schema_version: 1,
				shape: WaterShape::Body {
					boundary: vec![[0.0, 0.0], [2.0, 0.0], [1.0, 1.0]],
					elevation: 0.0,
				},
				color_linear: [0.01, 0.15, 0.3],
				opacity: 0.55,
				surface_pattern: None,
			},
		};
		let preview = editor.create_water_preview(request(&editor)).unwrap();
		assert_eq!(editor.water_preview_lines().len(), 3);
		assert_eq!(preview.bounds.min, [2.0, 1.0, 3.0]);
		assert!(!fixture
			.0
			.join(runtime::asset_catalog::CATALOG_FILE)
			.exists());
		assert!(editor
			.cancel_water_preview(scope(&editor, AssetId::generate()))
			.is_err());
		editor
			.cancel_water_preview(scope(&editor, preview.draft_id))
			.unwrap();
		assert!(editor.water_preview_lines().is_empty());
		let preview = editor.create_water_preview(request(&editor)).unwrap();
		let stale = scope(&editor, preview.draft_id);
		editor
			.backend
			.execute(EditorCommandRequest {
				expected_revision: stale.expected_revision,
				command: EditorCommandDto::CreateEmpty,
			})
			.unwrap();
		assert!(editor.apply_water_preview(stale).is_err());
		assert!(editor.discard_stale_water_preview());
		assert!(!fixture
			.0
			.join(runtime::asset_catalog::CATALOG_FILE)
			.exists());
		let preview = editor.create_water_preview(request(&editor)).unwrap();
		let accepted = editor
			.apply_water_preview(scope(&editor, preview.draft_id))
			.unwrap();
		assert_eq!(
			accepted
				.document
				.entities
				.iter()
				.filter(|entity| entity.water_surface.is_some())
				.count(),
			1
		);
		assert!(fixture
			.0
			.join(runtime::asset_catalog::CATALOG_FILE)
			.is_file());
	}
}
