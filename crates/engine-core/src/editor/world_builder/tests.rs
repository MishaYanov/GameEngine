use super::*;
mod navigation;
use std::sync::atomic::AtomicBool;
fn input() -> GenerationInput {
	GenerationInput {
		world: "active".into(),
		terrain_id: Some(AssetId::generate()),
		textures: ["starter:meadow", "starter:dirt"]
			.into_iter()
			.map(|key| (key.into(), AssetId::generate()))
			.collect(),
		..Default::default()
	}
}
fn plan(recipe: &WorldRecipe) -> GenerationPlan {
	generate(recipe, &input(), &AtomicBool::new(false)).unwrap()
}
#[test]
fn crossroads_keeps_routes_open_and_carves_a_seamless_river() {
	let r = crossroads();
	let p = plan(&r);
	assert!(p.blocked.is_empty(), "{:?}", p.blocked);
	assert_eq!(p.tiles.len(), 4);
	assert_eq!(
		p.placements.iter().filter(|x| x.bucket == "homes").count(),
		8,
		"{:?}",
		p.warnings
	);
	assert!(p.placements.iter().any(|x| x.entry == "inn"));
	assert!(
		p.placements
			.iter()
			.any(|x| x.position == [-10., 0., -8.] && x.yaw.abs() < 0.01)
	);
	assert!(
		p.placements
			.iter()
			.all(|x| x.position[0].abs() >= 4. && x.position[2].abs() >= 2.5)
	);
	assert_eq!(p.rivers.len(), 1);
	assert!(p.rivers[0].water.geometry().unwrap().vertices.len() > 10);
	assert!(
		p.trails
			.iter()
			.any(|t| t.section.as_ref().is_some_and(|s| s.sidewalks.len() > 5))
	);
	let (left, right) = (&p.tiles[2].tile, &p.tiles[3].tile);
	let i = left.columns as usize * 26;
	assert_eq!(left.heights[i + 32], right.heights[i]);
	assert!(right.heights[i] < -0.79);
}

#[test]
fn distant_eraser_does_not_resample_a_curved_river() {
	let mut recipe = crossroads();
	recipe
		.drawings
		.retain(|d| d.road == "river" || d.layer == "ground");
	let before = plan(&recipe);
	recipe.drawings.push(Drawing {
		kind: "erase".into(),
		layer: "paths".into(),
		id: "clear".into(),
		width: 4.,
		points: vec![ControlPoint {
			id: "p".into(),
			..Default::default()
		}],
		..Default::default()
	});
	let after = plan(&recipe);
	assert_eq!(after.rivers.len(), 1);
	assert_eq!(after.rivers[0].water, before.rivers[0].water);
	recipe.drawings.last_mut().unwrap().points[0].z = 26.;
	let cut = plan(&recipe);
	assert_eq!(cut.rivers.len(), 2);
}

#[test]
fn transition_is_reproducible_and_thins_only_the_biome_edges() {
	let mut recipe = crossroads();
	recipe
		.drawings
		.retain(|d| d.layer == "ground" || d.layer == "trees");
	let soft = plan(&recipe);
	let again = plan(&recipe);
	assert_eq!(soft.placements, again.placements);
	assert!(
		soft.tiles[0]
			.tile
			.weights
			.iter()
			.any(|w| w[0] > 0 && w[1] > 0)
	);
	for d in &mut recipe.drawings {
		d.transition = 0.;
	}
	let hard = plan(&recipe);
	assert!(hard.placements.len() > soft.placements.len());
	assert!(
		!hard.tiles[0]
			.tile
			.weights
			.iter()
			.any(|w| w[0] > 0 && w[1] > 0)
	);
}

#[test]
fn river_building_and_road_rules_fail_before_generation() {
	let mut r = crossroads();
	r.terrain = false;
	assert!(r.validate().unwrap_err().contains("river"));
	r.terrain = true;
	r.drawings
		.iter_mut()
		.find(|d| d.road == "river")
		.unwrap()
		.height = -1.;
	assert!(r.validate().unwrap_err().contains("river"));
	let mut r = crossroads();
	r.buckets
		.iter_mut()
		.find(|b| b.id == "homes")
		.unwrap()
		.entries[0]
		.floors = 2;
	assert!(r.validate().unwrap_err().contains("stairs"));
	let mut r = crossroads();
	r.drawings
		.iter_mut()
		.find(|d| d.road == "street")
		.unwrap()
		.road = "bridge".into();
	assert!(r.validate().unwrap_err().contains("two points"));
	let mut r = crossroads();
	r.drawings[0].transition = f32::NAN;
	assert!(r.validate().is_err());
	let plan = plan(&crossroads());
	let street = plan.trails.iter().find_map(|t| t.section.as_ref()).unwrap();
	street.sidewalk_collider().unwrap().validate().unwrap();
}

