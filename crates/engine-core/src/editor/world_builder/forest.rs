//! Ready-to-edit two-tile fixture. All entries can be replaced in the library.
use super::*;

fn entry(id: &str, weight: f32, radius: f32, scale: [f32; 2]) -> BucketEntry {
	BucketEntry {
		id: id.into(),
		asset: format!("starter:{id}"),
		weight,
		radius,
		scale,
		..Default::default()
	}
}
fn wall(id: &str, role: &str, length: f32) -> BucketEntry {
	BucketEntry {
		role: role.into(),
		length,
		..entry(id, 1., 0.15, [1., 1.])
	}
}
fn bucket(kind: &str, name: &str, entries: Vec<BucketEntry>) -> AssetBucket {
	AssetBucket {
		id: kind.into(),
		kind: kind.into(),
		name: name.into(),
		entries,
	}
}
fn shape(id: &str, layer: &str, kind: &str, points: &[[f32; 2]]) -> Drawing {
	Drawing {
		id: id.into(),
		layer: layer.into(),
		kind: kind.into(),
		points: points
			.iter()
			.enumerate()
			.map(|(i, &[x, z])| ControlPoint {
				id: format!("p{i}"),
				x,
				z,
				..Default::default()
			})
			.collect(),
		..Default::default()
	}
}

/// A pair of streets with an open crossroads and eight editable lots.
/// All houses share one bucket, so replacing a style updates every unpinned lot.
pub fn village() -> WorldRecipe {
	let mut recipe = forest();
	recipe.id = "village".into();
	recipe.name = "Crossroads Village".into();
	recipe.pins.clear();
	recipe
		.drawings
		.retain(|d| matches!(d.layer.as_str(), "ground" | "grass" | "trees"));
	let houses = AssetBucket {
		id: "homes".into(),
		..bucket(
			"structures",
			"Village houses",
			vec![
				BucketEntry {
					length: 6.,
					depth: Some(5.),
					..entry("cottage", 3., 0., [1., 1.])
				},
				BucketEntry {
					length: 7.,
					depth: Some(5.),
					..entry("workshop", 2., 0., [1., 1.])
				},
			],
		)
	};
	recipe.layers.insert(
		1,
		Layer {
			id: houses.id.clone(),
			name: houses.name.clone(),
			bucket: houses.id.clone(),
			enabled: true,
		},
	);
	recipe.buckets.push(houses);
	recipe
		.layers
		.retain(|l| !matches!(l.id.as_str(), "mountains" | "rocks" | "walls"));
	for (id, ends) in [
		("main-road", [[-30., 0.], [30., 0.]]),
		("north-lane", [[0., -14.], [0., -1.5]]),
		("south-lane", [[0., 1.5], [0., 14.]]),
	] {
		recipe.drawings.push(Drawing {
			width: 3.,
			shoulder: 0.6,
			..shape(id, "paths", "line", &ends)
		});
	}
	for (side, z) in [("north", -7.5), ("south", 7.5)] {
		for (i, x) in [-21., -10., 10., 21.].into_iter().enumerate() {
			recipe.drawings.push(shape(
				&format!("{side}-{}", i + 1),
				"homes",
				"point",
				&[[x, z]],
			));
		}
	}
	recipe
}

/// The playable sample keeps a level central plaza, two clear travel axes and
/// entrances facing the main road. Every feature remains an editable drawing.
pub fn crossroads() -> WorldRecipe {
	let mut world = village();
	world.id = "crossroads".into();
	world.name = "Crossroads".into();
	world.bounds = [-32., -32., 32., 32.];
	world.grid = 1.;
	world
		.drawings
		.retain(|d| matches!(d.layer.as_str(), "homes" | "paths"));
	world
		.buckets
		.iter_mut()
		.find(|b| b.id == "homes")
		.unwrap()
		.entries
		.push(BucketEntry {
			length: 6.,
			depth: Some(8.),
			floors: 2,
			asset: "starter:cottage".into(),
			..entry("inn", 1., 0., [1., 1.])
		});
	for d in &mut world.drawings {
		match d.id.as_str() {
			"north-lane" => d.points[0].z = -26.,
			"south-lane" => d.points[1].z = 22.,
			_ if d.layer == "homes" => {
				let p = &mut d.points[0];
				if p.x.abs() > 20. {
					p.x = p.x.signum() * 22.;
				}
				p.z = p.z.signum() * 8.;
				d.asset = match d.id.as_str() {
					"north-2" | "south-3" | "south-1" => "cottage",
					"north-1" | "south-4" => "inn",
					_ => "workshop",
				}
				.into();
			}
			_ => {}
		}
	}
	world.drawings.push(shape(
		"meadow",
		"ground",
		"area",
		&[[-32., -32.], [32., -32.], [32., 32.], [-32., 32.]],
	));
	world.buckets.push(AssetBucket {
		id: "loam".into(),
		..bucket(
			"ground",
			"Forest floor",
			vec![entry("dirt", 1., 0., [1., 1.])],
		)
	});
	for (side, x) in [("west", -1.), ("east", 1.)] {
		let grove = [
			[6. * x, -13.],
			[31. * x, -13.],
			[31. * x, -31.],
			[6. * x, -31.],
		];
		world.drawings.push(Drawing {
			bucket: "loam".into(),
			transition: 5.,
			..shape(&format!("soil-{side}"), "ground", "area", &grove)
		});
		world.drawings.push(Drawing {
			spacing: 3.,
			density: 0.105,
			transition: 5.,
			..shape(&format!("grove-{side}"), "trees", "area", &grove)
		});
		world.drawings.push(Drawing {
			spacing: 0.7,
			density: 0.26,
			transition: 3.,
			..shape(
				&format!("bank-{side}"),
				"grass",
				"area",
				&[[5. * x, 13.], [31. * x, 13.], [31. * x, 28.], [5. * x, 28.]],
			)
		});
	}
	world.drawings.push(Drawing {
		width: 2.5,
		road: "street".into(),
		..shape(
			"forest-road",
			"paths",
			"line",
			&[
				[-28., -25.],
				[-14., -28.],
				[0., -26.],
				[15., -25.],
				[28., -28.],
			],
		)
	});
	world.drawings.push(Drawing {
		width: 4.,
		height: 0.8,
		road: "river".into(),
		..shape(
			"river",
			"paths",
			"line",
			&[[-30., 26.], [-17., 28.], [0., 26.], [16., 28.], [30., 25.]],
		)
	});
	world
}

