use super::*;
use crate::{
	EntityKey, SceneData,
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