#[test]
fn default_recipe_is_valid() {
	forest().validate().unwrap();
}

#[test]
fn curved_streets_require_clear_level_sidewalks_and_forward_facing_joins() {
	let mut recipe = forest();
	recipe.terrain = false;
	recipe.drawings.retain(|d| d.layer == "paths");
	recipe.pins.clear();
	let road = &mut recipe.drawings[0];
	road.road = "street".into();
	road.width = 2.;
	road.points = [[-2., 0.], [0., 0.], [1.5, 1.5]]
		.into_iter()
		.enumerate()
		.map(|(i, [x, z])| ControlPoint {
			id: format!("bend-{i}"),
			x,
			z,
			..Default::default()
		})
		.collect();
	let mut data = input();
	data.floors.push([-6., -6., 6., 6., 0.]);
	let cancel = AtomicBool::new(false);
	let plan = generate(&recipe, &data, &cancel).unwrap();
	let section = plan.trails[0].section.as_ref().unwrap();
	let [x, _, z] = section.sidewalks[1][0];
	// A raised slab touching only the outer tip of the join.
	data.floors
		.push([x - 0.05, z - 0.05, x + 0.05, z + 0.05, 1.]);
	assert!(generate(&recipe, &data, &cancel).is_err());
	data.floors.pop();
	let end = &mut recipe.drawings[0].points[2];
	end.x = 0.;
	end.z = 2.;
	// A right angle on a two-metre approach folds the inner sidewalk back on itself.
	assert!(generate(&recipe, &data, &cancel).is_err());
}

#[test]
fn only_bridges_cross_gaps_and_both_banks_must_support_the_deck() {
	let mut r = forest();
	r.terrain = false;
	r.drawings.retain(|d| d.layer == "paths");
	r.pins.clear();
	r.drawings[0].road = "bridge".into();
	r.drawings[0].width = 3.;
	let mut data = input();
	data.floors = vec![[-15., -5., -9., 5., 0.], [9., -5., 15., 5., 0.]];
	let cancel = AtomicBool::new(false);
	let plan = generate(&r, &data, &cancel).unwrap();
	assert!(plan.trails[0].section.as_ref().unwrap().bridge);
	r.drawings[0].road = "street".into();
	assert!(generate(&r, &data, &cancel).is_err());
	r.drawings[0].road = "bridge".into();
	data.floors.pop();
	assert!(generate(&r, &data, &cancel).is_err());
}

#[test]
fn weighted_meadow_paint_blends_deterministically_across_tile_edges() {
	let mut recipe = forest();
	recipe.pins.clear();
	recipe.drawings.retain(|d| d.layer == "ground");
	recipe.buckets[0].entries.push(BucketEntry {
		id: "dirt".into(),
		asset: "starter:dirt".into(),
		..Default::default()
	});
	let p = plan(&recipe);
	let again = plan(&recipe);
	let left = &p.tiles[0].tile;
	let right = &p.tiles[1].tile;
	assert_eq!(left.weights, again.tiles[0].tile.weights);
	assert!(left.weights.iter().any(|w| w[0] > 24 && w[1] > 24));
	assert!(
		left.weights
			.iter()
			.all(|w| w.iter().copied().map(u16::from).sum::<u16>() == 255)
	);
	for row in 0..left.rows as usize {
		assert_eq!(
			left.weights[(row + 1) * left.columns as usize - 1],
			right.weights[row * right.columns as usize]
		);
	}
}

#[test]
fn village_lots_face_their_street_and_keep_the_crossroads_clear() {
	let mut r = village();
	let p = plan(&r);
	assert!(p.blocked.is_empty(), "{:?}", p.blocked);
	assert_eq!(p.trails.len(), 3);
	let homes: Vec<_> = p
		.placements
		.iter()
		.filter(|p| p.bucket == "homes")
		.collect();
	assert_eq!(homes.len(), 8);
	for house in homes {
		assert!(house.position[0].abs() >= 10.);
		let facing = house.yaw.to_radians().cos();
		assert!(house.position[2] * facing < -7.);
	}
	r.buckets.last_mut().unwrap().entries[0].depth = Some(22.);
	assert!(r.validate().unwrap_err().contains("depth"));
}

