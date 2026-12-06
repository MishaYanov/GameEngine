mod support;

use engine_core::{
	Engine, EngineBuilder, EntityKey, SceneData,
	asset_catalog::{
		AssetCatalog, AssetId, AssetKind, MeshIdentity, MeshSignature, MeshSubassetId,
		PersistentAsset,
	},
	biome::{BiomeExclusionArea, BiomePaletteItem, BiomeRule},
	command::{EditorCommandDto as Command, EditorCommandRequest},
	editor::biome::BiomeRegenerationDraft,
	project::{ProjectData, RegionBounds, WorldRegion},
	scene_catalog::{SceneDescriptor, SceneId},
	scene_data::{ColliderData, EntityData, FoliageInstance, HeightfieldData},
};
use support::{entity, key, scene};

struct Fixture {
	world: SceneId,
	west: SceneId,
	east: SceneId,
	engine: Engine,
	rule: BiomeRule,
	catalog: AssetCatalog,
}

impl Fixture {
	fn new() -> Self {
		let world = SceneId::new("world").unwrap();
		let west = SceneId::new("west").unwrap();
		let east = SceneId::new("east").unwrap();
		let field = |name: &str, position, heights: Vec<f32>| {
			entity(name, position).with_collider(Some(ColliderData::Heightfield(Box::new(
				HeightfieldData {
					columns: 3,
					rows: 2,
					cell_size: [5.0, 10.0],
					offset: [0.0; 3],
					heights: heights.into(),
					diagonals: [0; 2].into(),
					max_walkable_slope_degrees: 45.0,
					interaction: Default::default(),
				},
			))))
		};
		let world_doc = scene(vec![field("ground", [0.0; 3], vec![0.0; 6])]);
		let mut manual = entity("manual-tree", [3.0, 0.0, 4.0]);
		manual.foliage_instance = Some(FoliageInstance { seed: 7 });
		let west_doc = scene(vec![manual]);
		let east_doc = scene(vec![field(
			"bank",
			[10.0, 0.0, 0.0],
			vec![0.0, 0.0, 5.0, 0.0, 0.0, 5.0],
		)]);
		let mut project = ProjectData::for_scene_with_id(
			"Biome World",
			world.clone(),
			"scenes/world.json",
			&world_doc,
		)
		.unwrap();
		for (id, x) in [(&west, 0.0), (&east, 10.0)] {
			project
				.scenes
				.insert(
					SceneDescriptor::new(id.clone(), format!("scenes/{}.json", id.as_str()))
						.unwrap(),
				)
				.unwrap();
			project.world_regions.push(WorldRegion {
				world: world.clone(),
				scene: id.clone(),
				bounds: RegionBounds {
					min: [x, -1.0, 0.0],
					max: [x + 10.0, 10.0, 10.0],
				},
				preload_distance: 2.0,
				release_distance: 4.0,
			});
		}
		let model = AssetId::generate();
		let mesh = MeshSubassetId::generate();
		let catalog = AssetCatalog {
			assets: vec![PersistentAsset {
				id: model.clone(),
				path: "models/generated-oak.glb".into(),
				kind: AssetKind::Model,
				aliases: vec![],
				revision: 1,
				fingerprint: "0".repeat(64),
				bytes: 1,
				source_path: None,
				meshes: vec![MeshSignature {
					index: 0,
					name: "Oak".into(),
					primitives: 1,
					identity: Some(MeshIdentity {
						id: mesh.clone(),
						geometry_sha256: "1".repeat(64),
						source_key: None,
					}),
				}],
				dependencies: vec![],
			}],
			..Default::default()
		};
		let rule = BiomeRule {
			schema_version: 1,
			rule_id: AssetId::generate(),
			seed: 13,
			density_per_square_metre: 0.08,
			minimum_spacing_metres: 0.8,
			palette: vec![BiomePaletteItem {
				model,
				mesh,
				weight: 1.0,
			}],
			scale_range: [0.9, 1.1],
			yaw_range_degrees: [-45.0, 45.0],
			surface_layers: u32::MAX,
			elevation: [-1.0, 10.0],
			slope_degrees: [0.0, 15.0],
			moisture: None,
		};
		let engine = EngineBuilder::new(world_doc, project)
			.with_scenes(vec![(east.clone(), east_doc), (west.clone(), west_doc)])
			.build()
			.unwrap();
		Self {
			world,
			west,
			east,
			engine,
			rule,
			catalog,
		}
	}

