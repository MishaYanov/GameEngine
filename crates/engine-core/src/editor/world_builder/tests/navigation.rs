use super::*;
use crate::{
	EntityKey, SceneData,
	collider::{ColliderInteraction, ColliderPart, CompoundData, ConvexHullData},
	components::{ComponentId, NO_MESH_PATH, TerrainTileComponent, TerrainTileSettings},
	scene_data::{CURRENT_SCHEMA_VERSION, ColliderData, EntityData, TransformData},
	world::PreparedTerrainColliders,
};
use glam::{Mat4, Quat, Vec3};

fn empty() -> SceneData {
	SceneData {
		schema_version: CURRENT_SCHEMA_VERSION,
		bindings: Default::default(),
		entities: vec![],
		camera: Default::default(),
		default_game_camera: None,
		environment: Default::default(),
		lights: vec![],
		organization: Default::default(),
		navigation: None,
	}
}

fn entity(id: String) -> EntityData {
	EntityData::new(EntityKey::new(id).unwrap(), "Test", NO_MESH_PATH).with_renderable(false)
}

fn block(scene: &mut SceneData, position: [f32; 3], yaw: f32, half: [f32; 3], offset: [f32; 3]) {
	let mut e = entity(format!("object-{}", scene.entities.len()));
	e.transform = TransformData::from_matrix(Mat4::from_rotation_translation(
		Quat::from_rotation_y(yaw.to_radians()),
		position.into(),
	))
	.unwrap();
	e.collider = Some(ColliderData::OrientedBox {
		half_extents: half,
		offset,
		interaction: Default::default(),
	});
	scene.entities.push(e);
}
#[test]
fn generated_route_uses_terrain_and_obstacles_across_the_gate() {
	let mut p = plan(&forest());
	let mut scene = empty();
	let mut fields = vec![];
	for t in &p.tiles {
		let mut e = entity(format!("terrain-{}", t.tile.grid[0]));
		let id = AssetId::generate();
		e.transform.position = t.origin;
		e.terrain_tile = Some(Box::new(TerrainTileComponent {
			id: ComponentId::new("terrain-tile").unwrap(),
			enabled: true,
			settings: TerrainTileSettings {
				asset_id: id.clone(),
				max_walkable_slope_degrees: 45.,
				interaction: Default::default(),
			},
		}));
		fields.push((
			e.key.clone(),
			id,
			t.tile.heightfield(45., Default::default()).unwrap(),
		));
		scene.entities.push(e);
	}
	for object in &p.placements {
		let (half, offset) = match object.entry.as_str() {
			"gate" => {
				for z in [-1.36, 1.36] {
					block(
						&mut scene,
						[0., 0., z],
						object.yaw,
						[0.15, 1.46, 0.195],
						[0., 1.46, 0.],
					);
				}
				([1.5, 0.145, 0.195], [0., 2.65, 0.])
			}
			"wall" | "fence" => ([1., 1., 0.195], [0., 1., 0.]),
			"post" | "cap" => ([0.25, 1.1, 0.25], [0., 1.1, 0.]),
			"oak" | "pine" => ([0.17, 1.375, 0.17], [0., 1.375, 0.]),
			"rock" | "boulder" => ([0.6, 0.4, 0.52], [0., 0.36, 0.]),
			_ => continue,
		};
		block(
			&mut scene,
			object.position,
			object.yaw,
			half.map(|v| v * object.scale),
			offset.map(|v| v * object.scale),
		);
	}
	let terrain = PreparedTerrainColliders::new(fields).unwrap();
	let nav = check_navigation(&scene, &mut p, &terrain).unwrap();
	assert!(nav.is_some(), "{:?}", p.warnings);
	assert!(p.blocked.is_empty(), "{:?}", p.blocked);
	block(
		&mut scene,
		[0., 0., 0.],
		0.,
		[0.25, 1.5, 16.],
		[0., 1.5, 0.],
	);
	check_navigation(&scene, &mut p, &terrain).unwrap();
	assert!(!p.blocked.is_empty(), "{:?}", p.warnings);
}

#[test]
fn route_floors_follow_ancestor_activation_in_child_first_order() {
	let mut scene = empty();
	block(&mut scene, [-5., 0., 0.], 0., [2., 0.2, 2.], [0.; 3]);
	block(&mut scene, [0.; 3], 0., [2., 0.2, 2.], [0.; 3]);
	let mut root = entity("root".into());
	root.transform.position = [5., 0., 0.];
	let parent = entity("parent".into()).with_parent(Some(root.key.clone()));
	scene.entities[1].parent = Some(parent.key.clone());
	scene.entities.extend([parent, root]);
	let mut p = plan(&forest());
	p.trails.clear();
	for active in [true, false, true] {
		scene.entities[3].active = active;
		let nav = check_navigation(&scene, &mut p, &PreparedTerrainColliders::default())
			.unwrap()
			.unwrap_or_else(|| panic!("{:?}", p.warnings));
		let cells = &nav.source().cells;
		assert!(cells.iter().any(|cell| cell.max[0] < 0.));
		assert_eq!(cells.iter().any(|cell| cell.min[0] > 0.), active);
		assert!(scene.entities[1].active && scene.entities[2].active);
	}
	scene.entities.pop();
	scene.entities[2].active = false;
	assert!(scene.world_matrices_with_activation().is_err());
}

