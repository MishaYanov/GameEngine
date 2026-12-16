use super::*;
use engine_core::{
	InputState, Key,
	components::{PlayerControllerComponent, PlayerControllerSettings},
	input::GameInputBinding,
	material::MaterialFloat,
	scene_data::MaterialOverrideData,
	state_machine::SensorInput,
};

fn set(name: &str, value: f32, duration_ticks: u32) -> MachineAction {
	scalar(name, MaterialFloat::Saturation, value, duration_ticks)
}

fn scalar(name: &str, parameter: MaterialFloat, value: f32, duration_ticks: u32) -> MachineAction {
	MachineAction::SetMaterialFloat {
		entity: key(name),
		parameter,
		value,
		duration_ticks,
	}
}

fn pair() -> SceneData {
	let material = MaterialOverrideData {
		base_color_factor: [1.; 4],
		binding: None,
		saturation: Some(0.0),
		source_graph: None,
		pbr: None,
	};
	scene(vec![
		entity("left", [-1., 0., 0.]).with_material(Some(material.clone())),
		entity("right", [1., 0., 0.]).with_material(Some(material)),
	])
}

fn transition(ticks: u32, actions: Vec<MachineAction>) -> SceneData {
	let mut data = pair();
	let mut behavior = machine("logic", vec![set("left", 1.0, ticks)]);
	if !actions.is_empty()
		&& let NativeBehaviorSpec::StateMachine { definition } = &mut behavior.behavior
	{
		definition.states[0].transitions.push(TransitionDef {
			when: MachineTrigger::AfterTicks { ticks: 2 },
			next: "second".into(),
		});
		definition.states.push(StateDef {
			id: "second".into(),
			on_enter: actions,
			transitions: vec![],
		});
	}
	data.entities[0].native_behaviors.push(behavior);
	data
}

#[test]
fn saturation_is_transactional_fixed_step_state_without_world_edits() {
	let data = transition(20, vec![]);
	let mut run = session(data.clone());
	let initial_updates = run.world().matrix_updates();
	let left = key("left");
	let right = key("right");
	assert!(run.materials().is_empty());
	step(&mut run);
	let start = Arc::clone(run.materials());
	assert_eq!(start[&left].saturation, Some(0.));
	assert!(run.needs_tick());
	for index in 1..=20 {
		let outcome = run.tick(0.1).unwrap();
		assert!(outcome.changes.is_empty());
		assert!(outcome.materials_changed);
		assert_eq!(run.materials()[&left].saturation, Some(index as f32 / 20.));
		assert!(!run.materials().contains_key(&right));
		if index == 10 {
			run.set_paused(true);
			let paused = run.tick(2.).unwrap();
			assert_eq!(paused.steps, 0);
			assert!(!paused.materials_changed);
			assert_eq!(run.materials()[&left].saturation, Some(0.5));
			run.set_paused(false);
		}
	}
	assert!(!run.needs_tick());
	assert!(!run.tick(0.1).unwrap().materials_changed);
	assert_eq!(run.world().matrix_updates(), initial_updates);
	assert_eq!(run.world().data(), &data);
	assert_eq!(start[&left].saturation, Some(0.));
	assert!(session(data).materials().is_empty());
}

fn action_fixture(inside: bool) -> (ProjectData, SceneData) {
	let (mut project, fixture) = character_fixture();
	let mut data = (*fixture).clone();
	let player = data
		.entities
		.iter_mut()
		.find(|e| e.key == key("player"))
		.unwrap();
	player.player_controller = Some(Box::new(PlayerControllerComponent {
		id: ComponentId::new("player-controller").unwrap(),
		enabled: true,
		settings: PlayerControllerSettings {
			local: true,
			..Default::default()
		},
	}));
	let sensor = data
		.entities
		.iter_mut()
		.find(|e| e.key == key("sensor-zone"))
		.unwrap();
	if inside {
		sensor.transform.position[2] = 0.;
	}
	let mut behavior = machine("switch", vec![]);
	let NativeBehaviorSpec::StateMachine { definition } = &mut behavior.behavior else {
		unreachable!()
	};
	definition.inputs.push(SensorInput {
		id: "use".into(),
		actor: key("player"),
		sensor: key("sensor-zone"),
		action: Some("interact".into()),
		signal: Signal::Activated,
	});
	definition.states[0].transitions.push(TransitionDef {
		when: MachineTrigger::Signal {
			signal: Signal::Activated,
			source: None,
		},
		next: "active".into(),
	});
	definition.states.push(StateDef {
		id: "active".into(),
		on_enter: vec![set("left", 1., 2 * project.fixed_hz)],
		transitions: vec![],
	});
	sensor.native_behaviors.push(behavior);
	data.entities.extend(pair().entities);
	let mut profile = project.input_profile.clone().unwrap_or_default();
	profile.actions.retain(|binding| binding.id != "interact");
	profile.actions.push(GameInputBinding {
		id: "interact".into(),
		key: Key::E,
		animation_parameter: None,
	});
	project.input_profile = Some(profile.clone());
	(project, data)
}

