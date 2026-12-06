use bridge::editor::{ViewportBoundsDto, ViewportPopoverDto, ViewportPopoverRectDto};
use serde_json::json;

#[test]
fn viewport_navigation_preserves_older_preferences_and_bounds_speed() {
	use bridge::viewport::{ViewportActionDto, ViewportSettingsDto};
	let mut old = serde_json::to_value(ViewportSettingsDto::default()).unwrap();
	let settings = old.as_object_mut().unwrap();
	settings.remove("fly_speed");
	settings.remove("slope_limit_degrees");
	settings.remove("hide_overlays");
	let restored: ViewportSettingsDto = serde_json::from_value(old).unwrap();
	assert_eq!(restored.fly_speed, 1.0);
	assert_eq!(restored.slope_limit_degrees, 45);
	for degrees in [0, 45, 89] {
		ViewportActionDto::SetSlopeLimit { degrees }.validate().unwrap();
	}
	assert!(ViewportActionDto::SetSlopeLimit { degrees: 90 }.validate().is_err());
	assert!(!restored.hide_overlays);
	for multiplier in [0.1, 1.0, 16.0] {
		ViewportActionDto::SetFlySpeed { multiplier }.validate().unwrap();
	}
	for multiplier in [0.0, 17.0, f32::NAN] {
		assert!(ViewportActionDto::SetFlySpeed { multiplier }.validate().is_err());
	}
}

#[test]
fn runtime_status_and_restart_use_separate_play_and_run_identities() {
	use bridge::editor::{GameplayStatus, PlayStatusDto};
	use bridge::viewport::{ViewportActionDto, ViewportEditorStateDto};
	let state = ViewportEditorStateDto {
		game_status: Some(PlayStatusDto {
			play_session_id: "play-1".into(),
			run_id: "run-2".into(),
			scene_generation: 1,
			scene_id: engine_core::scene_catalog::SceneId::new("finish").unwrap(),
			paused: false,
			pending_scene_id: None,
			failed_scene_id: Some(engine_core::scene_catalog::SceneId::new("arena").unwrap()),
			failed_scene_attempt_id: Some(5),
			sequence: None,
			resident_regions: Vec::new(),
			gameplay: Some(GameplayStatus {
				objective: "Run complete!".into(),
				detail: None,
				score: Some(1),
				completed: true,
			}),
		}),
		..Default::default()
	};
	let wire = serde_json::to_value(&state).unwrap();
	assert_eq!(wire["game_status"]["play_session_id"], "play-1");
	assert_eq!(wire["game_status"]["run_id"], "run-2");
	assert_eq!(wire["game_status"]["scene_generation"], 1);
	assert_eq!(wire["game_status"]["failed_scene_id"], "arena");
	assert_eq!(wire["game_status"]["failed_scene_attempt_id"], 5);
	let decoded: ViewportEditorStateDto = serde_json::from_value(wire.clone()).unwrap();
	assert_eq!(decoded.game_status, state.game_status);
	let mut legacy = wire;
	legacy.as_object_mut().unwrap().remove("game_status");
	assert!(
		serde_json::from_value::<ViewportEditorStateDto>(legacy)
			.unwrap()
			.game_status
			.is_none()
	);
	let action = json!({"type":"restart_run","run_id":"run-2","expected_revision":17});
	let decoded: ViewportActionDto = serde_json::from_value(action.clone()).unwrap();
	decoded.validate().unwrap();
	assert_eq!(serde_json::to_value(decoded).unwrap(), action);
	for invalid in [
		json!({"type":"restart_run","run_id":"run-2"}),
		json!({"type":"restart_run","run_id":"run-2","expected_revision":17,"scene_id":"finish"}),
	] {
		assert!(serde_json::from_value::<ViewportActionDto>(invalid).is_err());
	}
	assert!(
		ViewportActionDto::RestartRun {
			run_id: "x".repeat(65),
			expected_revision: 17
		}
		.validate()
		.is_err()
	);
}

#[test]
fn viewport_bounds_accept_hidden_zero_size_and_reject_nonfinite_negative_or_excessive_geometry() {
	assert!(ViewportBoundsDto::default().validate().is_ok());
	assert!(
		ViewportBoundsDto {
			x: 32768.0,
			y: 32768.0,
			width: 16384.0,
			height: 16384.0,
			visible: true,
			..ViewportBoundsDto::default()
		}
		.validate()
		.is_ok()
	);
	for field in 0..4 {
		for value in [-1.0, f64::NAN, f64::INFINITY, 65536.0] {
			let mut bounds = ViewportBoundsDto::default();
			match field {
				0 => bounds.x = value,
				1 => bounds.y = value,
				2 => bounds.width = value,
				_ => bounds.height = value,
			}
			assert!(bounds.validate().is_err(), "accepted field {field}={value}");
		}
	}
}