#[test]
fn support_follows_rotated_boxes_and_sloped_meshes() {
	let mut scene = empty();
	block(&mut scene, [0., 2., 0.], 40., [8., 0.2, 2.], [0.; 3]);
	let mut input = input();
	let floor = &scene.entities[0];
	assert!(input.add_floor(floor, floor.transform.matrix()).unwrap());
	let mesh = crate::collider::StaticTriMeshData::new(
		vec![[0., 0., 0.], [4., 2., 0.], [4., 2., 4.], [0., 0., 4.]],
		vec![0, 2, 1, 0, 3, 2],
	)
	.unwrap();
	let slope =
		entity("ramp".into()).with_collider(Some(ColliderData::StaticTriMesh(Box::new(mesh))));
	assert!(
		input
			.add_floor(&slope, Mat4::from_translation(Vec3::X * 10.))
			.unwrap()
	);
	let mut recipe = forest();
	recipe.terrain = false;
	recipe.pins.clear();
	recipe.drawings = [(0., 0.), (12., 1.), (7., 7.)]
		.into_iter()
		.enumerate()
		.map(|(i, (x, z))| Drawing {
			id: format!("crate{i}"),
			layer: "structures".into(),
			kind: "point".into(),
			points: vec![ControlPoint {
				id: "item".into(),
				x,
				z,
				..Default::default()
			}],
			..Default::default()
		})
		.collect();
	let p = generate(&recipe, &input, &AtomicBool::new(false)).unwrap();
	assert_eq!(p.placements.len(), 2);
	assert_eq!(p.blocked.len(), 1);
	assert!((p.placements[0].position[1] - 2.2).abs() < 1e-5);
	assert!((p.placements[1].position[1] - 1.).abs() < 1e-5);
	assert!(p.placements[1].normal[0] < 0.);
}

#[test]
fn equivalent_world_spheres_block_the_same_landmark_but_sensors_do_not() {
	let mut recipe = forest();
	recipe.pins.clear();
	recipe.drawings.retain(|d| d.layer == "ground");
	recipe.drawings.push(Drawing {
		id: "crate".into(),
		layer: "structures".into(),
		kind: "point".into(),
		points: vec![ControlPoint {
			id: "landmark".into(),
			x: -5.,
			z: 3.,
			..Default::default()
		}],
		..Default::default()
	});
	let sphere = |offset, radius, interaction| {
		entity("sphere".into()).with_collider(Some(ColliderData::Sphere {
			radius,
			offset: [offset, 0.5, 0.],
			interaction,
		}))
	};
	let at = |x| Mat4::from_translation(Vec3::new(x, 0., 3.));
	for (world, offset, radius) in [
		(at(-5.), 0., 1.),
		(at(1.), -6., 1.),
		(at(1.) * Mat4::from_scale(Vec3::new(2., 1., 1.)), -3., 0.5),
	] {
		let mut scene = input();
		scene
			.add_scene_object(&sphere(offset, radius, Default::default()), world)
			.unwrap();
		assert_eq!(scene.exclusions, [[-6., 2., -4., 4.]]);
		let plan = generate(&recipe, &scene, &AtomicBool::new(false)).unwrap();
		assert!(plan.placements.is_empty());
		assert_eq!(plan.blocked.len(), 1);
		assert!(plan.blocked[0].contains("overlaps protected object"));
	}
	let mut scene = input();
	for interaction in [
		ColliderInteraction {
			sensor: true,
			..Default::default()
		},
		ColliderInteraction {
			mask: 0,
			..Default::default()
		},
		ColliderInteraction {
			layers: 0,
			..Default::default()
		},
	] {
		scene
			.add_scene_object(&sphere(-6., 1., interaction), at(1.))
			.unwrap();
	}
	let mut disabled = sphere(-6., 1., Default::default());
	disabled.collision_enabled = false;
	scene.add_scene_object(&disabled, at(1.)).unwrap();
	assert!(scene.exclusions.is_empty());
	let plan = generate(&recipe, &scene, &AtomicBool::new(false)).unwrap();
	assert!(plan.blocked.is_empty());
	assert_eq!(plan.placements.len(), 1);
	assert_eq!(plan.placements[0].entry, "crate");
}

#[test]
fn compound_and_hull_exclusions_include_shared_and_part_offsets() {
	let mut scene = input();
	let world = Mat4::from_translation(Vec3::new(1., 0., 3.));
	let compound = CompoundData {
		offset: [-6., 0., 0.],
		parts: vec![
			ColliderPart::Sphere {
				radius: 1.,
				offset: [-2., 0., 0.],
			},
			ColliderPart::OrientedBox {
				half_extents: [1., 1., 2.],
				offset: [3., 0., 0.],
				rotation: [0.; 3],
			},
		],
		interaction: Default::default(),
	};
	let mut obstacle = entity("obstacle".into());
	obstacle.collider = Some(ColliderData::Compound(Box::new(compound)));
	scene.add_scene_object(&obstacle, world).unwrap();
	let mut hull =
		ConvexHullData::new(vec![[0., 0., 0.], [2., 0., 0.], [0., 2., 0.], [0., 0., 2.]]).unwrap();
	hull.offset = [-6., 0., 0.];
	obstacle.collider = Some(ColliderData::ConvexHull(Box::new(hull)));
	scene.add_scene_object(&obstacle, world).unwrap();
	assert_eq!(scene.exclusions, [[-8., 1., -1., 5.], [-5., 3., -3., 5.]]);
}