#[test]
fn machine_action_requires_a_pressed_local_action_during_overlap_and_delivers_once() {
	for inside in [false, true] {
		let (project, data) = action_fixture(inside);
		let profile = project.input_profile.clone().unwrap();
		let disk = data.to_json().unwrap();
		let mut run =
			SimulationSession::new(project, Arc::new(SceneData::from_json(&disk).unwrap()))
				.unwrap();
		step(&mut run);
		step(&mut run);
		assert!(run.materials().is_empty());
		let scope = run.local_input_scope().unwrap();
		let mut keyboard = InputState::default();
		keyboard.press(Key::E);
		for seq in 1..=3 {
			assert!(
				run.submit_local_controls(&scope, seq, profile.resolve_keyboard(&keyboard))
					.unwrap()
			);
			step(&mut run);
			if seq == 1 {
				assert!(run.materials().is_empty());
			}
		}
		assert_eq!(run.materials().contains_key(&key("left")), inside);
		assert_eq!(snapshot(&run)["event_sequence"], u32::from(inside));
		if inside {
			assert_eq!(
				run.materials()[&key("left")].saturation,
				Some(1. / (2 * run.project().fixed_hz) as f32)
			);
		}
	}
}

#[test]
fn machine_sensor_checks_profile_and_resolved_layout_before_installing_controls() {
	use engine_core::{
		asset_catalog::AssetId,
		components::InputActionsRef,
		input::{
			ActionBinding, ConditionalInputLayout, InputActionMap, InputBindingOverride,
			InputLayoutCondition,
		},
		simulation_session::InputActionsResolver,
	};
	let (mut project, mut data) = action_fixture(true);
	project
		.input_profile
		.as_mut()
		.unwrap()
		.actions
		.retain(|binding| binding.id != "interact");
	let err = SimulationSession::new(project.clone(), Arc::new(data.clone()))
		.err()
		.unwrap();
	assert!(
		err.contains("interact") && err.contains("bound local button"),
		"{err}"
	);
	let actor = data
		.entities
		.iter_mut()
		.find(|e| e.key == key("player"))
		.unwrap();
	actor.player_controller.as_mut().unwrap().settings.input = InputActionsRef::Asset {
		asset_id: AssetId::generate(),
	};
	let mut run = SimulationSession::new(project, Arc::new(data)).unwrap();
	let resolver =
		|map: InputActionMap| -> InputActionsResolver { Arc::new(move |_| Ok(Some(map.clone()))) };
	let mut map = InputActionMap::starter();
	assert!(
		run.set_input_actions_resolver(&resolver(map.clone()))
			.unwrap_err()
			.contains("interact")
	);
	let button = map.actions.iter_mut().find(|b| b.id == "attack").unwrap();
	button.id = "interact".into();
	button.bindings.clear();
	assert!(
		run.set_input_actions_resolver(&resolver(map.clone()))
			.is_err()
	);
	map.layouts.push(ConditionalInputLayout {
		id: "walk".into(),
		label: "Walk".into(),
		when: InputLayoutCondition::CharacterGrounded { value: true },
		overrides: vec![InputBindingOverride {
			action_id: "interact".into(),
			bindings: vec![ActionBinding::Key { key: Key::E }],
		}],
	});
	run.set_input_actions_resolver(&resolver(map.clone()))
		.unwrap();
	assert!(
		run.set_input_actions_resolver(&resolver(InputActionMap::starter()))
			.is_err()
	);
	assert_eq!(run.input_action_map(), Some(&map));
}

