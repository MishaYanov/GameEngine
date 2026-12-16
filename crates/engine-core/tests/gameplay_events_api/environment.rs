use super::*;

fn timed_hold() -> SceneData {
	let mut behavior = machine(
		"logic",
		vec![MachineAction::SetEnvironmentScale { scale_milli: 0 }],
	);
	let NativeBehaviorSpec::StateMachine { definition } = &mut behavior.behavior else {
		unreachable!()
	};
	definition.states[0].transitions.push(TransitionDef {
		when: MachineTrigger::AfterTicks { ticks: 2 },
		next: "moving".into(),
	});
	definition.states.push(StateDef {
		id: "moving".into(),
		on_enter: vec![MachineAction::SetEnvironmentScale { scale_milli: 500 }],
		transitions: vec![TransitionDef {
			when: MachineTrigger::AfterTicks { ticks: 2 },
			next: "normal".into(),
		}],
	});
	definition.states.push(StateDef {
		id: "normal".into(),
		on_enter: vec![MachineAction::SetEnvironmentScale { scale_milli: 1000 }],
		transitions: vec![],
	});
	let mut owner = entity("clock", [0.; 3]);
	owner.native_behaviors.push(behavior);
	scene(vec![owner])
}

#[test]
fn machine_environment_action_has_no_target_and_rejects_bad_scales() {
	let action = MachineAction::SetEnvironmentScale { scale_milli: 1000 };
	let wire = serde_json::json!({"kind": "set_environment_scale", "scale_milli": 1000});
	assert_eq!(serde_json::to_value(&action).unwrap(), wire);
	assert_eq!(
		serde_json::from_value::<MachineAction>(wire).unwrap(),
		action
	);
	assert!(
		engine_core::state_machine::descriptor()
			.action_kinds
			.iter()
			.any(|kind| kind == "set_environment_scale")
	);
	let mut data = timed_hold();
	let behavior = &mut data.entities[0].native_behaviors[0].behavior;
	let NativeBehaviorSpec::StateMachine { definition } = behavior else {
		unreachable!()
	};
	assert!(definition.entity_references().is_empty());
	definition.states[1].on_enter = vec![MachineAction::SetEnvironmentScale { scale_milli: 1001 }];
	assert!(definition.validate().is_err());
	assert!(data.validate().is_err());
}

#[test]
fn machine_timers_can_resume_a_held_environment_in_the_same_catch_up() {
	let data = timed_hold();
	let project = ProjectData::for_scene("Events", "main.json", &data).unwrap();
	let hz = f64::from(project.fixed_hz);
	let mut game = SimulationSession::new(project.clone(), Arc::new(data.clone())).unwrap();
	step(&mut game);
	assert_eq!(game.environment_clock().scale_milli(), 0);
	assert_eq!(game.environment_clock().ticks(), 1);
	assert!(game.needs_tick());
	step(&mut game);
	assert_eq!(game.environment_clock().ticks(), 1);
	step(&mut game);
	assert_eq!(state(&game, "clock").as_deref(), Some("moving"));
	assert_eq!(game.environment_clock().scale_milli(), 500);
	assert_eq!(game.environment_clock().ticks(), 1);
	step(&mut game);
	assert_eq!(game.environment_clock().ticks(), 1);
	step(&mut game);
	assert_eq!(game.environment_clock().ticks(), 2);
	assert_eq!(game.environment_clock().scale_milli(), 1000);
	assert_eq!(game.tick_index(), 5);
	let mut batched = SimulationSession::new(project, Arc::new(data)).unwrap();
	assert_eq!(batched.tick(5. / hz).unwrap().steps, 5);
	assert_eq!(batched.environment_clock(), game.environment_clock());
}

#[test]
fn failed_catch_up_discards_the_machine_scale_and_retries_at_normal_time() {
	let data = timed_hold();
	let project = ProjectData::for_scene("Events", "main.json", &data).unwrap();
	let hz = f64::from(project.fixed_hz);
	let factory = FailLate {
		calls: Arc::new(AtomicUsize::new(0)),
		fail_at: 3,
	};
	let mut game = SimulationSession::with_factory(project, Arc::new(data), &factory).unwrap();
	let before = game.environment_clock();
	assert!(game.tick(3. / hz).is_err());
	assert_eq!(game.environment_clock(), before);
	assert_eq!(game.tick_index(), 0);
	game.set_paused(false);
	step(&mut game);
	assert_eq!(game.environment_clock().scale_milli(), 0);
	assert_eq!(game.environment_clock().ticks(), 1);
}
