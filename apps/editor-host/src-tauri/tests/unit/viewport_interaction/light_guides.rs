use super::*;
use runtime::scene_data::LightKind;

#[test]
fn point_light_guide_tracks_range_and_stays_in_scene_editing() {
	let fixture = Fixture::new(0);
	let mut workspace = fixture.open();
	command(
		&mut workspace,
		Command::CreateLight {
			light_kind: LightKind::Point,
		},
	);
	let mut view = controller(&mut workspace);
	view.settings.tool = ViewportTool::Hand;
	view.target_indices.clear();
	let mut light = workspace
		.backend
		.session()
		.authored_document()
		.projected_lights()
		.unwrap()
		.remove(0);

	for (position, range) in [(light.position, light.range), ([2.0, 3.0, -4.0], 7.5)] {
		light.position = position;
		light.range = range;
		command(
			&mut workspace,
			Command::UpsertLight {
				light: light.clone(),
			},
		);
		let visuals = view.visuals(&workspace, EXTENT, 1.0).unwrap();
		visuals.validate().unwrap();
		assert_eq!(visuals.lines.len(), 96);
		for line in visuals.lines {
			assert!(!line.depth_test);
			for point in [line.start, line.end] {
				let distance = Vec3::from_array(point).distance(Vec3::from_array(position));
				assert!((distance - range).abs() < 1e-4);
			}
		}
	}

	view.settings.view = ViewportView::Game;
	assert_eq!(
		view.visuals(&workspace, EXTENT, 1.0).unwrap(),
		EditorVisuals::default()
	);
	view.settings.view = ViewportView::Scene;
	view.camera_preview_active = true;
	assert_eq!(
		view.visuals(&workspace, EXTENT, 1.0).unwrap(),
		EditorVisuals::default()
	);
	view.camera_preview_active = false;
	select(&mut workspace, &[]);
	assert!(view
		.visuals(&workspace, EXTENT, 1.0)
		.unwrap()
		.lines
		.is_empty());
}

#[test]
fn directional_light_guide_follows_parent_pose_and_enabled_state() {
	let fixture = Fixture::new(1);
	let mut workspace = fixture.open();
	command(
		&mut workspace,
		Command::CreateLight {
			light_kind: LightKind::Directional,
		},
	);
	let key = workspace.backend.session().selection()[0].clone();
	let parent = "entity-0";
	command(
		&mut workspace,
		Command::Reparent {
			key: key.as_str().to_owned(),
			parent: Some(parent.into()),
			keep_world: false,
		},
	);
	command(
		&mut workspace,
		Command::SetTransforms {
			edits: vec![TransformEditDto {
				key: parent.into(),
				transform: TransformDto {
					position: [2.0, 1.0, -1.0],
					rotation: [0.0, std::f32::consts::FRAC_PI_2, 0.0],
					scale: [1.0; 3],
				},
			}],
			space: TransformSpace::Local,
			snap: false,
		},
	);
	select(&mut workspace, &[key.as_str()]);
	let document = workspace.backend.session().authored_document();
	let light = document.projected_lights().unwrap().remove(0);
	let component_id = document
		.entities
		.iter()
		.find(|entity| entity.key == key)
		.unwrap()
		.light
		.as_ref()
		.unwrap()
		.id
		.clone();
	let mut view = controller(&mut workspace);
	view.settings.tool = ViewportTool::Hand;
	view.target_indices.clear();

	let visuals = view.visuals(&workspace, EXTENT, 1.0).unwrap();
	visuals.validate().unwrap();
	assert_eq!(visuals.lines.len(), 5);
	let shaft = visuals.lines[0];
	let start = Vec3::from_array(shaft.start);
	let aim = (Vec3::from_array(shaft.end) - start).normalize();
	assert!(start.abs_diff_eq(Vec3::from_array(light.position), 1e-5));
	assert!(aim.abs_diff_eq(Vec3::from_array(light.direction), 1e-5));

	command(
		&mut workspace,
		Command::SetObjectActive {
			key: parent.into(),
			active: false,
		},
	);
	assert!(view
		.visuals(&workspace, EXTENT, 1.0)
		.unwrap()
		.lines
		.is_empty());
	command(
		&mut workspace,
		Command::SetObjectActive {
			key: parent.into(),
			active: true,
		},
	);
	assert_eq!(
		view.visuals(&workspace, EXTENT, 1.0).unwrap().lines.len(),
		5
	);
	command(
		&mut workspace,
		Command::SetComponentEnabled {
			key: key.as_str().to_owned(),
			component_id,
			enabled: false,
		},
	);
	assert!(view
		.visuals(&workspace, EXTENT, 1.0)
		.unwrap()
		.lines
		.is_empty());
}
