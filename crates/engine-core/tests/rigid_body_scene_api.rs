mod support;

use engine_core::{
	command::{EditorCommandDto, EditorCommandRequest, EditorSnapshotDto},
	dynamic_physics::{HingeDescriptor, HingeMotor, RigidBodyKind, RigidBodySettings},
	editor::EditorSession,
	project::ProjectData,
	rigid_body_scene::{ScenePhysics, SceneRigidBody},
	scene_catalog::SceneId,
	scene_data::ColliderData,
	simulation_session::{
		ActionWriter, GameModule, GameModuleFactory, InputFrame, SimulationAction,
		SimulationSession,
	},
	world::RuntimeWorld,
};
use std::sync::Arc;
use support::{entity, key, scene};

fn crate_scene() -> (ProjectData, Arc<engine_core::SceneData>) {
	let mut floor = entity("floor", [0.0, -0.5, 0.0]);
	floor.collider = Some(ColliderData::Box {
		half_extents: [8.0, 0.5, 8.0],
		offset: [0.0; 3],
		interaction: Default::default(),
	});
	let mut falling_crate = entity("crate", [0.0, 2.0, 0.0]);
	falling_crate.collider = Some(ColliderData::OrientedBox {
		half_extents: [0.5; 3],
		offset: [0.0; 3],
		interaction: Default::default(),
	});
	let document = Arc::new(scene(vec![floor, falling_crate]));
	let mut project =
		ProjectData::for_scene("Rigid Body Fixture", "scenes/main.json", &document).unwrap();
	project.rigid_body_scenes.push(ScenePhysics {
		scene_id: project.startup_scene_id.clone(),
		gravity: [0.0, -9.81, 0.0],
		bodies: vec![
			SceneRigidBody {
				entity: key("floor"),
				settings: RigidBodySettings {
					body_type: RigidBodyKind::Fixed,
					..Default::default()
				},
			},
			SceneRigidBody {
				entity: key("crate"),
				settings: Default::default(),
			},
		],
		hinges: Vec::new(),
	});
	(project, document)
}

#[test]
fn authored_rigid_body_falls_and_settles_in_shared_play_without_editing_the_scene() {
	let (project, authored) = crate_scene();
	let saved = project.to_json().unwrap();
	let reopened = ProjectData::from_json(&saved).unwrap();
	assert_eq!(reopened, project);
	reopened.validate_scene(&authored).unwrap();
	let mut session = SimulationSession::new(reopened, Arc::clone(&authored)).unwrap();
	let key = key("crate");
	assert!(session.needs_tick());
	assert_eq!(
		session.rigid_body_state(&key).unwrap().pose.translation[1],
		2.0
	);
	let outcome = session.tick(1.0 / 60.0).unwrap();
	assert!(outcome.changes.changed_entities.contains(&key));
	for _ in 0..240 {
		session.tick(1.0 / 60.0).unwrap();
	}
	let state = session.rigid_body_state(&key).unwrap();
	assert!((state.pose.translation[1] - 0.5).abs() < 0.03, "{state:?}");
	assert!(state.linear_velocity.iter().all(|axis| axis.abs() < 0.01));
	assert_eq!(
		session.document().entities[1].transform.position,
		state.pose.translation
	);
	assert_eq!(authored.entities[1].transform.position, [0.0, 2.0, 0.0]);
}

#[test]
fn absent_rigid_body_is_rejected_by_project_preflight_and_shared_play() {
	let (project, document) = crate_scene();
	let mut incomplete = (*document).clone();
	incomplete.entities.pop();
	assert!(
		project
			.validate_scene(&incomplete)
			.unwrap_err()
			.contains("crate does not exist")
	);
	let result = SimulationSession::new(project, Arc::new(incomplete));
	assert!(result.err().unwrap().contains("crate does not exist"));
}