	fn draft(&self) -> BiomeRegenerationDraft {
		BiomeRegenerationDraft {
			world: self.world.clone(),
			cell_ids: vec![self.west.clone(), self.east.clone()],
			bounds: None,
			rule_revision: AssetId::generate(),
			drainage: None,
			exclusion_areas: Some(vec![BiomeExclusionArea {
				min_xz: [0.0, 0.0],
				max_xz: [2.0, 6.0],
			}]),
		}
	}

	fn document(&self, id: &SceneId) -> std::sync::Arc<SceneData> {
		self.engine.session().scene_document(id).unwrap()
	}

	fn command(&mut self, command: Command) -> Result<(), engine_core::BackendError> {
		self.engine
			.execute(EditorCommandRequest {
				expected_revision: self.engine.session().revision(),
				command,
			})
			.map(|_| ())
	}
}

#[test]
fn two_cells_regenerate_in_canonical_order_and_undo_with_assignments() {
	let mut fixture = Fixture::new();
	let draft = fixture.draft();
	let before_west = fixture.document(&fixture.west);
	let before_east = fixture.document(&fixture.east);
	let revision = fixture.engine.session().revision();
	let preview = fixture
		.engine
		.session()
		.preview_biome(revision, &draft, &fixture.rule, &fixture.catalog, None)
		.unwrap();
	assert!(
		preview
			.cells()
			.iter()
			.all(|cell| cell.placements.len() == 8)
	);
	assert_eq!(preview.cells()[0].scene_id, fixture.east);
	assert_eq!(preview.cells()[1].scene_id, fixture.west);
	for (cell, low, high) in [
		(&preview.cells()[0], 10.0, 15.0),
		(&preview.cells()[1], 0.0, 10.0),
	] {
		for plant in &cell.placements {
			let [x, y, z] = plant.position;
			assert!((low..high).contains(&x));
			assert_eq!(y, 0.0);
			assert!((0.0..10.0).contains(&z));
			assert!(
				draft
					.exclusion_areas
					.as_ref()
					.unwrap()
					.iter()
					.all(|area| !area.contains([x, z]))
			);
			assert!((x - 3.0).hypot(z - 4.0) >= fixture.rule.minimum_spacing_metres);
		}
	}
	let placements: Vec<_> = preview
		.cells()
		.iter()
		.flat_map(|cell| &cell.placements)
		.collect();
	for (index, left) in placements.iter().enumerate() {
		for right in &placements[index + 1..] {
			assert!(
				(left.position[0] - right.position[0]).hypot(left.position[2] - right.position[2])
					>= fixture.rule.minimum_spacing_metres
			);
		}
	}
	let mut reverse = draft.clone();
	reverse.cell_ids.reverse();
	let same = fixture
		.engine
		.session()
		.preview_biome(revision, &reverse, &fixture.rule, &fixture.catalog, None)
		.unwrap();
	assert_eq!(
		serde_json::to_value(preview.cells()).unwrap(),
		serde_json::to_value(same.cells()).unwrap()
	);
	fixture.engine.apply_biome(revision, preview).unwrap();
	let after_west = fixture.document(&fixture.west);
	let after_east = fixture.document(&fixture.east);
	assert_eq!(
		fixture.engine.session().project().biome_assignments.len(),
		2
	);
	assert_eq!(
		SceneData::from_json(&after_west.to_json().unwrap()).unwrap(),
		*after_west
	);
	let manifest = fixture.engine.session().project().to_json().unwrap();
	assert_eq!(
		ProjectData::from_json(&manifest).unwrap(),
		*fixture.engine.session().project()
	);
	fixture.command(Command::Undo).unwrap();
	assert_eq!(fixture.document(&fixture.west), before_west);
	assert_eq!(fixture.document(&fixture.east), before_east);
	assert!(
		fixture
			.engine
			.session()
			.project()
			.biome_assignments
			.is_empty()
	);
	fixture.command(Command::Redo).unwrap();
	assert_eq!(fixture.document(&fixture.west), after_west);
	assert_eq!(fixture.document(&fixture.east), after_east);
	let revision = fixture.engine.session().revision();
	let same = fixture
		.engine
		.session()
		.preview_biome(revision, &draft, &fixture.rule, &fixture.catalog, None)
		.unwrap();
	fixture.engine.apply_biome(revision, same).unwrap();
	assert_eq!(fixture.engine.session().revision(), revision);
}