#[test]
fn forest_has_one_walkable_gate_and_seamless_terrain() {
	let p = plan(&forest());
	assert_eq!(p.tiles.len(), 2);
	assert_eq!(p.trails.len(), 1);
	assert!(p.blocked.is_empty(), "{:?}", p.blocked);
	let gate = p
		.placements
		.iter()
		.filter(|p| p.entry == "gate")
		.collect::<Vec<_>>();
	assert_eq!(gate.len(), 1);
	assert_eq!(gate[0].position, [0., 0., 0.]);
	for kind in ["grass", "trees", "rocks", "walls", "fence"] {
		assert!(
			p.placements.iter().any(|p| p.bucket == kind),
			"{kind} missing"
		);
	}
	for point in p.placements.iter().filter(|p| p.entry != "gate") {
		assert!(point.position[0].abs() > 12. || point.position[2].abs() >= 1.3);
	}
	let [l, r] = [&p.tiles[0].tile, &p.tiles[1].tile];
	for z in 0..17 {
		assert_eq!(l.heights[z * 17 + 16], r.heights[z * 17]);
		assert_eq!(l.weights[z * 17 + 16], r.weights[z * 17]);
	}
	assert!(l.heights[2 * 17 + 16] > 1.);
	for t in &p.tiles {
		t.tile.validate().unwrap();
		assert_eq!(
			crate::terrain::TerrainTile::from_bytes(&t.tile.to_bytes().unwrap()).unwrap(),
			t.tile
		);
	}
	assert!(
		p.placements.len() > 80 && p.placements.len() <= 500,
		"{} placements",
		p.placements.len()
	);
}

fn sample_area(name: &str, lo: f32, hi: f32) -> Drawing {
	Drawing {
		id: name.into(),
		layer: "trees".into(),
		kind: "area".into(),
		density: 0.3,
		spacing: 1.,
		points: [[lo, -14.], [hi, -14.], [hi, 14.], [lo, 14.]]
			.into_iter()
			.enumerate()
			.map(|(i, [x, z])| ControlPoint {
				id: format!("a{i}"),
				x,
				z,
				..Default::default()
			})
			.collect(),
		..Default::default()
	}
}

fn woods() -> WorldRecipe {
	WorldRecipe {
		drawings: vec![sample_area("west", -31., -4.), sample_area("east", 4., 31.)],
		pins: vec![],
		..forest()
	}
}

#[test]
fn stable_ids_survive_portable_import_local_reroll_and_manual_detach() {
	let mut recipe = woods();
	let a = plan(&recipe);
	recipe.id = "copy".into();
	recipe.drawings.reverse();
	recipe.buckets.reverse();
	let imported = plan(&recipe);
	assert_eq!(a.placements, imported.placements);
	let keep = a.placements.iter().find(|p| p.drawing == "west").unwrap();
	recipe.pins.push(Pin {
		id: keep.id.clone(),
		drawing: keep.drawing.clone(),
		entry: keep.entry.clone(),
		position: Some(keep.position),
		scale: Some(keep.scale),
		yaw: Some(keep.yaw),
		..Default::default()
	});
	recipe.drawings[1].reroll += 1;
	let b = plan(&recipe);
	let subset = |p: &GenerationPlan, id: &str| {
		p.placements
			.iter()
			.filter(|p| p.drawing == id)
			.cloned()
			.collect::<Vec<_>>()
	};
	assert_eq!(subset(&a, "east"), subset(&b, "east"));
	assert_ne!(subset(&a, "west"), subset(&b, "west"));
	let pinned = b.placements.iter().find(|p| p.id == keep.id).unwrap();
	assert_eq!(pinned, keep);
	recipe.pins[0].detached = true;
	assert!(!plan(&recipe).placements.iter().any(|p| p.id == keep.id));
}