#[test]
fn sensors_follow_virtual_attack_and_jump_outputs_instead_of_raw_button_names() {
	use engine_core::{
		asset_catalog::AssetId,
		input::{ControlGraph, control_action_types},
		simulation_session::ControlGraphResolver,
	};
	for (action, other) in [("attack", "jump"), ("jump", "attack")] {
		let (project, mut data) = action_fixture(true);
		let actor = data
			.entities
			.iter_mut()
			.find(|e| e.key == key("player"))
			.unwrap();
		actor
			.player_controller
			.as_mut()
			.unwrap()
			.settings
			.control_graph = Some(AssetId::generate());
		let sensor = data
			.entities
			.iter_mut()
			.find(|e| e.key == key("sensor-zone"))
			.unwrap();
		let NativeBehaviorSpec::StateMachine { definition } =
			&mut sensor.native_behaviors[0].behavior
		else {
			unreachable!()
		};
		definition.inputs[0].action = Some(action.into());
		let profile = project.input_profile.clone().unwrap();
		let resolver = |output: &str| -> ControlGraphResolver {
			let graph: ControlGraph = serde_json::from_value(serde_json::json!({
				"schema_version":1, "nodes":[
					{"id":"source","data":{"kind":"action","action":"interact","value":"button"}},
					{"id":"enabled","data":{"kind":"boolean","value":true}},
					{"id":"gated","data":{"kind":"gate","condition":"enabled","input":"source"}},
					{"id":"output","data":{"kind":output,"input":"gated"}}
				]
			}))
			.unwrap();
			let compiled = graph
				.compile(&control_action_types(None, &profile), None)
				.unwrap();
			Arc::new(move |_, _, _| Ok(Some(compiled.clone())))
		};
		let mut run = SimulationSession::new(project, Arc::new(data)).unwrap();
		assert!(
			run.set_control_graph_resolver(&resolver(other))
				.unwrap_err()
				.contains(action)
		);
		run.set_control_graph_resolver(&resolver(action)).unwrap();
		let mut keyboard = InputState::default();
		keyboard.press(Key::E);
		let scope = run.local_input_scope().unwrap();
		run.submit_local_controls(&scope, 1, profile.resolve_keyboard(&keyboard))
			.unwrap();
		step(&mut run);
		step(&mut run);
		assert_eq!(run.materials()[&key("left")].saturation, Some(0.));
	}
}

#[test]
fn retargets_sample_current_tick_identically_across_catch_up_and_replays() {
	let data = transition(10, vec![set("left", 0., 4), set("right", 0.8, 0)]);
	let mut a = session(data.clone());
	let mut b = session(data);
	for _ in 0..4 {
		step(&mut a);
	}
	for _ in 0..2 {
		assert_eq!(b.tick(0.2).unwrap().steps, 2);
	}
	assert_eq!(a.native_replay_state(), b.native_replay_state());
	let replay = a.native_replay_state();
	assert_eq!(replay["materials"][0]["key"], "left");
	assert_eq!(replay["materials"][1]["key"], "right");
	assert!(
		!replay
			.to_string()
			.contains(&a.runtime_handle(&key("left")).unwrap().world_id)
	);
	close(a.materials()[&key("left")].saturation.unwrap(), 0.15);
	close(a.materials()[&key("right")].saturation.unwrap(), 0.8);
	let mut repeat = session(transition(10, vec![set("left", 1., 10)]));
	repeat.tick(0.2).unwrap();
	repeat.tick(0.2).unwrap();
	close(repeat.materials()[&key("left")].saturation.unwrap(), 0.3);
}