#[test]
fn biome_requests_bound_masks_and_support_a_standalone_scene_area() {
	let mut fixture = Fixture::new();
	let mut draft = fixture.draft();
	draft.cell_ids.clear();
	draft.bounds = Some(RegionBounds {
		min: [2.0, -1.0, 2.0],
		max: [8.0, 5.0, 8.0],
	});
	let mut malformed = serde_json::to_value(&draft).unwrap();
	malformed["exclusion_areas"] = serde_json::to_value(vec![
		BiomeExclusionArea {
			min_xz: [1.0, 2.0],
			max_xz: [8.0, 9.0]
		};
		33
	])
	.unwrap();
	assert!(serde_json::from_value::<BiomeRegenerationDraft>(malformed).is_err());
	let mut malformed = serde_json::to_value(&draft).unwrap();
	malformed["cell_ids"] = serde_json::to_value(vec![fixture.west.clone(); 17]).unwrap();
	assert!(serde_json::from_value::<BiomeRegenerationDraft>(malformed).is_err());
	let mut without_areas = serde_json::to_value(&draft).unwrap();
	without_areas
		.as_object_mut()
		.unwrap()
		.remove("exclusion_areas");
	let without_areas: BiomeRegenerationDraft = serde_json::from_value(without_areas).unwrap();
	assert!(without_areas.exclusion_areas.is_none());
	let revision = fixture.engine.session().revision();
	let plan = fixture
		.engine
		.session()
		.preview_biome(revision, &draft, &fixture.rule, &fixture.catalog, None)
		.unwrap();
	assert_eq!(plan.cells().len(), 1);
	assert_eq!(plan.cells()[0].scene_id, fixture.world);
	assert_eq!(plan.cells()[0].placements.len(), 3);
	fixture.engine.apply_biome(revision, plan).unwrap();
	assert_eq!(
		fixture.engine.session().project().biome_assignments.len(),
		1
	);
	fixture.command(Command::Undo).unwrap();
	assert!(
		fixture
			.engine
			.session()
			.project()
			.biome_assignments
			.is_empty()
	);
	assert_eq!(fixture.document(&fixture.world).entities.len(), 1);
}