#[test]
fn terrain_uses_shared_edge_offsets_exactly_once_and_enforces_paint_limit() {
	let recipe = forest();
	let mut data = input();
	let base = plan(&recipe);
	for (grid, i) in [([0, 0], 2 * 17 + 16), ([1, 0], 2 * 17)] {
		let mut delta = vec![0.; 17 * 17];
		delta[i] = 2.;
		data.sculpt_deltas.insert(grid, delta);
	}
	let generate = |r: &WorldRecipe, i: &GenerationInput| generate(r, i, &AtomicBool::new(false));
	let after = generate(&recipe, &data).unwrap();
	for i in 0..2 {
		let index = 2 * 17 + if i == 0 { 16 } else { 0 };
		assert_eq!(
			after.tiles[i].tile.heights[index],
			base.tiles[i].tile.heights[index] + 2.
		);
	}
	data.sculpt_deltas.get_mut(&[0, 0]).unwrap()[2 * 17 + 16] = 3.;
	assert!(generate(&recipe, &data).is_err());
	data.sculpt_deltas.clear();
	let mut recipe = recipe;
	for n in 0..3 {
		let id = AssetId::generate();
		data.textures.insert(id.as_str().into(), id.clone());
		recipe.buckets[0].entries.push(BucketEntry {
			id: format!("layer{n}"),
			asset: id.as_str().into(),
			..Default::default()
		});
	}
	assert!(generate(&recipe, &data).unwrap_err().contains("four"));
}

#[test]
fn source_holes_erasers_and_protected_content_leave_space_for_the_player() {
	let mut recipe = woods();
	recipe.drawings.push(Drawing {
		kind: "erase".into(),
		layer: "trees".into(),
		id: "reserve".into(),
		width: 16.,
		points: vec![ControlPoint {
			x: -14.,
			z: 2.,
			id: "a".into(),
			..Default::default()
		}],
		..Default::default()
	});
	let mut data = input();
	data.exclusions.push([7., -16., 30., 16.]);
	let p = generate(&recipe, &data, &AtomicBool::new(false)).unwrap();
	assert!(!p.placements.is_empty());
	for placement in p.placements {
		let [x, _, z] = placement.position;
		assert!((x + 14.).hypot(z - 2.) >= 8.);
		assert!(!(7.0..=30.).contains(&x));
	}
	let mut data = input();
	data.spawns.push([0., 0.]);
	let p = generate(&forest(), &data, &AtomicBool::new(false)).unwrap();
	assert!(p.blocked.is_empty(), "{:?}", p.blocked);
	for placement in p.placements.iter().filter(|p| p.bucket == "trees") {
		let [x, _, z] = placement.position;
		assert!(x < -17. || x > 15. || z.abs() > 6.5);
	}
}

#[test]
fn surface_filters_and_brush_strokes_match_active_material() {
	let mut recipe = forest();
	recipe
		.drawings
		.retain(|d| d.layer == "ground" || d.layer == "grass");
	recipe.pins.clear();
	recipe.drawings[1].kind = "brush".into();
	recipe.drawings[1].points.truncate(1);
	recipe.drawings[1].points[0].x = 3.;
	recipe.drawings[1].points[0].z = 2.;
	recipe.drawings[1].width = 16.;
	recipe.drawings[1].surface = "starter:meadow".into();
	assert!(!plan(&recipe).placements.is_empty());
	recipe.drawings[1].surface = "starter:dirt".into();
	assert!(plan(&recipe).placements.is_empty());
	recipe.drawings[1].surface.clear();
	// A perfectly level field receives no upstream runoff.
	recipe.drawings[1].moisture = [0.1, 1.];
	assert!(plan(&recipe).placements.is_empty());
}

#[test]
fn invalid_geometry_bad_dependencies_and_cancellation_fail_before_publication() {
	let mut r = woods();
	r.drawings[0].points.swap(1, 2);
	assert!(r.validate().unwrap_err().contains("crosses"));
	let mut r = woods();
	r.drawings[1].points[1] = r.drawings[1].points[0].clone();
	assert!(r.validate().is_err());
	let mut r = forest();
	r.buckets[0].entries[0].asset = "starter:oak".into();
	assert!(r.validate().is_err());
	let mut r = woods();
	r.grid = 0.01;
	assert!(r.validate().is_err());
	assert!(
		generate(&forest(), &input(), &AtomicBool::new(true))
			.unwrap_err()
			.contains("cancelled")
	);
}

#[test]
fn curved_trail_clears_shoulders_and_allows_a_fixed_gate() {
	let mut r = forest();
	let path = r.drawings.iter_mut().find(|d| d.layer == "paths").unwrap();
	path.points.insert(
		1,
		ControlPoint {
			id: "centre".into(),
			x: 0.,
			z: 0.,
			..Default::default()
		},
	);
	path.points.push(ControlPoint {
		id: "bend".into(),
		x: 19.,
		z: 5.,
		..Default::default()
	});
	let p = plan(&r);
	assert!(p.blocked.is_empty(), "{:?}", p.blocked);
	let draft = crate::editor::trail::read_trail_recipe(&p.trails[0].glb).unwrap();
	assert!(draft.points.len() > 4);
	for plant in p
		.placements
		.iter()
		.filter(|p| matches!(p.bucket.as_str(), "trees" | "grass"))
	{
		assert!(!draft.is_clearance_point(plant.position));
	}
}

