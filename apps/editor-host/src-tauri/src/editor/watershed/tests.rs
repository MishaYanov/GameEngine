use super::*;
use bridge::editor::{EditorCommandDto, EditorCommandRequest};
use runtime::{
	asset_catalog::AssetKind,
	assets::project_assets::load_catalog,
	components::{ComponentId, TerrainTileComponent, TerrainTileSettings, NO_MESH_PATH},
	scene_data::{EntityData, TransformData, CURRENT_SCHEMA_VERSION},
	terrain::TerrainTile,
};
use std::{fs, path::Path};

struct Project(PathBuf);

impl Project {
	fn new() -> Self {
		let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
			"watershed-workspace-{}",
			AssetId::generate().as_str(),
		));
		fs::create_dir(&root).unwrap();
		let project = Self(root);
		let assets = project.assets();
		fs::create_dir(&assets).unwrap();
		fs::create_dir(assets.join("scenes")).unwrap();
		let mut left = TerrainTile {
			terrain_id: AssetId::generate(),
			grid: [0, 0],
			columns: 3,
			rows: 3,
			cell_size: [1.0; 2],
			layers: vec![],
			heights: [0.0; 9].into(),
			diagonals: [1; 4].into(),
			weights: [[255, 0, 0, 0]; 9].into(),
		};
		let mut right = TerrainTile {
			grid: [1, 0],
			..left.clone()
		};
		Arc::make_mut(&mut left.heights)[5] = 8.0;
		Arc::make_mut(&mut right.heights)[3] = 8.0;
		let entries = prepare_terrain_revisions(&assets, &[left, right])
			.unwrap()
			.publish()
			.unwrap();
		let entities = entries
			.into_iter()
			.enumerate()
			.map(|(index, asset)| {
				let mut entity = EntityData::new(
					EntityKey::new(format!("tile-{index}")).unwrap(),
					format!("Tile {index}"),
					NO_MESH_PATH,
				)
				.with_renderable(false)
				.with_transform(TransformData {
					position: [index as f32 * 2.0, 0.0, 0.0],
					..Default::default()
				});
				entity.terrain_tile = Some(Box::new(TerrainTileComponent {
					id: ComponentId::new("terrain-tile").unwrap(),
					enabled: true,
					settings: TerrainTileSettings {
						asset_id: asset.id,
						max_walkable_slope_degrees: 45.0,
						interaction: Default::default(),
					},
				}));
				entity
			})
			.collect();
		let scene = SceneData {
			schema_version: CURRENT_SCHEMA_VERSION,
			organization: Default::default(),
			navigation: None,
			default_game_camera: None,
			environment: Default::default(),
			bindings: Default::default(),
			entities,
			camera: Default::default(),
			lights: vec![],
		};
		fs::write(assets.join("scenes/main.json"), scene.to_json().unwrap()).unwrap();
		project
	}

	fn assets(&self) -> PathBuf {
		self.0.join("assets")
	}
}

impl Drop for Project {
	fn drop(&mut self) {
		if self.0.canonicalize().is_ok_and(|root| root == self.0) {
			let _ = fs::remove_dir_all(&self.0);
		}
	}
}

fn request(
	workspace: &EditorWorkspace,
	erosion: Option<ThermalErosionSettings>,
) -> WatershedPreviewRequest {
	WatershedPreviewRequest {
		scene_id: workspace.backend.session().active_scene_id().clone(),
		expected_generation: workspace.generation,
		expected_revision: workspace.backend.session().revision(),
		terrain_key: EntityKey::new("tile-0").unwrap(),
		erosion,
		outlets: vec![[0, 1], [4, 1]],
	}
}

fn draft(workspace: &EditorWorkspace, draft_id: AssetId) -> WatershedDraftRequest {
	WatershedDraftRequest {
		scene_id: workspace.backend.session().active_scene_id().clone(),
		expected_generation: workspace.generation,
		expected_revision: workspace.backend.session().revision(),
		draft_id,
	}
}

fn cancel(workspace: &EditorWorkspace, draft_id: Option<AssetId>) -> WatershedCancelRequest {
	WatershedCancelRequest {
		scene_id: workspace.backend.session().active_scene_id().clone(),
		expected_generation: workspace.generation,
		expected_revision: workspace.backend.session().revision(),
		draft_id,
	}
}

fn terrain_sources(assets: &Path, scene: &SceneData) -> Vec<DrainageSource> {
	prepare_scene(assets, scene)
		.unwrap()
		.into_iter()
		.map(|tile| DrainageSource::new(tile.asset.id, &tile.asset.fingerprint).unwrap())
		.collect()
}