#[test]
fn concurrent_surface_actions_start_from_authored_channels_and_replay_in_stable_order() {
	use engine_core::{
		asset_catalog::AssetId,
		material::{
			MaterialOverrides,
			definition::{MaterialBinding, MaterialDefinition, MaterialValue},
		},
		simulation_session::MaterialResolver,
	};
	let asset_id = AssetId::generate();
	let mut data = pair();
	let material = data.entities[0].material.as_mut().unwrap();
	material.binding = Some(MaterialBinding {
		asset_id: asset_id.clone(),
		overrides: [("normal_strength".into(), MaterialValue::Float(0.5))].into(),
	});
	let mut definition = MaterialDefinition::default();
	for (name, value) in [
		("saturation", 0.25),
		("normal_strength", 1.75),
		("emission_intensity", 2.),
	] {
		definition
			.parameters
			.insert(name.into(), MaterialValue::Float(value));
	}
	let resolver: MaterialResolver =
		Arc::new(move |_| Ok([(asset_id.clone(), definition.clone())].into()));
	let prepare = |mut scene: SceneData, reverse: bool| {
		let mut actions = vec![
			set("left", 1., 4),
			scalar("left", MaterialFloat::TextureContribution, 0., 2),
			scalar("left", MaterialFloat::NormalStrength, 1.5, 4),
			scalar("left", MaterialFloat::EmissionIntensity, 10., 4),
			scalar("left", MaterialFloat::Dissolve, 0.5, 2),
			scalar("left", MaterialFloat::Transparency, 0.75, 0),
			scalar("left", MaterialFloat::Reflection, 0.5, 2),
			scalar("left", MaterialFloat::Displacement, 1.5, 2),
		];
		if reverse {
			actions.reverse();
		}
		scene.entities[0]
			.native_behaviors
			.push(machine("logic", actions));
		let mut run = session(scene);
		run.set_material_resolver(&resolver).unwrap();
		run
	};
	let mut run = prepare(data.clone(), false);
	let mut batched = prepare(data, true);
	let left = key("left");
	step(&mut run);
	let first = Arc::clone(run.materials());
	assert_eq!(first.len(), 1);
	assert_eq!(
		first[&left],
		MaterialOverrides {
			saturation: Some(0.),
			reflection: Some(0.),
			displacement: Some(0.),
			texture_contribution: Some(1.),
			normal_strength: Some(0.5),
			emission_intensity: Some(2.),
			dissolve: Some(0.),
			transparency: Some(0.75),
		}
	);
	step(&mut run);
	assert_eq!(
		run.materials()[&left],
		MaterialOverrides {
			saturation: Some(0.25),
			reflection: Some(0.25),
			displacement: Some(0.75),
			texture_contribution: Some(0.5),
			normal_strength: Some(0.75),
			emission_intensity: Some(4.),
			dissolve: Some(0.25),
			transparency: Some(0.75),
		}
	);
	assert_eq!(batched.tick(0.2).unwrap().steps, 2);
	let replay = run.native_replay_state();
	assert_eq!(
		batched.native_replay_state()["materials"],
		replay["materials"]
	);
	let entries = replay["materials"].as_array().unwrap();
	assert_eq!(entries.len(), MaterialFloat::ALL.len());
	for (entry, parameter) in entries.iter().zip(MaterialFloat::ALL) {
		assert_eq!(entry["key"], "left");
		assert_eq!(
			entry[parameter.name()],
			serde_json::json!(run.materials()[&left].get(parameter))
		);
	}
	for _ in 0..3 {
		step(&mut run);
	}
	assert_eq!(run.materials()[&left].emission_intensity, Some(10.));
	assert_eq!(run.materials()[&left].normal_strength, Some(1.5));
	assert_eq!(first[&left].emission_intensity, Some(2.));
	assert!(!run.needs_tick());
}

#[test]
fn repeated_retargeted_and_cleared_channels_keep_independent_deadlines() {
	let mut data = transition(
		8,
		vec![
			scalar("left", MaterialFloat::EmissionIntensity, 9., 8),
			scalar("left", MaterialFloat::Dissolve, 0., 2),
			scalar("left", MaterialFloat::Transparency, 0., 0),
		],
	);
	let NativeBehaviorSpec::StateMachine { definition } =
		&mut data.entities[0].native_behaviors[0].behavior
	else {
		unreachable!()
	};
	definition.states[0].on_enter.extend([
		scalar("left", MaterialFloat::EmissionIntensity, 9., 8),
		scalar("left", MaterialFloat::Dissolve, 1., 8),
		scalar("left", MaterialFloat::Transparency, 1., 0),
	]);
	let mut run = session(data);
	let left = key("left");
	step(&mut run);
	assert_eq!(run.materials()[&left].transparency, Some(1.));
	for _ in 0..3 {
		step(&mut run);
	}
	let values = run.materials()[&left];
	assert_eq!(values.saturation, Some(0.375));
	assert_eq!(values.emission_intensity, Some(4.));
	assert_eq!(values.dissolve, Some(0.125));
	assert_eq!(values.transparency, None);
}

