mod support;

use engine_core::{
	Engine, SceneData,
	command::{EditorCommandDto as Command, EditorCommandRequest},
	components::{ExposureSettings, PostProcessSettings, SceneLighting},
	editor::CommandFactory,
	project::ProjectData,
};
use serde_json::json;
use support::{entity, scene};

fn run(engine: &mut Engine, command: Command) {
	engine
		.execute(EditorCommandRequest {
			expected_revision: engine.session().revision(),
			command,
		})
		.unwrap();
}

fn manual() -> SceneLighting {
	SceneLighting {
		exposure: ExposureSettings::Manual {
			compensation_ev: -0.5,
		},
		..Default::default()
	}
}

fn grading() -> PostProcessSettings {
	PostProcessSettings {
		saturation: 0.0,
		contrast: 1.2,
		tint: [1.0, 0.75, 0.5],
		vignette: 0.4,
		bloom_intensity: 0.25,
		bloom_threshold: 2.5,
	}
}

#[test]
fn optional_profile_preserves_old_documents_and_defaults_missing_channels() {
	let mut data = scene(vec![entity("mesh", [0.; 3])]);
	let legacy = data.to_json().unwrap();
	assert!(!legacy.contains("post_process"));
	let restored = SceneData::from_json(&legacy).unwrap();
	assert_eq!(restored.environment.post_process, None);
	assert_eq!(restored.to_json().unwrap(), legacy);

	let neutral: PostProcessSettings = serde_json::from_value(json!({})).unwrap();
	assert_eq!(neutral, PostProcessSettings::default());
	assert_eq!(neutral.saturation, 1.);
	assert_eq!(neutral.contrast, 1.);
	assert_eq!(neutral.tint, [1.; 3]);
	assert_eq!(neutral.vignette, 0.);
	assert_eq!(neutral.bloom_intensity, 0.);
	assert_eq!(neutral.bloom_threshold, 1.);
	assert!(!neutral.is_active());
	data.environment.post_process = Some(PostProcessSettings {
		bloom_threshold: 16.,
		..neutral
	});
	data.validate().unwrap();
	data.environment.post_process = Some(grading());
	assert!(data.to_json().is_err());
	data.environment.lighting = Some(manual());
	let saved = data.to_json().unwrap();
	assert_eq!(SceneData::from_json(&saved).unwrap(), data);
	let projected = serde_json::to_value(&data).unwrap();
	assert_eq!(
		serde_json::from_value::<SceneData>(projected).unwrap(),
		data
	);
	let mut wire: serde_json::Value = serde_json::from_str(&saved).unwrap();
	wire["environment"]["post_process"] = json!({"saturation": 0.0});
	let partial = SceneData::from_json(&wire.to_string()).unwrap();
	assert_eq!(
		partial.environment.post_process,
		Some(PostProcessSettings {
			saturation: 0.,
			..neutral
		})
	);
	wire["environment"]["lighting"]["exposure"] = json!({"mode": "legacy"});
	assert!(SceneData::from_json(&wire.to_string()).is_err());
}

#[test]
fn profile_rejects_unknown_fields_nonfinite_values_and_out_of_range_channels() {
	let profile = PostProcessSettings {
		saturation: 2.,
		contrast: 2.,
		tint: [0., 1., 2.],
		vignette: 1.,
		bloom_intensity: 2.,
		bloom_threshold: 16.,
	};
	profile.validate().unwrap();
	for bad in [
		PostProcessSettings {
			saturation: -0.01,
			..profile
		},
		PostProcessSettings {
			contrast: 2.01,
			..profile
		},
		PostProcessSettings {
			tint: [1., f32::NAN, 1.],
			..profile
		},
		PostProcessSettings {
			vignette: 1.01,
			..profile
		},
		PostProcessSettings {
			bloom_intensity: f32::INFINITY,
			..profile
		},
		PostProcessSettings {
			bloom_threshold: 16.01,
			..profile
		},
	] {
		assert!(bad.validate().is_err());
		assert!(
			CommandFactory::validate(&Command::SetScenePostProcess {
				post_process: Some(bad),
			})
			.is_err()
		);
	}
	for bad in [json!({"tint": [1.0, 0.0]}), json!({"tint_r": 1.0})] {
		assert!(serde_json::from_value::<PostProcessSettings>(bad).is_err());
	}
}

#[test]
fn grading_and_exposure_share_one_undo_and_reject_invalid_downgrades() {
	let data = scene(vec![]);
	let project = ProjectData::for_scene("Post", "scenes/main.json", &data).unwrap();
	let mut engine = Engine::new(data.clone(), project).unwrap();
	let configure = Command::SetScenePostProcess {
		post_process: Some(grading()),
	};
	let descriptor = CommandFactory::capabilities()
		.into_iter()
		.find(|item| item.name == "set_scene_post_process")
		.unwrap();
	assert!(descriptor.undoable && !descriptor.available_in_play);
	assert_eq!(
		serde_json::to_value(&configure).unwrap(),
		json!({"type": "set_scene_post_process", "post_process": grading()})
	);
	let revision = engine.session().revision();
	assert!(
		engine
			.execute(EditorCommandRequest {
				expected_revision: revision,
				command: configure.clone(),
			})
			.is_err()
	);
	assert_eq!(engine.session().revision(), revision);
	run(
		&mut engine,
		Command::BeginTransaction {
			label: "Grade".into(),
		},
	);
	run(
		&mut engine,
		Command::SetSceneLighting {
			lighting: Some(manual()),
		},
	);
	run(&mut engine, configure);
	run(&mut engine, Command::CommitTransaction);
	let graded = engine.session().authored_document();
	assert_eq!(graded.environment.post_process, Some(grading()));
	assert_eq!(graded.environment.lighting, Some(manual()));
	run(&mut engine, Command::Undo);
	assert_eq!(*engine.session().authored_document(), data);
	run(&mut engine, Command::Redo);
	assert_eq!(engine.session().authored_document(), graded);

	let revision = engine.session().revision();
	for lighting in [None, Some(SceneLighting::default())] {
		assert!(
			engine
				.execute(EditorCommandRequest {
					expected_revision: revision,
					command: Command::SetSceneLighting { lighting },
				})
				.is_err()
		);
		assert_eq!(engine.session().revision(), revision);
		assert_eq!(engine.session().authored_document(), graded);
	}
	let adaptive = SceneLighting {
		exposure: ExposureSettings::Adaptive {
			compensation_ev: 0.,
			min_ev: -2.,
			max_ev: 3.,
			brighten_seconds: 0.2,
			darken_seconds: 0.6,
		},
		..Default::default()
	};
	run(
		&mut engine,
		Command::SetSceneLighting {
			lighting: Some(adaptive),
		},
	);
	assert_eq!(
		engine
			.session()
			.authored_document()
			.environment
			.post_process,
		Some(grading())
	);
	assert!(serde_json::from_value::<Command>(json!({"type": "set_scene_post_process"})).is_err());
	let clear = serde_json::from_value(json!({
		"type": "set_scene_post_process", "post_process": null
	}))
	.unwrap();
	run(&mut engine, clear);
	assert!(
		engine
			.session()
			.authored_document()
			.environment
			.post_process
			.is_none()
	);
	run(&mut engine, Command::Undo);
	assert_eq!(
		engine
			.session()
			.authored_document()
			.environment
			.post_process,
		Some(grading())
	);
}