#[test]
fn generation_workload_metrics() {
	let repeat = if cfg!(debug_assertions) { 1 } else { 20 };
	let mut big = woods();
	big.bounds = [-128., -64., 128., 64.];
	big.grid = 1.;
	big.drawings.truncate(1);
	big.drawings[0].layer = "grass".into();
	big.drawings[0].spacing = 0.4;
	for p in &mut big.drawings[0].points {
		p.x = if p.x == -31. { -128. } else { 128. };
		p.z = p.z.signum() * 64.;
	}
	for recipe in [forest(), big] {
		let data = input();
		let mut samples = vec![];
		let mut count = 0;
		for _ in 0..repeat {
			let start = std::time::Instant::now();
			let p = generate(&recipe, &data, &AtomicBool::new(false)).unwrap();
			samples.push(start.elapsed());
			count = p.placements.len();
		}
		samples.sort();
		assert!(count > 200);
		println!(
			"{} placements across {:?}, {repeat} samples, median {:?}, p95 {:?}, max {:?}",
			count,
			recipe.bounds,
			samples[(repeat - 1) / 2],
			samples[(repeat * 95).div_ceil(100) - 1],
			samples[repeat - 1]
		);
	}
}

#[test]
fn independent_wall_strokes_join_and_one_segment_override_keeps_its_neighbours() {
	let mut recipe = woods();
	recipe.drawings = (0..6)
		.map(|i| Drawing {
			id: format!("side{i}"),
			layer: "walls".into(),
			kind: "line".into(),
			points: [0, 1]
				.into_iter()
				.map(|k| ControlPoint {
					id: format!("vertex{k}"),
					x: ((i + k) * 2) as f32,
					z: 3.,
					..Default::default()
				})
				.collect(),
			..Default::default()
		})
		.collect();
	let before = plan(&recipe);
	assert_eq!(before.placements.len(), 6);
	recipe.drawings[1].points[0].bucket = "fence".into();
	let after = plan(&recipe);
	assert_eq!(after.placements.len(), 6);
	assert_eq!(after.placements[1].entry, "fence");
	assert_eq!(after.placements[2..], before.placements[2..]);
	let mut data = input();
	data.protected_ids.insert(after.placements[1].id.clone());
	let protected = generate(&recipe, &data, &AtomicBool::new(false)).unwrap();
	assert_eq!(protected.placements.len(), 5);
	assert!(protected.blocked.is_empty());
}

#[test]
fn serialization_roundtrip_defaults_and_weighted_choice() {
	let mut recipe = woods();
	let text = serde_json::to_string(&recipe).unwrap();
	assert_eq!(recipe, serde_json::from_str(&text).unwrap());
	let initial = plan(&recipe);
	let count = |p: &GenerationPlan| p.placements.iter().filter(|p| p.entry == "pine").count();
	assert!(count(&initial) > 1);
	let trees = recipe
		.buckets
		.iter_mut()
		.find(|b| b.kind == "trees")
		.unwrap();
	trees.entries[0].weight = 1_000_000.;
	let biased = plan(&recipe);
	assert!(count(&biased) < count(&initial));
	recipe.drawings[0].asset = "pine".into();
	let fixed = plan(&recipe);
	assert!(
		fixed
			.placements
			.iter()
			.filter(|p| p.drawing == "west")
			.all(|p| p.entry == "pine")
	);
}

#[test]
fn world_grid_and_trail_budgets_fail_without_truncating_results() {
	let mut large = woods();
	large.drawings[0].density = 16.;
	large.drawings[1].density = 16.;
	large.bounds = [-256., -128., 256., 128.];
	large.drawings[0].points[0].x = -256.;
	large.drawings[0].points[3].x = -256.;
	assert!(
		generate(&large, &input(), &AtomicBool::new(false))
			.unwrap_err()
			.contains("candidate")
	);
	let mut invalid = forest();
	invalid.tile_size = 30.;
	assert!(
		invalid
			.validate()
			.unwrap_err()
			.contains("whole terrain tiles")
	);
}
