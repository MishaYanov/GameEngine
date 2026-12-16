use super::*;
use engine_core::{
	components::{LightComponent, LightSettings, NO_MESH_PATH, SceneLighting, SpotCone},
	scene_data::{EntityData, LightKind},
};

struct InvalidOutput;

impl GameModuleFactory for InvalidOutput {
	fn create(&self, _: &ProjectData, _: &SceneId) -> Result<Box<dyn GameModule>, String> {
		Ok(Box::new(Self))
	}
}

impl GameModule for InvalidOutput {
	fn needs_tick(&self, _: &InputFrame) -> bool {
		true
	}

	fn plan(
		&self,
		_: &RuntimeWorld,
		_: &InputFrame,
		_: f32,
		out: &mut ActionWriter<'_>,
	) -> Result<(), String> {
		assert!(out.set_light(key("lamp"), true, f32::NAN, [1.; 3]).is_err());
		out.set_light(key("lamp"), true, 5., [0.5; 3])?;
		// Raw actions must pass the same validation as the convenience API.
		out.push(SimulationAction::SetLight {
			entity: key("lamp"),
			enabled: true,
			intensity: 2.,
			color: [-1.; 3],
		})
	}
}

fn output(enabled: bool) -> MachineAction {
	MachineAction::SetLight {
		entity: key("lamp"),
		enabled,
		intensity: 14.0,
		color: [0.25, 0.5, 1.0],
	}
}

fn lamp(enabled: bool) -> SceneData {
	let mut lamp = EntityData::new(key("lamp"), "Lamp", NO_MESH_PATH).with_renderable(false);
	lamp.light = Some(Box::new(LightComponent {
		id: ComponentId::new("light").unwrap(),
		enabled,
		settings: LightSettings {
			kind: LightKind::Spot,
			color: [1.; 3],
			intensity: 2.,
			range: 12.,
			spot: Some(SpotCone::default()),
		},
	}));
	let mut logic = machine("logic", vec![output(!enabled)]);
	if enabled {
		let NativeBehaviorSpec::StateMachine { definition } = &mut logic.behavior else {
			unreachable!()
		};
		definition.states[0].transitions.push(TransitionDef {
			when: MachineTrigger::AfterTicks { ticks: 1 },
			next: "lit".into(),
		});
		definition.states.push(StateDef {
			id: "lit".into(),
			on_enter: vec![output(true)],
			transitions: vec![],
		});
	}
	lamp.native_behaviors.push(logic);
	let mut data = scene(vec![lamp]);
	if enabled {
		data.environment.lighting = Some(SceneLighting {
			local_shadow_light: Some(key("lamp")),
			..Default::default()
		});
	}
	data
}

#[test]
fn set_light_enables_and_recolors_an_existing_spot_without_changing_its_shape() {
	let wire = serde_json::json!({
		"kind": "set_light", "entity": "lamp", "enabled": true,
		"intensity": 14.0, "color": [0.25, 0.5, 1.0]
	});
	assert_eq!(
		serde_json::from_value::<MachineAction>(wire).unwrap(),
		output(true)
	);
	let data = lamp(false);
	let mut run = session(data.clone());
	let updates = run.world().matrix_updates();
	let changes = run.tick(0.1).unwrap().changes;
	assert_eq!(changes.changed_entities, [key("lamp")]);
	assert!(changes.lights_changed);
	assert!(!changes.environment_changed && !changes.topology_changed);
	assert_eq!(updates, run.world().matrix_updates());
	let mut expected = data.entities[0].light.clone().unwrap();
	expected.enabled = true;
	expected.settings.color = [0.25, 0.5, 1.0];
	expected.settings.intensity = 14.;
	assert_eq!(
		run.world().data().entities[0].light.as_ref(),
		Some(&expected)
	);
	assert_eq!(
		run.world().data().projected_lights().unwrap()[0].intensity,
		14.
	);
	assert!(data.projected_lights().unwrap().is_empty());
}

#[test]
fn switching_the_selected_shadow_caster_off_and_on_preserves_a_valid_scene() {
	let mut run = session(lamp(true));
	for enabled in [false, true] {
		let changes = run.tick(0.1).unwrap().changes;
		assert!(changes.lights_changed && changes.environment_changed);
		let scene = run.world().data();
		scene.validate().unwrap();
		assert_eq!(
			scene
				.environment
				.lighting
				.as_ref()
				.unwrap()
				.local_shadow_light,
			enabled.then(|| key("lamp"))
		);
		assert_eq!(
			scene.projected_lights().unwrap().len(),
			usize::from(enabled)
		);
	}
}

#[test]
fn invalid_light_values_and_missing_components_are_rejected() {
	for (intensity, color) in [
		(-1., [1.; 3]),
		(1_000_001., [1.; 3]),
		(f32::NAN, [1.; 3]),
		(1., [0., f32::INFINITY, 0.]),
		(1., [1.01; 3]),
	] {
		let mut data = lamp(false);
		let NativeBehaviorSpec::StateMachine { definition } =
			&mut data.entities[0].native_behaviors[0].behavior
		else {
			unreachable!()
		};
		definition.states[0].on_enter = vec![MachineAction::SetLight {
			entity: key("lamp"),
			enabled: true,
			intensity,
			color,
		}];
		assert!(definition.validate().is_err());
	}
	let mut missing = lamp(false);
	missing.entities[0].light = None;
	assert!(missing.validate().is_err());
	let data = Arc::new(lamp(false));
	let project = ProjectData::for_scene("Lights", "main.json", &data).unwrap();
	let dt = 1. / f64::from(project.fixed_hz);
	let mut run = SimulationSession::with_factory(project, data.clone(), &InvalidOutput).unwrap();
	assert!(run.tick(dt).unwrap_err().contains("linear RGB"));
	assert_eq!(run.world().data(), data.as_ref());
}

#[test]
fn late_rejection_rolls_back_light_output_and_shadow_selection() {
	let data = Arc::new(lamp(true));
	let mut project = ProjectData::for_scene("Lights", "main.json", &data).unwrap();
	project.fixed_hz = 10;
	let mut run = SimulationSession::with_factory(
		project,
		data.clone(),
		&FailLate {
			calls: Arc::new(AtomicUsize::new(0)),
			fail_at: 2,
		},
	)
	.unwrap();
	assert!(run.tick(0.2).is_err());
	assert!(run.paused());
	assert_eq!(run.world().data(), data.as_ref());
	run.set_paused(false);
	step(&mut run);
	assert!(run.world().data().projected_lights().unwrap().is_empty());
}
