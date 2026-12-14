use super::*;
use runtime::npc_navigation::{
	NAVIGATION_SCHEMA_VERSION, NavigationBake, NavigationGate, SceneNavigation, WalkableCell,
};

#[test]
fn navigation_overlay_shows_the_bake_and_tracks_authored_gate_collision() {
	let fixture = Fixture::new(2);
	let mut workspace = fixture.open();
	let mut document = (*workspace.backend.session().authored_document()).clone();
	document.entities[0].collider = Some(runtime::scene_data::ColliderData::Box {
		half_extents: [0.1, 1.0, 1.0],
		offset: [0.0, 1.0, 0.0],
		interaction: Default::default(),
	});
	let left = EntityKey::new("left").unwrap();
	let right = EntityKey::new("right").unwrap();
	document.entities[0].parent = Some(document.entities[1].key.clone());
	document.navigation = Some(
		SceneNavigation::new(NavigationBake {
			schema_version: NAVIGATION_SCHEMA_VERSION,
			cells: vec![
				WalkableCell {
					id: left.clone(),
					min: [0.0, 0.0],
					max: [2.0, 2.0],
					floor_y: 0.0,
					ceiling_y: 2.5,
					surface: None,
				},
				WalkableCell {
					id: right.clone(),
					min: [2.0, 0.0],
					max: [4.0, 2.0],
					floor_y: 0.0,
					ceiling_y: 2.5,
					surface: None,
				},
			],
			gates: vec![NavigationGate {
				entity: document.entities[0].key.clone(),
				cells: [left, right],
				opening: None,
			}],
			followers: Vec::new(),
		})
		.unwrap(),
	);
	workspace
		.backend
		.replace_document(document.clone())
		.unwrap();
	let mut view = controller(&mut workspace);
	let before = view.visuals(&workspace, EXTENT, 1.0).unwrap().lines.len();
	view.action(
		ViewportActionDto::SetNavigationDebug { visible: true },
		&mut workspace,
		EXTENT,
	)
	.unwrap();
	let closed = view.visuals(&workspace, EXTENT, 1.0).unwrap();
	assert_eq!(closed.lines.len(), before + 9);
	let closed_portal = closed.lines[before];
	assert!(closed_portal.depth_test);
	assert_eq!(closed_portal.start, [2.0, 0.025, 0.0]);
	assert_eq!(closed_portal.end, [2.0, 0.025, 2.0]);
	assert!(closed_portal.color[0] > closed_portal.color[1]);

	document.entities[1].active = false;
	workspace.backend.replace_document(document).unwrap();
	view.sync(&mut workspace).unwrap();
	let opened = view.visuals(&workspace, EXTENT, 1.0).unwrap();
	assert_eq!(opened.lines.len(), before + 9);
	assert!(opened.lines[before].color[1] > opened.lines[before].color[0]);
	view.action(
		ViewportActionDto::SetNavigationDebug { visible: false },
		&mut workspace,
		EXTENT,
	)
	.unwrap();
	assert_eq!(
		view.visuals(&workspace, EXTENT, 1.0).unwrap().lines.len(),
		before
	);
}