#[test]
fn keep_as_manual_preserves_identity_and_excludes_the_candidate() {
	let mut fixture = Fixture::new();
	let draft = fixture.draft();
	let revision = fixture.engine.session().revision();
	let plan = fixture
		.engine
		.session()
		.preview_biome(revision, &draft, &fixture.rule, &fixture.catalog, None)
		.unwrap();
	let key = plan.cells()[1].placements[0].key.clone();
	let candidate = plan.cells()[1].placements[0].candidate;
	fixture.engine.apply_biome(revision, plan).unwrap();
	fixture
		.command(Command::SwitchScene {
			scene_id: fixture.west.clone(),
		})
		.unwrap();
	fixture
		.command(Command::Select {
			keys: vec![key.as_str().into()],
		})
		.unwrap();
	let moved = Command::TranslateSelection {
		delta: [0.0, 0.25, 0.0],
		snap: false,
	};
	assert!(fixture.command(moved.clone()).is_err());
	let revision = fixture.engine.session().revision();
	fixture
		.engine
		.keep_biome_foliage(revision, &fixture.west, &key)
		.unwrap();
	fixture.command(moved).unwrap();
	let manual = by_key(&fixture.document(&fixture.west), &key).clone();
	assert!(manual.biome_provenance.is_none());
	assert!(manual.foliage_instance.is_some());
	let assignment = fixture
		.engine
		.session()
		.project()
		.biome_assignments
		.iter()
		.find(|entry| entry.scene_id == fixture.west)
		.unwrap();
	assert!(assignment.excludes(candidate));
	fixture
		.command(Command::SwitchScene {
			scene_id: fixture.world.clone(),
		})
		.unwrap();
	let revision = fixture.engine.session().revision();
	let plan = fixture
		.engine
		.session()
		.preview_biome(revision, &draft, &fixture.rule, &fixture.catalog, None)
		.unwrap();
	assert!(
		plan.cells()[1]
			.placements
			.iter()
			.all(|plant| plant.key != key && plant.candidate != candidate)
	);
	fixture.engine.apply_biome(revision, plan).unwrap();
	assert_eq!(by_key(&fixture.document(&fixture.west), &key), &manual);
	assert!(
		fixture
			.document(&fixture.west)
			.entities
			.iter()
			.any(|entity| entity.key == support::key("manual-tree"))
	);
}

#[test]
fn foreign_and_stale_plans_do_not_mutate_the_workspace() {
	let mut fixture = Fixture::new();
	let draft = fixture.draft();
	let revision = fixture.engine.session().revision();
	let plan = fixture
		.engine
		.session()
		.preview_biome(revision, &draft, &fixture.rule, &fixture.catalog, None)
		.unwrap();
	let world = fixture.document(&fixture.world);
	let mut foreign = EngineBuilder::new(
		world.as_ref().clone(),
		fixture.engine.session().project().clone(),
	)
	.with_scenes(vec![
		(
			fixture.west.clone(),
			fixture.document(&fixture.west).as_ref().clone(),
		),
		(
			fixture.east.clone(),
			fixture.document(&fixture.east).as_ref().clone(),
		),
	])
	.build()
	.unwrap();
	assert!(foreign.apply_biome(revision, plan).is_err());
	let plan = fixture
		.engine
		.session()
		.preview_biome(revision, &draft, &fixture.rule, &fixture.catalog, None)
		.unwrap();
	fixture
		.command(Command::Rename {
			key: key("ground").as_str().into(),
			name: "Ground".into(),
		})
		.unwrap();
	assert!(fixture.engine.apply_biome(revision, plan).is_err());
	assert!(
		fixture
			.engine
			.session()
			.project()
			.biome_assignments
			.is_empty()
	);
	let mut wet = fixture.rule.clone();
	wet.moisture = Some([0.1, 1.0]);
	assert!(
		fixture
			.engine
			.session()
			.preview_biome(
				fixture.engine.session().revision(),
				&draft,
				&wet,
				&fixture.catalog,
				None,
			)
			.is_err()
	);
}

fn by_key<'a>(document: &'a SceneData, key: &EntityKey) -> &'a EntityData {
	document
		.entities
		.iter()
		.find(|entity| &entity.key == key)
		.unwrap()
}

