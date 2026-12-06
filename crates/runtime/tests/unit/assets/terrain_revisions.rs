use super::super::{
	AssetCatalog, AssetId, CATALOG_FILE, PathBuf, fs, install_new, prepare_water_revision,
};
use super::*;
use engine_core::{
	terrain::{DrainageSource, WatershedTiles, compute_drainage},
	water::{WaterRecipe, WaterShape},
};

struct Fixture(PathBuf);

impl Fixture {
	fn new() -> Self {
		let parent = std::env::temp_dir().canonicalize().unwrap();
		let path = parent.join(format!(
			"terrain-publication-{}",
			AssetId::generate().as_str()
		));
		fs::create_dir(&path).unwrap();
		Self(path)
	}

	fn file_count(&self) -> usize {
		fs::read_dir(&self.0)
			.unwrap()
			.filter(|entry| {
				entry.as_ref().unwrap().file_name() != super::super::catalog_lock::CATALOG_LOCK
			})
			.count()
	}
}

impl Drop for Fixture {
	fn drop(&mut self) {
		if self.0.canonicalize().is_ok_and(|path| path == self.0) {
			let _ = fs::remove_dir_all(&self.0);
		}
	}
}

fn ground() -> TerrainTile {
	TerrainTile {
		terrain_id: AssetId::generate(),
		grid: [0, 0],
		columns: 2,
		rows: 2,
		cell_size: [1.5, 2.0],
		layers: Vec::new(),
		heights: [0.0, 0.0, 0.5, 0.5].into(),
		diagonals: [0].into(),
		weights: [[255, 0, 0, 0]; 4].into(),
	}
}

#[test]
fn terrain_publication_preserves_previous_revisions_and_selects_exact_payloads() {
	let fixture = Fixture::new();
	let west = ground();
	let east = TerrainTile {
		grid: [1, 0],
		..west.clone()
	};
	let pending = prepare_terrain_revisions(&fixture.0, &[west.clone(), east.clone()]).unwrap();
	let expected = pending.entries().cloned().collect::<Vec<_>>();
	assert_eq!(fixture.file_count(), 0);
	let entries = pending.publish().unwrap();
	assert_eq!(entries, expected);
	assert_eq!(fixture.file_count(), 3);
	for (tile, entry) in [west.clone(), east].into_iter().zip(&entries) {
		let (registered, reopened) =
			bridge::terrain_asset::load_project(&fixture.0, &entry.id).unwrap();
		assert_eq!(&registered, entry);
		assert_eq!(reopened, tile);
	}
	let sculpted = TerrainTile {
		heights: [0.0, 0.0, 1.0, 0.5].into(),
		..west.clone()
	};
	let revision = prepare_terrain_revisions(&fixture.0, &[sculpted.clone()])
		.unwrap()
		.publish()
		.unwrap();
	assert_eq!(fixture.file_count(), 4);
	assert_ne!(revision[0].id, entries[0].id);
	let (_, original) = bridge::terrain_asset::load_project(&fixture.0, &entries[0].id).unwrap();
	let (_, updated) = bridge::terrain_asset::load_project(&fixture.0, &revision[0].id).unwrap();
	assert_eq!(original, west);
	assert_eq!(updated, sculpted);
}

#[test]
fn terrain_publication_preserves_concurrent_catalog_and_target_bytes() {
	let fixture = Fixture::new();
	let west = ground();
	let east = TerrainTile {
		grid: [1, 0],
		..west.clone()
	};
	let pending = prepare_terrain_revisions(&fixture.0, &[west.clone(), east]).unwrap();
	let destinations = pending
		.entries()
		.map(|entry| fixture.0.join(&entry.path))
		.collect::<Vec<_>>();
	fs::write(&destinations[1], b"other writer").unwrap();
	assert!(pending.publish().is_err());
	assert_eq!(fixture.file_count(), 1);
	assert_eq!(fs::read(&destinations[1]).unwrap(), b"other writer");
	assert!(!destinations[0].exists());

	let pending = prepare_terrain_revisions(&fixture.0, std::slice::from_ref(&west)).unwrap();
	let catalog = AssetCatalog::default().to_json().unwrap();
	fs::write(fixture.0.join(CATALOG_FILE), &catalog).unwrap();
	let error = pending.publish().unwrap_err();
	assert!(error.contains("catalog changed"), "{error}");
	assert_eq!(fixture.file_count(), 2);
	assert_eq!(
		fs::read_to_string(fixture.0.join(CATALOG_FILE)).unwrap(),
		catalog
	);
}

#[test]
fn both_pending_publications_observe_the_same_asset_catalog_lock() {
	let fixture = Fixture::new();
	let first = prepare_terrain_revisions(&fixture.0, &[ground()]).unwrap();
	let second = prepare_terrain_revisions(&fixture.0, &[ground()]).unwrap();
	let guard = super::super::catalog_lock::lock_catalog(&fixture.0).unwrap();
	assert!(
		first
			.publish()
			.unwrap_err()
			.contains("lock the asset catalog")
	);
	assert!(
		fixture
			.0
			.join(CATALOG_FILE)
			.try_exists()
			.is_ok_and(|exists| !exists)
	);
	drop(guard);
	let installed = second.publish().unwrap();
	assert_eq!(installed.len(), 1);
	assert_eq!(fixture.file_count(), 2);
}