#[test]
fn rejected_catch_up_leaves_committed_material_and_deadline_untouched() {
	let data = transition(
		10,
		vec![
			set("right", 0.8, 0),
			scalar("left", MaterialFloat::NormalStrength, 2., 7),
			scalar("left", MaterialFloat::Transparency, 1., 0),
		],
	);
	let mut project = ProjectData::for_scene("Test", "main.json", &data).unwrap();
	project.fixed_hz = 20;
	let mut run = SimulationSession::with_factory(
		project,
		Arc::new(data),
		&FailLate {
			calls: Arc::new(AtomicUsize::new(0)),
			fail_at: 4,
		},
	)
	.unwrap();
	step(&mut run);
	let before = run.native_replay_state();
	let values = Arc::clone(run.materials());
	assert!(run.tick(0.15).is_err());
	assert!(run.paused());
	assert_eq!(run.tick_index(), 1);
	assert!(Arc::ptr_eq(&values, run.materials()));
	assert_eq!(run.native_replay_state()["materials"], before["materials"]);
}

#[test]
fn invalid_material_values_refuse_machine_and_scene_before_publication() {
	for invalid in [
		set("left", f32::NAN, 0),
		set("left", 1.1, 0),
		set("left", 0., MaterialFloat::MAX_DURATION_TICKS + 1),
		set("absent", 0.5, 0),
		scalar("left", MaterialFloat::EmissionIntensity, 16.01, 0),
		scalar("left", MaterialFloat::TextureContribution, -0.1, 0),
	] {
		assert!(transition(0, vec![invalid]).validate().is_err());
	}
	let mut missing_mesh = transition(10, vec![]);
	missing_mesh.entities[0].model_path = engine_core::components::NO_MESH_PATH.into();
	missing_mesh.entities[0].material = None;
	missing_mesh.entities[0].renderable = false;
	assert!(missing_mesh.validate().unwrap_err().contains("static mesh"));
	let mut action = serde_json::to_value(set("left", 1., 5)).unwrap();
	action["parameter"] = "unknown".into();
	assert!(serde_json::from_value::<MachineAction>(action).is_err());
}

#[test]
fn editor_stop_discards_overrides_and_keeps_authored_undo_history() {
	use engine_core::{
		command::{EditorCommandDto as Command, EditorCommandRequest},
		editor::EditorSession,
	};
	let mut editor = EditorSession::new(transition(20, vec![])).unwrap();
	let execute = |session: &mut EditorSession, command| {
		session.execute_command(EditorCommandRequest {
			expected_revision: session.revision(),
			command,
		})
	};
	let original = editor.authored_document();
	let mut material = original.entities[0].material.clone().unwrap();
	material.saturation = Some(0.25);
	execute(
		&mut editor,
		Command::SetMaterial {
			key: "left".into(),
			material: Some(material),
		},
	)
	.unwrap();
	let authored = editor.authored_document();
	execute(&mut editor, Command::StartPlay).unwrap();
	let step = 1. / f64::from(editor.project().fixed_hz);
	editor.tick(step).unwrap();
	assert_eq!(
		editor.play_materials().unwrap()[&key("left")].saturation,
		Some(0.25)
	);
	editor.tick(step).unwrap();
	assert!(
		editor.play_materials().unwrap()[&key("left")]
			.saturation
			.unwrap() > 0.25
	);
	assert!(execute(&mut editor, Command::Undo).is_err());
	execute(&mut editor, Command::StopPlay).unwrap();
	assert!(editor.play_materials().is_none());
	assert_eq!(editor.authored_document(), authored);
	execute(&mut editor, Command::Undo).unwrap();
	assert_eq!(editor.authored_document(), original);
	assert!(!editor.is_dirty());
	execute(&mut editor, Command::Redo).unwrap();
	assert_eq!(editor.authored_document(), authored);
}

