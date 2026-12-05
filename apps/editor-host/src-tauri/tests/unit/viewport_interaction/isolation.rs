use super::*;

fn isolate(workspace: &EditorWorkspace, enabled: bool) -> ViewportActionDto {
	ViewportActionDto::SetSelectionIsolation {
		scene_id: workspace.backend.session().active_scene_id().clone(),
		expected_generation: workspace.generation,
		expected_revision: workspace.backend.session().revision(),
		enabled,
	}
}

fn parent(workspace: &mut EditorWorkspace, key: &str, parent: Option<&str>) {
	command(
		workspace,
		Command::Reparent {
			key: key.into(),
			parent: parent.map(Into::into),
			keep_world: false,
		},
	);
}

fn excluded(view: &ViewportInteraction) -> Vec<String> {
	view.hidden_meshes()
		.into_iter()
		.flat_map(|set| {
			set.iter()
				.map(|key| key.as_str().to_owned())
				.collect::<Vec<_>>()
		})
		.collect()
}

#[test]
fn branches_follow_reparenting_without_changing_manual_restrictions_or_play() {
	let fixture = Fixture::new(5);
	let mut workspace = fixture.open();
	parent(&mut workspace, "entity-1", Some("entity-0"));
	parent(&mut workspace, "entity-2", Some("entity-1"));
	select(&mut workspace, &["entity-0", "entity-3"]);
	let mut view = controller(&mut workspace);
	let revision = workspace.backend.session().revision();
	for (key, picking) in [("entity-1", false), ("entity-2", true)] {
		view.action(
			ViewportActionDto::SetMeshRestriction {
				key: EntityKey::new(key).unwrap(),
				scene_id: workspace.backend.session().active_scene_id().clone(),
				expected_generation: workspace.generation,
				picking,
				restricted: true,
			},
			&mut workspace,
			EXTENT,
		)
		.unwrap();
	}
	view.action(isolate(&workspace, true), &mut workspace, EXTENT)
		.unwrap();
	assert_eq!(workspace.backend.session().revision(), revision);
	assert_eq!(excluded(&view), ["entity-1", "entity-4"]);
	select(&mut workspace, &["entity-2"]);
	parent(&mut workspace, "entity-2", None);
	view.sync(&mut workspace).unwrap();
	assert_eq!(excluded(&view), ["entity-1", "entity-2", "entity-4"]);
	command(&mut workspace, Command::StartPlay);
	view.sync(&mut workspace).unwrap();
	assert!(!view.isolating());
	assert!(view.hidden_meshes().is_none());
	command(&mut workspace, Command::StopPlay);
	view.sync(&mut workspace).unwrap();
	assert!(view.isolating());
	view.action(isolate(&workspace, false), &mut workspace, EXTENT)
		.unwrap();
	assert_eq!(excluded(&view), ["entity-1"]);
	assert_eq!(view.state().pick_locked_meshes[0].as_str(), "entity-2");
}

#[test]
fn stale_selection_is_rejected_and_removing_the_last_root_restores_the_scene() {
	let fixture = Fixture::new(2);
	let mut workspace = fixture.open();
	let mut view = controller(&mut workspace);
	select(&mut workspace, &["entity-0"]);
	let stale = isolate(&workspace, true);
	select(&mut workspace, &["entity-1"]);
	assert!(view.action(stale, &mut workspace, EXTENT).is_err());
	assert!(!view.isolating());
	view.action(isolate(&workspace, true), &mut workspace, EXTENT)
		.unwrap();
	assert_eq!(excluded(&view), ["entity-0"]);
	command(&mut workspace, Command::DeleteSelection);
	view.sync(&mut workspace).unwrap();
	assert!(!view.isolating());
	assert!(view.hidden_meshes().is_none());
}