#[test]
fn editor_project_command_adds_updates_and_removes_a_body_with_project_history() {
	let (mut project, document) = crate_scene();
	let hinge = HingeDescriptor {
		body1: key("floor"),
		body2: key("crate"),
		local_anchor1: [0.0, 2.5, 0.0],
		local_anchor2: [0.0; 3],
		local_axis: [0.0, 1.0, 0.0],
		limits: Some([0.0, 1.0]),
		motor: None,
	};
	project.rigid_body_scenes[0].hinges.push(hinge.clone());
	let mut document = (*document).clone();
	let mut prop = entity("prop", [4.0, 3.0, 0.0]);
	prop.collider = Some(ColliderData::Sphere {
		radius: 0.5,
		offset: [0.0; 3],
		interaction: Default::default(),
	});
	document.entities.push(prop);

	let mut editor = EditorSession::for_project(document, project.clone()).unwrap();
	let initial = editor_command(
		&mut editor,
		EditorCommandDto::Select {
			keys: vec!["prop".into()],
		},
	)
	.unwrap();
	let mut with_prop = project.clone();
	with_prop.rigid_body_scenes[0].bodies.push(SceneRigidBody {
		entity: key("prop"),
		settings: RigidBodySettings {
			mass: 3.0,
			continuous_collision: true,
			..Default::default()
		},
	});
	let added = editor_command(
		&mut editor,
		EditorCommandDto::SetProject {
			project: with_prop.clone(),
		},
	)
	.unwrap();
	assert_eq!(added.project, with_prop);
	assert!(added.project_dirty);
	assert!(added.scenes.iter().all(|scene| !scene.dirty));
	assert_eq!(added.scene_revision, initial.scene_revision);
	assert_eq!(added.selection, ["prop"]);
	assert_eq!(added.document, initial.document);
	assert_eq!(
		editor_command(&mut editor, EditorCommandDto::Undo)
			.unwrap()
			.project,
		project
	);
	assert!(!editor.is_dirty());
	assert_eq!(
		editor_command(&mut editor, EditorCommandDto::Redo)
			.unwrap()
			.project,
		with_prop
	);

	let mut updated = with_prop.clone();
	updated.rigid_body_scenes[0].bodies[2]
		.settings
		.initial_linear_velocity = [1.0, 0.0, 0.0];
	editor_command(
		&mut editor,
		EditorCommandDto::SetProject {
			project: updated.clone(),
		},
	)
	.unwrap();
	editor.mark_project_saved().unwrap();
	assert!(!editor.is_dirty());
	let manifest = ProjectData::from_json(&editor.project().to_json().unwrap()).unwrap();
	assert_eq!(manifest, updated);
	let mut reopened = EditorSession::for_project(added.document, manifest).unwrap();
	editor_command(&mut reopened, EditorCommandDto::StartPlay).unwrap();
	let tick = reopened.tick(1.0 / 60.0).unwrap();
	assert!(tick.changes.changed_entities.contains(&key("prop")));
	assert!(reopened.render_document().entities[2].transform.position[0] > 4.0);
	editor_command(&mut reopened, EditorCommandDto::StopPlay).unwrap();
	assert_eq!(
		reopened.snapshot().unwrap().document.entities[2]
			.transform
			.position,
		[4.0, 3.0, 0.0]
	);

	let saved = editor_command(
		&mut reopened,
		EditorCommandDto::SetProject {
			project: project.clone(),
		},
	)
	.unwrap();
	assert_eq!(saved.project, project);
	assert_eq!(saved.project.rigid_body_scenes[0].hinges, [hinge]);
	assert!(saved.project_dirty);
	assert_eq!(
		editor_command(&mut reopened, EditorCommandDto::Undo)
			.unwrap()
			.project,
		updated
	);
	assert!(!reopened.is_dirty());
}

#[test]
fn editor_project_command_rejects_invalid_bindings_without_dirtying_project() {
	let (mut project, document) = crate_scene();
	project.rigid_body_scenes[0].hinges.push(HingeDescriptor {
		body1: key("floor"),
		body2: key("crate"),
		local_anchor1: [0.0, 2.5, 0.0],
		local_anchor2: [0.0; 3],
		local_axis: [0.0, 1.0, 0.0],
		limits: None,
		motor: None,
	});
	let mut editor = EditorSession::for_project((*document).clone(), project.clone()).unwrap();
	let initial = editor.snapshot().unwrap();
	let mut orphaned_hinge = project.clone();
	orphaned_hinge.rigid_body_scenes[0].bodies.pop();
	let mut missing = project.clone();
	missing.rigid_body_scenes[0].bodies.push(SceneRigidBody {
		entity: key("missing"),
		settings: Default::default(),
	});
	let mut wrong_shape = project.clone();
	wrong_shape.rigid_body_scenes[0].bodies[0]
		.settings
		.body_type = RigidBodyKind::Dynamic;
	for (incoming, reason) in [
		(orphaned_hinge, "two distinct bodies"),
		(missing, "missing does not exist"),
		(wrong_shape, "Fixed bodies also accept"),
	] {
		let error = editor_command(
			&mut editor,
			EditorCommandDto::SetProject { project: incoming },
		)
		.unwrap_err();
		assert!(error.contains(reason), "{error}");
	}
	let error = editor
		.execute_command(EditorCommandRequest {
			expected_revision: editor.revision() + 1,
			command: EditorCommandDto::SetProject {
				project: project.clone(),
			},
		})
		.unwrap_err();
	assert!(error.contains("Revision conflict"), "{error}");
	let rejected = editor.snapshot().unwrap();
	assert_eq!(rejected.project, initial.project);
	assert_eq!(rejected.document, initial.document);
	assert_eq!(rejected.revision, initial.revision);
	assert_eq!(rejected.scene_revision, initial.scene_revision);
	assert!(!rejected.project_dirty);
	assert!(!rejected.can_undo);
	assert!(!rejected.can_redo);
}