#[test]
fn legacy_model_alias_without_a_foliage_marker_reserves_spacing() {
	let mut fixture = Fixture::new();
	fixture.catalog.assets[0].aliases = vec!["models/legacy-oak.glb".into()];
	let mut draft = fixture.draft();
	draft.cell_ids.clear();
	let bounds = RegionBounds {
		min: [0.0, -1.0, 0.0],
		max: [10.0, 5.0, 10.0],
	};
	draft.bounds = Some(bounds);
	draft.exclusion_areas = None;
	let (_, mut candidates) = fixture.rule.candidates(&fixture.world, bounds).unwrap();
	let [x, z] = candidates.next().unwrap().position_xz;
	let mut world = (*fixture.document(&fixture.world)).clone();
	let old = EntityData::new(key("legacy"), "Legacy Oak", "models/LEGACY-oak.glb").with_transform(
		engine_core::scene_data::TransformData {
			position: [x, 0.0, z],
			..Default::default()
		},
	);
	assert!(old.asset_id.is_none() && old.foliage_instance.is_none());
	world.entities.push(old);
	let project = ProjectData::for_scene_with_id(
		"Biome World",
		fixture.world.clone(),
		"scenes/world.json",
		&world,
	)
	.unwrap();
	let engine = Engine::new(world, project).unwrap();
	let plan = engine
		.session()
		.preview_biome(0, &draft, &fixture.rule, &fixture.catalog, None)
		.unwrap();
	let plants = &plan.cells()[0].placements;
	assert!(!plants.is_empty());
	assert!(plants.iter().all(|plant| {
		plant.candidate != 0
			&& (plant.position[0] - x).hypot(plant.position[2] - z)
				>= fixture.rule.minimum_spacing_metres
	}));
}

#[test]
fn moisture_requires_the_actual_active_terrain_support_and_skips_the_bridge() {
	use engine_core::{
		biome::BiomeMoisture,
		collider::ColliderInteraction,
		components::{ComponentId, NO_MESH_PATH, TerrainTileComponent, TerrainTileSettings},
		terrain::{DrainageAsset, DrainageSource, TerrainTile, WatershedTiles, compute_drainage},
		world::PreparedTerrainColliders,
	};
	use std::sync::Arc;

	let mut fixture = Fixture::new();
	fixture.rule.rule_id = AssetId::new("8f883975-5753-49a9-81c4-11dba62570b1").unwrap();
	fixture.rule.density_per_square_metre = 0.24;
	fixture.rule.moisture = Some([0.0, 1.0]);
	fixture.rule.surface_layers = 1;
	fixture.rule.elevation = [-1.0, 0.5];
	let mut draft = fixture.draft();
	draft.cell_ids.clear();
	draft.bounds = Some(RegionBounds {
		min: [0.0, -1.0, 0.0],
		max: [10.0, 10.0, 10.0],
	});
	draft.exclusion_areas = None;
	draft.drainage = Some(AssetId::generate());
	let terrain_revision = AssetId::generate();
	let tile = Arc::new(TerrainTile {
		terrain_id: AssetId::generate(),
		grid: [0, 0],
		columns: 3,
		rows: 3,
		cell_size: [5.0; 2],
		layers: vec![],
		heights: [0.0; 9].into(),
		diagonals: [0; 4].into(),
		weights: [[255, 0, 0, 0]; 9].into(),
	});
	let mosaic = WatershedTiles::new(vec![(terrain_revision.clone(), Arc::clone(&tile))]).unwrap();
	let field = compute_drainage(mosaic.grid(), &[], || false).unwrap();
	let drainage = DrainageAsset::new(
		mosaic.drainage_layout(),
		vec![DrainageSource::new(terrain_revision.clone(), &"12".repeat(32)).unwrap()],
		None,
		vec![],
		field,
	)
	.unwrap();
	let moisture =
		BiomeMoisture::new(&drainage, &drainage.layout, &drainage.sources, [0.0; 2]).unwrap();
	assert_eq!(
		moisture.sample_on_terrain([5.0, 5.0], &terrain_revision),
		Some(0.0)
	);
	assert_eq!(
		moisture.sample_on_terrain([5.0, 5.0], &AssetId::generate()),
		None
	);
	let mut ground =
		EntityData::new(key("wet-ground"), "Wet ground", NO_MESH_PATH).with_renderable(false);
	ground.terrain_tile = Some(Box::new(TerrainTileComponent {
		id: ComponentId::new("terrain").unwrap(),
		enabled: true,
		settings: TerrainTileSettings {
			asset_id: terrain_revision.clone(),
			max_walkable_slope_degrees: 45.0,
			interaction: Default::default(),
		},
	}));
	let bridge = entity("bridge", [2.5, 1.0, 5.0]).with_collider(Some(ColliderData::Box {
		half_extents: [2.5, 0.2, 5.0],
		offset: [0.0; 3],
		interaction: ColliderInteraction {
			layers: 2,
			..Default::default()
		},
	}));
	let make_engine = |objects| {
		let scene = scene(objects);
		let project = ProjectData::for_scene_with_id(
			"Biome World",
			fixture.world.clone(),
			"scenes/world.json",
			&scene,
		)
		.unwrap();
		Engine::new(scene, project).unwrap()
	};
	let engine = make_engine(vec![ground.clone(), bridge.clone()]);
	let snapshot = engine.session().capture_biome(0, &fixture.world).unwrap();
	let prepared = PreparedTerrainColliders::new([(
		ground.key.clone(),
		terrain_revision,
		tile.heightfield(45.0, Default::default()).unwrap(),
	)])
	.unwrap();
	let wet = snapshot
		.preview(
			&draft,
			&fixture.rule,
			&fixture.catalog,
			Some(&moisture),
			Some(&prepared),
		)
		.unwrap();
	assert!(!wet.cells()[0].placements.is_empty());
	assert!(
		wet.cells()[0]
			.placements
			.iter()
			.all(|plant| plant.position[0] > 5.0 && plant.position[1] == 0.0)
	);
	let mut dry_rule = fixture.rule.clone();
	dry_rule.moisture = None;
	dry_rule.surface_layers = u32::MAX;
	dry_rule.elevation = [-1.0, 10.0];
	let mut dry_draft = draft.clone();
	dry_draft.drainage = None;
	let dry = snapshot
		.preview(
			&dry_draft,
			&dry_rule,
			&fixture.catalog,
			None,
			Some(&prepared),
		)
		.unwrap();
	assert!(
		dry.cells()[0]
			.placements
			.iter()
			.any(|plant| plant.position[0] < 5.0 && plant.position[1] > 1.0)
	);

	let mut component_disabled = ground.clone();
	component_disabled.terrain_tile.as_mut().unwrap().enabled = false;
	ground.collision_enabled = false;
	for disabled_ground in [ground, component_disabled] {
		let disabled = make_engine(vec![disabled_ground, bridge.clone()]);
		let snapshot = disabled.session().capture_biome(0, &fixture.world).unwrap();
		assert!(matches!(
			snapshot.preview(&draft, &fixture.rule, &fixture.catalog, Some(&moisture), Some(&prepared)),
			Err(error) if error.contains("active terrain")
		));
	}
}