#[test]
fn workspace_watershed_cancels_stale_jobs_and_publishes_exact_source_revisions() {
	let project = Project::new();
	let root = project.assets();
	let mut workspace = EditorWorkspace::open(root.to_str().unwrap(), "scenes/main.json").unwrap();
	let initial = workspace.backend.session().authored_document();
	let before = terrain_sources(&root, &initial);

	let work = workspace
		.capture_watershed(request(&workspace, None))
		.unwrap();
	let token = work.id().clone();
	assert!(workspace
		.capture_watershed(request(&workspace, None))
		.is_err());
	assert!(workspace
		.cancel_watershed(cancel(&workspace, Some(AssetId::generate())))
		.is_err());
	workspace
		.cancel_watershed(cancel(&workspace, None))
		.unwrap();
	let cancelled = work.prepare();
	assert!(matches!(&cancelled, Err(error) if error.contains("cancelled")));
	assert!(workspace.finish_watershed(&token, cancelled).is_err());
	assert_eq!(load_catalog(&root).unwrap().assets.len(), 2);

	let work = workspace
		.capture_watershed(request(&workspace, None))
		.unwrap();
	let token = work.id().clone();
	workspace.with_viewport_update(|workspace| {
		workspace
			.execute_receipt(EditorCommandRequest {
				expected_revision: workspace.backend.session().revision(),
				command: EditorCommandDto::Rename {
					key: "tile-0".into(),
					name: "West tile".into(),
				},
			})
			.unwrap();
	});
	assert!(matches!(work.prepare(), Err(error) if error.contains("cancelled")));
	assert!(workspace
		.commit_watershed(draft(&workspace, token))
		.is_err());
	assert_eq!(load_catalog(&root).unwrap().assets.len(), 2);

	let work = workspace
		.capture_watershed(request(&workspace, None))
		.unwrap();
	let token = work.id().clone();
	let preview = workspace.finish_watershed(&token, work.prepare()).unwrap();
	assert_eq!(preview.changed_tiles, 0);
	assert_eq!((preview.columns, preview.rows), (5, 3));
	assert!(workspace
		.cancel_watershed(cancel(&workspace, None))
		.is_err());
	let revision = workspace.backend.session().revision();
	workspace
		.commit_watershed(draft(&workspace, token))
		.unwrap();
	assert_eq!(workspace.backend.session().revision(), revision);
	assert_eq!(load_catalog(&root).unwrap().assets.len(), 3);

	let work = workspace
		.capture_watershed(request(
			&workspace,
			Some(ThermalErosionSettings {
				talus_degrees: 0.0,
				strength: 1.0,
				iterations: 1,
			}),
		))
		.unwrap();
	let token = work.id().clone();
	let preview = workspace.finish_watershed(&token, work.prepare()).unwrap();
	assert_eq!(preview.changed_tiles, 2);
	let mut visuals = EditorVisuals::default();
	workspace.append_watershed_overlay(&mut visuals, 1.0);
	assert!(!visuals.lines.is_empty());
	visuals.validate().unwrap();
	workspace
		.commit_watershed(draft(&workspace, token))
		.unwrap();
	assert!(workspace.backend.session().revision() > revision);
	let updated = workspace.backend.session().authored_document();
	let after = terrain_sources(&root, &updated);
	assert_ne!(before, after);
	let catalog = load_catalog(&root).unwrap();
	let drainage = catalog
		.assets
		.iter()
		.find(|entry| {
			entry.kind == AssetKind::TerrainDrainage
				&& entry
					.dependencies
					.iter()
					.eq(after.iter().map(|source| &source.asset_id))
		})
		.unwrap();
	let (_, stored) = bridge::drainage_asset::load_project(&root, &drainage.id).unwrap();
	assert_eq!(stored.outlets, [[0, 1], [4, 1]]);
	assert!(stored.matches_source(&stored.layout, &after));
	assert!(!stored.matches_source(&stored.layout, &before));
	let catalog_count = catalog.assets.len();
	workspace
		.execute_receipt(EditorCommandRequest {
			expected_revision: workspace.backend.session().revision(),
			command: EditorCommandDto::Undo,
		})
		.unwrap();
	assert_eq!(
		terrain_sources(&root, &workspace.backend.session().authored_document()),
		before
	);
	assert_eq!(load_catalog(&root).unwrap().assets.len(), catalog_count);
}