#[test]
fn editor_hinge_add_update_and_remove_survive_history_save_and_play() {
	let (original, document, mut hinge) = door_scene();
	let mut editor = EditorSession::for_project(document, original.clone()).unwrap();
	let initial = editor.snapshot().unwrap();
	let mut with_hinge = original.clone();
	with_hinge.rigid_body_scenes[0].hinges.push(hinge.clone());
	let added = set_project(&mut editor, &with_hinge).unwrap();
	assert_eq!(added.project, with_hinge);
	assert!(added.project_dirty);
	assert_eq!(added.document, initial.document);
	assert_eq!(added.scene_revision, initial.scene_revision);
	assert!(!added.scenes[0].dirty);
	assert_eq!(
		editor_command(&mut editor, EditorCommandDto::Undo)
			.unwrap()
			.project,
		original
	);
	assert!(!editor.is_dirty());
	assert_eq!(
		editor_command(&mut editor, EditorCommandDto::Redo)
			.unwrap()
			.project,
		with_hinge
	);

	hinge.limits = Some([0.0, 1.2]);
	hinge.motor = Some(door_motor(0.9));
	let mut updated = with_hinge.clone();
	updated.rigid_body_scenes[0].hinges[0] = hinge;
	assert_eq!(set_project(&mut editor, &updated).unwrap().project, updated);
	assert_eq!(
		editor_command(&mut editor, EditorCommandDto::Undo)
			.unwrap()
			.project,
		with_hinge
	);
	assert_eq!(
		editor_command(&mut editor, EditorCommandDto::Redo)
			.unwrap()
			.project,
		updated
	);
	editor.mark_project_saved().unwrap();
	let saved = ProjectData::from_json(&editor.project().to_json().unwrap()).unwrap();
	assert_eq!(saved, updated);

	let mut reopened = EditorSession::for_project(initial.document.clone(), saved).unwrap();
	editor_command(&mut reopened, EditorCommandDto::StartPlay).unwrap();
	for _ in 0..180 {
		reopened.tick(1.0 / 60.0).unwrap();
	}
	let play = reopened.render_document();
	let [x, y, z] = play.entities[1].transform.position;
	assert!((x.hypot(z) - 1.0).abs() < 0.03, "pivot radius: {x}, {z}");
	assert!(y.abs() < 0.03, "pivot height: {y}");
	assert!(
		((-z).atan2(x) - 0.9).abs() < 0.06,
		"motor position: {x}, {z}"
	);
	editor_command(&mut reopened, EditorCommandDto::StopPlay).unwrap();
	assert_eq!(reopened.snapshot().unwrap().document, initial.document);

	assert_eq!(
		set_project(&mut reopened, &original).unwrap().project,
		original
	);
	assert!(reopened.is_dirty());
	assert_eq!(
		editor_command(&mut reopened, EditorCommandDto::Undo)
			.unwrap()
			.project,
		updated
	);
	assert!(!reopened.is_dirty());
	assert_eq!(
		editor_command(&mut reopened, EditorCommandDto::Redo)
			.unwrap()
			.project,
		original
	);
}

#[test]
fn editor_project_command_rejects_invalid_hinges_atomically() {
	let (original, mut document, hinge) = door_scene();
	// Rotate the frame around Y so its vertical axis stays aligned with the
	// door and its local X axis no longer aligns with the door's local X.
	document.entities[0].transform.rotation[1] = 0.5;
	let mut editor = EditorSession::for_project(document, original.clone()).unwrap();
	let initial = editor.snapshot().unwrap();
	let shifted_anchor = HingeDescriptor {
		local_anchor2: [-1.0, 0.2, 0.0],
		..hinge.clone()
	};
	let misaligned_axis = HingeDescriptor {
		local_axis: [1.0, 0.0, 0.0],
		..hinge.clone()
	};
	let reversed_limits = HingeDescriptor {
		limits: Some([0.8, 0.4]),
		..hinge.clone()
	};
	let outside_limits = HingeDescriptor {
		limits: Some([0.0, 0.3]),
		motor: Some(door_motor(0.9)),
		..hinge.clone()
	};
	let reversed_pair = HingeDescriptor {
		body1: hinge.body2.clone(),
		body2: hinge.body1.clone(),
		local_anchor1: hinge.local_anchor2,
		local_anchor2: hinge.local_anchor1,
		..hinge.clone()
	};
	for (hinges, reason) in [
		(vec![shifted_anchor], "anchors must start within 5 cm"),
		(vec![misaligned_axis], "axes must align in world space"),
		(vec![reversed_limits], "maximum hinge angle"),
		(vec![outside_limits], "target hinge angle"),
		(
			vec![hinge.clone(), reversed_pair],
			"without an existing hinge",
		),
	] {
		let mut candidate = original.clone();
		candidate.rigid_body_scenes[0].hinges = hinges;
		let error = set_project(&mut editor, &candidate).unwrap_err();
		assert!(error.contains(reason), "{error}");
	}
	let mut fixed_pair = original.clone();
	fixed_pair.rigid_body_scenes[0].bodies[1].settings.body_type = RigidBodyKind::Fixed;
	fixed_pair.rigid_body_scenes[0].hinges.push(hinge);
	let error = set_project(&mut editor, &fixed_pair).unwrap_err();
	assert!(error.contains("must be dynamic"), "{error}");
	let final_snapshot = editor.snapshot().unwrap();
	assert_eq!(final_snapshot.project, original);
	assert_eq!(final_snapshot.document, initial.document);
	assert_eq!(final_snapshot.revision, initial.revision);
	assert_eq!(final_snapshot.scene_revision, initial.scene_revision);
	assert!(!final_snapshot.project_dirty);
	assert!(!final_snapshot.can_undo);
	assert!(!final_snapshot.can_redo);
}