pub fn forest() -> WorldRecipe {
	let buckets = vec![
		bucket("ground", "Meadow", vec![entry("meadow", 1., 0., [1., 1.])]),
		bucket(
			"mountains",
			"Mountain ridge",
			vec![entry("boulder", 1., 0.8, [0.8, 1.6])],
		),
		bucket("paths", "Dirt path", vec![entry("dirt", 1., 0., [1., 1.])]),
		bucket(
			"walls",
			"Stone walls",
			vec![
				wall("wall", "body", 2.),
				wall("gate", "gate", 3.),
				wall("post", "corner", 0.25),
				BucketEntry {
					id: "cap".into(),
					weight: 0.001,
					..wall("post", "body", 0.5)
				},
			],
		),
		AssetBucket {
			id: "fence".into(),
			..bucket(
				"walls",
				"Wood fence",
				vec![wall("fence", "body", 2.), wall("post", "corner", 0.25)],
			)
		},
		bucket(
			"trees",
			"Woodland",
			vec![
				entry("oak", 3., 1.6, [0.83, 1.27]),
				entry("pine", 2., 1.2, [0.95, 1.48]),
			],
		),
		bucket(
			"rocks",
			"Stones",
			vec![
				entry("rock", 3., 0.45, [0.6, 1.4]),
				entry("boulder", 1., 0.9, [0.7, 1.25]),
			],
		),
		bucket(
			"grass",
			"Wildflowers",
			vec![
				entry("grass", 5., 0.26, [0.69, 1.4]),
				entry("flowers", 1., 0.2, [0.68, 1.18]),
			],
		),
		bucket(
			"structures",
			"Landmarks",
			vec![entry("crate", 1., 0.8, [1., 1.])],
		),
	];
	let layers = buckets
		.iter()
		.filter(|b| b.id != "fence")
		.map(|b| Layer {
			id: b.id.clone(),
			name: b.name.clone(),
			bucket: b.id.clone(),
			enabled: true,
		})
		.collect();
	let world = [[-32., -16.], [32., -16.], [32., 16.], [-32., 16.]];
	let mut perimeter = shape(
		"perimeter",
		"walls",
		"area",
		&[
			[-16., -5.5],
			[0., -5.5],
			[0., -1.5],
			[0., 1.5],
			[0., 5.5],
			[-16., 5.5],
		],
	);
	perimeter.points[2].asset = "gate".into();
	perimeter.points[4].bucket = "fence".into();
	let mut forest = shape("woodland", "trees", "area", &world);
	forest.holes.push(
		shape(
			"clearing",
			"trees",
			"area",
			&[[-17., -6.5], [15., -6.5], [15., 6.5], [-17., 6.5]],
		)
		.points
		.into_iter()
		.map(|mut p| {
			p.id = format!("inner-{}", p.id);
			p
		})
		.collect(),
	);
	forest.spacing = 3.;
	forest.density = 0.086;
	forest.slope = [0., 32.];
	WorldRecipe {
		id: "forest".into(),
		name: "Forest Clearing".into(),
		seed: 4289,
		terrain: true,
		erosion: 2,
		buckets,
		layers,
		drawings: vec![
			shape("meadow", "ground", "area", &world),
			Drawing {
				height: 4.,
				width: 7.,
				roughness: 0.22,
				density: 0.045,
				spacing: 1.5,
				..shape(
					"ridge",
					"mountains",
					"line",
					&[[-22., -11.], [-5., -12.], [13., -12.], [24., -10.]],
				)
			},
			Drawing {
				width: 1.8,
				shoulder: 0.4,
				..shape("track", "paths", "line", &[[-12., 0.], [12., 0.]])
			},
			perimeter,
			forest,
			Drawing {
				density: 0.028,
				spacing: 1.4,
				..shape(
					"outcrop",
					"rocks",
					"area",
					&[[8., 7.], [24., 7.], [27., 13.], [5., 14.]],
				)
			},
			Drawing {
				density: 0.195,
				spacing: 0.42,
				cluster: 4.,
				slope: [0., 40.],
				..shape("wildflowers", "grass", "area", &world)
			},
		],
		pins: vec![Pin {
			id: "perimeter:p2:0".into(),
			drawing: "perimeter".into(),
			entry: "gate".into(),
			position: Some([0., 0., 0.]),
			..Default::default()
		}],
		..Default::default()
	}
}