#[test]
fn viewport_popovers_stay_within_the_native_surface() {
	let mut bounds: ViewportBoundsDto =
		serde_json::from_str(r#"{"x":100,"y":50,"width":300,"height":200,"visible":true}"#)
			.unwrap();
	assert!(bounds.popover.is_none());
	assert!(!bounds.popover_blocks_input());
	bounds.popover = Some(serde_json::from_str(r#"{"rectangles":[]}"#).unwrap());
	assert!(bounds.popover_blocks_input());
	bounds.popover.as_mut().unwrap().tools_only = true;
	assert!(!bounds.popover_blocks_input());
	bounds.popover = Some(ViewportPopoverDto {
		tools_only: false,
		rectangles: Vec::new(),
	});
	assert!(bounds.validate().is_ok());
	let rect = ViewportPopoverRectDto {
		x: 15.0,
		y: 30.0,
		width: 100.0,
		height: 170.0,
	};
	bounds.popover = Some(ViewportPopoverDto {
		tools_only: false,
		rectangles: vec![rect],
	});
	assert!(bounds.validate().is_ok());
	bounds.popover = Some(ViewportPopoverDto {
		tools_only: false,
		rectangles: vec![ViewportPopoverRectDto {
			height: rect.height + 0.01,
			..rect
		}],
	});
	assert!(bounds.validate().is_err());
	bounds.popover = Some(ViewportPopoverDto {
		tools_only: false,
		rectangles: vec![rect; 9],
	});
	assert!(bounds.validate().is_err());
}

#[test]
fn collider_overlay_contract_roundtrips_and_legacy_state_defaults_to_hidden() {
	use bridge::viewport::{ViewportActionDto, ViewportEditorStateDto};
	let mut state = ViewportEditorStateDto::default();
	assert!(!state.settings.colliders);
	assert!(state.collider_error.is_none());
	state.settings.colliders = true;
	state.collider_error = Some("Selected collider has nonfinite world geometry".into());
	let wire = serde_json::to_value(&state).unwrap();
	let decoded: ViewportEditorStateDto = serde_json::from_value(wire.clone()).unwrap();
	assert_eq!(decoded.settings, state.settings);
	assert_eq!(decoded.collider_error, state.collider_error);
	assert_eq!(serde_json::to_value(decoded).unwrap(), wire);
	let mut legacy = wire.clone();
	legacy["settings"]
		.as_object_mut()
		.unwrap()
		.remove("colliders");
	legacy.as_object_mut().unwrap().remove("collider_error");
	let decoded: ViewportEditorStateDto = serde_json::from_value(legacy).unwrap();
	assert!(!decoded.settings.colliders);
	assert!(decoded.collider_error.is_none());
	assert!(
		decoded.settings.grid,
		"The additive default must preserve other view settings"
	);
	for invalid in [json!("true"), json!(1), json!(null)] {
		let mut malformed = wire.clone();
		malformed["settings"]["colliders"] = invalid;
		assert!(serde_json::from_value::<ViewportEditorStateDto>(malformed).is_err());
	}
	for visible in [false, true] {
		let wire = json!({"type": "set_colliders", "visible": visible});
		let decoded: ViewportActionDto = serde_json::from_value(wire.clone()).unwrap();
		assert!(
			matches!(&decoded, ViewportActionDto::SetColliders { visible: actual } if *actual == visible)
		);
		decoded.validate().unwrap();
		assert_eq!(serde_json::to_value(decoded).unwrap(), wire);
	}
	for malformed in [
		json!({"type": "set_colliders"}),
		json!({"type": "set_colliders", "visible": "true"}),
		json!({"type": "set_colliders", "visible": null}),
		json!({"type": "set_colliders", "visible": true, "scene_id": "main"}),
	] {
		assert!(serde_json::from_value::<ViewportActionDto>(malformed).is_err());
	}
}

#[test]
fn scene_display_contract_defaults_legacy_settings_and_validates_actions() {
	use bridge::viewport::{ViewportActionDto, ViewportSettingsDto, ViewportShading};

	let mut legacy = serde_json::to_value(ViewportSettingsDto::default()).unwrap();
	let fields = legacy.as_object_mut().unwrap();
	fields.remove("shading");
	fields.remove("show_vertices");
	let settings: ViewportSettingsDto = serde_json::from_value(legacy).unwrap();
	assert_eq!(settings.shading, ViewportShading::Lit);
	assert!(!settings.show_vertices);
	assert!(!settings.acoustics_bypass);
	assert!(
		serde_json::to_value(&settings)
			.unwrap()
			.get("acoustics_bypass")
			.is_none()
	);

	for shading in ["lit", "unlit", "wireframe"] {
		let wire = json!({"type": "set_shading", "shading": shading});
		let action: ViewportActionDto = serde_json::from_value(wire.clone()).unwrap();
		action.validate().unwrap();
		assert_eq!(serde_json::to_value(action).unwrap(), wire);
	}
	let wire = json!({"type": "set_show_vertices", "visible": true});
	let action: ViewportActionDto = serde_json::from_value(wire.clone()).unwrap();
	action.validate().unwrap();
	assert_eq!(serde_json::to_value(action).unwrap(), wire);

	for invalid in [
		json!({"type": "set_shading", "shading": "textureless"}),
		json!({"type": "set_show_vertices", "visible": "true"}),
	] {
		assert!(serde_json::from_value::<ViewportActionDto>(invalid).is_err());
	}
}

#[test]
fn acoustic_comparison_requires_a_typed_scoped_play_action() {
	use bridge::viewport::{ViewportActionDto, ViewportSettingsDto};

	let settings = ViewportSettingsDto {
		acoustics_bypass: true,
		..ViewportSettingsDto::default()
	};
	assert_eq!(
		serde_json::to_value(&settings).unwrap()["acoustics_bypass"],
		true
	);
	let action = json!({"type": "set_acoustics_bypass", "enabled": true, "run_id": "active-run"});
	let decoded = serde_json::from_value::<ViewportActionDto>(action.clone()).unwrap();
	assert!(decoded.validate().is_ok());
	assert_eq!(serde_json::to_value(decoded).unwrap(), action);
	let missing_scope = json!({"type": "set_acoustics_bypass", "enabled": true});
	assert!(serde_json::from_value::<ViewportActionDto>(missing_scope).is_err());
	let invalid = json!({"type": "set_acoustics_bypass", "enabled": false, "run_id": ""});
	assert!(
		serde_json::from_value::<ViewportActionDto>(invalid)
			.unwrap()
			.validate()
			.is_err()
	);
}