fn door_scene() -> (ProjectData, engine_core::SceneData, HingeDescriptor) {
	let mut frame = entity("frame", [0.0; 3]);
	frame.collider = Some(ColliderData::OrientedBox {
		half_extents: [0.07, 1.0, 0.07],
		offset: [0.0; 3],
		interaction: Default::default(),
	});
	let mut door = entity("door", [1.0, 0.0, 0.0]);
	door.collider = Some(ColliderData::OrientedBox {
		half_extents: [1.0, 1.0, 0.075],
		offset: [0.0; 3],
		interaction: Default::default(),
	});
	let document = scene(vec![frame, door]);
	let mut project =
		ProjectData::for_scene("Hinge Fixture", "scenes/main.json", &document).unwrap();
	project.rigid_body_scenes.push(ScenePhysics {
		scene_id: project.startup_scene_id.clone(),
		gravity: [0.0, -9.81, 0.0],
		bodies: vec![
			SceneRigidBody {
				entity: key("frame"),
				settings: RigidBodySettings {
					body_type: RigidBodyKind::Fixed,
					..Default::default()
				},
			},
			SceneRigidBody {
				entity: key("door"),
				settings: RigidBodySettings {
					mass: 20.0,
					..Default::default()
				},
			},
		],
		hinges: Vec::new(),
	});
	let hinge = HingeDescriptor {
		body1: key("frame"),
		body2: key("door"),
		local_anchor1: [0.0; 3],
		local_anchor2: [-1.0, 0.0, 0.0],
		local_axis: [0.0, 1.0, 0.0],
		limits: None,
		motor: None,
	};
	(project, document, hinge)
}

fn door_motor(target_angle: f32) -> HingeMotor {
	HingeMotor {
		target_angle,
		stiffness: 100.0,
		damping: 20.0,
		max_force: 1000.0,
	}
}

fn set_project(
	editor: &mut EditorSession,
	project: &ProjectData,
) -> Result<EditorSnapshotDto, String> {
	editor_command(
		editor,
		EditorCommandDto::SetProject {
			project: project.clone(),
		},
	)
}

fn editor_command(
	editor: &mut EditorSession,
	command: EditorCommandDto,
) -> Result<EditorSnapshotDto, String> {
	editor.execute(EditorCommandRequest {
		expected_revision: editor.revision(),
		command,
	})
}

#[test]
fn a_conflicting_world_action_rolls_back_the_document_and_the_solver() {
	let (project, authored) = crate_scene();
	let mut session =
		SimulationSession::with_factory(project, Arc::clone(&authored), &ConflictingBodyModule)
			.unwrap();
	let key = key("crate");
	let before = session.rigid_body_state(&key);
	assert!(
		session
			.tick(1.0 / 60.0)
			.unwrap_err()
			.contains("Only the rigid body solver may move crate")
	);
	assert_eq!(session.document(), authored);
	assert_eq!(session.rigid_body_state(&key), before);
}

struct ConflictingBodyModule;

impl GameModuleFactory for ConflictingBodyModule {
	fn create(&self, _: &ProjectData, _: &SceneId) -> Result<Box<dyn GameModule>, String> {
		Ok(Box::new(Self))
	}
}

impl GameModule for ConflictingBodyModule {
	fn needs_tick(&self, _: &InputFrame) -> bool {
		true
	}

	fn plan(
		&self,
		_: &RuntimeWorld,
		_: &InputFrame,
		_: f32,
		actions: &mut ActionWriter<'_>,
	) -> Result<(), String> {
		actions.push(SimulationAction::SetLocalPosition {
			entity: key("crate"),
			position: [0.0, 5.0, 0.0],
		})
	}
}