#[test]
fn terrain_publication_keeps_live_catalog_if_final_swap_fails() {
	let fixture = Fixture::new();
	let west = ground();
	let existing = prepare_terrain_revisions(&fixture.0, std::slice::from_ref(&west))
		.unwrap()
		.publish()
		.unwrap();
	let before = fs::read(fixture.0.join(CATALOG_FILE)).unwrap();
	let east = TerrainTile {
		grid: [1, 0],
		..west.clone()
	};
	let pending = prepare_terrain_revisions(&fixture.0, &[east]).unwrap();
	let error = pending
		.publish_with(install_new, |_, target| {
			assert_eq!(
				fs::read(target).unwrap(),
				before,
				"The original catalog remains live until the update succeeds"
			);
			Err("injected catalog replacement failure".into())
		})
		.unwrap_err();
	assert_eq!(error, "injected catalog replacement failure");
	assert_eq!(fixture.file_count(), 2);
	assert_eq!(fs::read(fixture.0.join(CATALOG_FILE)).unwrap(), before);
	assert_eq!(
		bridge::terrain_asset::load_project(&fixture.0, &existing[0].id)
			.unwrap()
			.1,
		west
	);
}

#[test]
fn drainage_and_its_pending_terrain_publish_together() {
	let fixture = Fixture::new();
	let tile = ground();
	let mut pending = prepare_terrain_revisions(&fixture.0, std::slice::from_ref(&tile)).unwrap();
	let record = pending.entries().next().unwrap().clone();
	let mosaic = WatershedTiles::new(vec![(record.id.clone(), tile.clone().into())]).unwrap();
	let source = DrainageSource::new(record.id.clone(), &record.fingerprint).unwrap();
	let outlets = [[0, 0]];
	let field = compute_drainage(mosaic.grid(), &outlets, || false).unwrap();
	let drainage = DrainageAsset::new(
		mosaic.drainage_layout(),
		vec![source],
		None,
		outlets.into(),
		field,
	)
	.unwrap();

	let mut wrong = drainage.clone();
	wrong.sources[0].fingerprint[0] ^= 1;
	assert!(
		pending
			.append_drainage(&wrong)
			.unwrap_err()
			.contains("fingerprint differs")
	);
	assert_eq!(pending.entries().len(), 1);
	let drainage_record = pending.append_drainage(&drainage).unwrap();
	assert_eq!(drainage_record.dependencies, vec![record.id.clone()]);
	assert_eq!(fixture.file_count(), 0);
	assert_eq!(
		pending.publish().unwrap(),
		[record, drainage_record.clone()]
	);
	assert_eq!(fixture.file_count(), 3);
	let (loaded, field) =
		bridge::drainage_asset::load_project(&fixture.0, &drainage_record.id).unwrap();
	assert_eq!(loaded, drainage_record);
	assert_eq!(field, drainage);

	let changed = prepare_terrain_revisions(&fixture.0, &[tile])
		.unwrap()
		.publish()
		.unwrap();
	let current = DrainageSource::new(changed[0].id.clone(), &changed[0].fingerprint).unwrap();
	assert!(!field.matches_source(&mosaic.drainage_layout(), &[current]));
	assert!(bridge::drainage_asset::load_project(&fixture.0, &drainage_record.id).is_ok());
}

#[test]
fn water_recipe_revisions_remain_available_after_an_edit() {
	let fixture = Fixture::new();
	let recipe = WaterRecipe {
		schema_version: 1,
		shape: WaterShape::Body {
			boundary: vec![[0.0, 0.0], [2.0, 0.0], [0.0, 2.0]],
			elevation: 1.0,
		},
		color_linear: [0.1, 0.3, 0.5],
		opacity: 0.5,
		surface_pattern: None,
	};
	let pending = prepare_water_revision(&fixture.0, &recipe).unwrap();
	let original = pending.entries().next().unwrap().clone();
	assert_eq!(fixture.file_count(), 0);
	pending.publish().unwrap();
	let updated = WaterRecipe {
		opacity: 0.8,
		..recipe.clone()
	};
	let entries = prepare_water_revision(&fixture.0, &updated)
		.unwrap()
		.publish()
		.unwrap();
	assert_ne!(entries[0].id, original.id);
	assert_eq!(
		bridge::water_asset::load_project(&fixture.0, &original.id)
			.unwrap()
			.1,
		recipe
	);
	assert_eq!(
		bridge::water_asset::load_project(&fixture.0, &entries[0].id)
			.unwrap()
			.1,
		updated
	);
	assert_eq!(fixture.file_count(), 3);
}