#[test]
#[ignore = "local CPU benchmark; run in release with --ignored --nocapture"]
fn measure_biome_regeneration() {
	use std::{hint::black_box, time::Instant};

	let mut fixture = Fixture::new();
	fixture.rule.density_per_square_metre = 3.0;
	fixture.rule.minimum_spacing_metres = 0.3;
	let draft = fixture.draft();
	for trial in 1..=3 {
		let revision = fixture.engine.session().revision();
		let started = Instant::now();
		let plan = black_box(
			fixture
				.engine
				.session()
				.preview_biome(revision, &draft, &fixture.rule, &fixture.catalog, None)
				.unwrap(),
		);
		let preview_us = started.elapsed().as_micros();
		let candidates: usize = plan.cells().iter().map(|cell| cell.considered).sum();
		let rejected: usize = plan.cells().iter().map(|cell| cell.rejected).sum();
		let placements: usize = plan.cells().iter().map(|cell| cell.placements.len()).sum();
		let surface = plan.surface_checks();
		let spacing = plan.spacing_checks();
		let started = Instant::now();
		fixture.engine.apply_biome(revision, plan).unwrap();
		let apply_us = started.elapsed().as_micros();
		println!(
			"trial={trial} candidates={candidates} rejected={rejected} placements={placements} +			surface_checks={surface} spacing_checks={spacing} preview_us={preview_us} apply_us={apply_us}",
		);
		fixture.command(Command::Undo).unwrap();
	}
}