#[test]
fn spawn_prepares_new_material_defaults_before_admitting_the_receiver() {
	use engine_core::{
		asset_catalog::AssetId,
		material::definition::{MaterialBinding, MaterialDefinition, MaterialValue},
		simulation_session::MaterialResolver,
	};

	let asset_id = AssetId::generate();
	let mut data = transition(2, vec![]);
	data.entities.truncate(1);
	let material = data.entities[0].material.as_mut().unwrap();
	material.saturation = None;
	material.binding = Some(MaterialBinding {
		asset_id: asset_id.clone(),
		overrides: BTreeMap::new(),
	});
	let prefab = PrefabData {
		schema_version: PrefabData::SCHEMA_VERSION,
		composition: Default::default(),
		entities: data.entities,
		gameplay: None,
		reference_slots: BTreeMap::new(),
	};
	let mut run = session(scene(vec![entity("original", [0.; 3])]));
	let prepare = |run: &SimulationSession| {
		run.prepare_runtime_spawn(&prefab, HASH, [0.; 3], None).unwrap()
	};
	let before = run.native_replay_state();
	let reject: MaterialResolver = Arc::new(|scene| {
		if scene.entities.len() > 1 {
			return Err("Missing material dependency".into());
		}
		Ok(BTreeMap::new())
	});
	let empty: MaterialResolver = Arc::new(|_| Ok(BTreeMap::new()));
	for resolver in [None, Some(reject), Some(empty)] {
		if let Some(resolver) = resolver {
			run.set_material_resolver(&resolver).unwrap();
		}
		let prepared = prepare(&run);
		assert!(run.commit_runtime_spawn(prepared).is_err());
		assert_eq!(run.world().data().entities.len(), 1);
		assert_eq!(run.native_replay_state(), before);
	}

	let resolve: MaterialResolver = Arc::new(move |scene| {
		if scene.entities.len() == 1 {
			return Ok(BTreeMap::new());
		}
		let mut definition = MaterialDefinition::default();
		definition.parameters.insert("saturation".into(), MaterialValue::Float(0.25));
		Ok([(asset_id.clone(), definition)].into())
	});
	run.set_material_resolver(&resolve).unwrap();
	let prepared = prepare(&run);
	let receiver = prepared.entities()[0].key.clone();
	run.commit_runtime_spawn(prepared).unwrap();
	for expected in [0.25, 0.625, 1.0] {
		step(&mut run);
		assert_eq!(run.materials().len(), 1);
		assert_eq!(run.materials()[&receiver].saturation, Some(expected));
	}
}

#[test]
fn despawning_a_spawned_receiver_cancels_its_transition() {
	let mut data = transition(20, vec![MachineAction::DespawnOwner]);
	let NativeBehaviorSpec::StateMachine { definition } =
		&mut data.entities[0].native_behaviors[0].behavior
	else {
		unreachable!()
	};
	definition.states[0]
		.on_enter
		.push(scalar("left", MaterialFloat::Dissolve, 1., 12));
	data.entities.truncate(1);
	let prefab = PrefabData {
		schema_version: PrefabData::SCHEMA_VERSION,
		composition: Default::default(),
		entities: data.entities,
		gameplay: None,
		reference_slots: BTreeMap::new(),
	};
	let mut run = session(scene(vec![entity("original", [0.; 3])]));
	let prepared = run
		.prepare_runtime_spawn(&prefab, HASH, [0.; 3], None)
		.unwrap();
	let receiver = prepared.entities()[0].key.clone();
	run.commit_runtime_spawn(prepared).unwrap();
	step(&mut run);
	assert_eq!(run.materials()[&receiver].dissolve, Some(0.));
	step(&mut run);
	step(&mut run);
	assert!(run.runtime_handle(&receiver).is_none());
	assert!(run.materials().is_empty());
	assert!(!run.needs_tick());
}

#[test]
fn invalid_effect_library_is_rejected_before_the_first_scalar_write() {
	use engine_core::{
		asset_catalog::AssetId,
		material::{definition::MaterialDefinition, effect::{Expression, MaterialEffect}},
		simulation_session::MaterialResolver,
	};
	let mut run = session(pair());
	let before = run.native_replay_state();
	let resolver: MaterialResolver = Arc::new(|_| {
		let material = MaterialDefinition {
			effect: Some(MaterialEffect {
				version: 1,
				expressions: vec![Expression::Invert { input: 0 }],
				base_color: Some(0),
				emission: None,
			}),
			..Default::default()
		};
		Ok([(AssetId::generate(), material)].into())
	});
	assert!(run.set_material_resolver(&resolver).unwrap_err().contains("earlier expression"));
	assert_eq!(run.native_replay_state(), before);
}
