use super::*;
use crate::editor::game_builder::BuilderRequest;
use crate::project_location::ProjectLocation;
use std::{path::Path, thread, time::Duration};

fn open(root: &Path) -> EditorWorkspace {
	let dir = compiler::create_blank_project("Run", root.to_str().unwrap()).unwrap();
	EditorWorkspace::open_project_with_notifier(
		ProjectLocation::from_manifest(&dir.join("project.json")).unwrap(),
		|| {},
	)
	.unwrap()
}
fn call(w: &mut EditorWorkspace, action: &str, data: Value) -> Result<Value, String> {
	let req = BuilderRequest {
		expected_generation: w.generation,
		expected_revision: w.backend.session().revision(),
		action: action.to_owned(),
		data,
	};
	match action {
		"run_checks" | "cancel_checks" | "poll_checks" => w.plan_action(req),
		_ => w.game_builder(req),
	}
}
fn apply(w: &mut EditorWorkspace, draft: &Value) {
	let review = call(w, "preview", json!({"draft":draft})).unwrap();
	call(
		w,
		"apply",
		json!({"draft":draft,"preview_hash":review["preview_hash"]}),
	)
	.unwrap();
}
fn check(w: &mut EditorWorkspace) -> Value {
	let mut check = call(w, "run_checks", json!({})).unwrap();
	for _ in 0..400 {
		if check["state"] != "running" {
			return check;
		}
		thread::sleep(Duration::from_millis(10));
		check = call(w, "poll_checks", json!({"id":check["id"]})).unwrap();
	}
	panic!("gameplay check timed out")
}

#[test]
fn checks_use_real_input_and_preserve_the_authored_scene() {
	let root = tempfile::tempdir().unwrap();
	let mut w = open(root.path());
	let plan = w
		.project_plan(&json!({"profile":"survival","starter":"village"}), true)
		.unwrap();
	assert_eq!(plan["next"], "world.preview");
	assert!(plan["setup"].is_null());
	assert_eq!(check(&mut w)["state"], "failed");
	let mut draft = GameBuilderDraft::default();
	draft.steps.extend(["objective".into(), "npc".into()]);
	apply(&mut w, &json!(draft));
	assert_eq!(w.check_evidence(true).unwrap()["state"], "stale");
	let before = w.backend.session().authored_document();
	let report = check(&mut w);
	assert_eq!(report["state"], "passed", "{report}");
	assert!(report["evidence"]["checks"].as_array().unwrap().len() >= 9);
	assert_eq!(w.backend.session().authored_document(), before);
	assert!(!w.backend.session().is_playing());
	assert!(w.check_evidence(true).unwrap().get("id").is_none());
	assert_eq!(w.project_plan(&json!({}), true).unwrap()["next"], "review");
	w.scene_warming.invalidate_assets();
	assert_eq!(w.check_evidence(true).unwrap()["state"], "stale");
}

#[test]
fn private_design_modules_require_explicit_links_and_resolved_prerequisites() {
	let root = tempfile::tempdir().unwrap();
	let w = open(root.path());
	let content="# Survival\n## Vision\nExplore.\n## Core loop\n- [ ] Find supplies [[setup:supplies]] [[task:find]]\n- [ ] Open gate [[after:find]] [[setup:objective]]\nThe player must walk [[setup:npc]]\n";
	let doc = w
		.builder_design(
			json!({"action":"save","id":"story","kind":"game","markdown":content}),
			false,
		)
		.unwrap();
	let args = json!({"id":"story","expected_hash":doc["hash"]});
	assert!(w.project_plan(&args, true).is_err());
	let plan = w.project_plan(&args, false).unwrap();
	let steps = plan["setup"]["steps"].as_array().unwrap();
	assert!(steps.contains(&json!("supplies")), "{plan}");
	assert!(!steps.contains(&json!("objective")));
	assert!(!steps.contains(&json!("npc")));
	assert!(w
		.project_plan(&json!({"id":"story","expected_hash":"old"}), false)
		.is_err());
}

#[test]
fn selected_profile_completes_existing_player_without_resetting_tuning() {
	let root = tempfile::tempdir().unwrap();
	let mut w = open(root.path());
	let mut draft = GameBuilderDraft::default();
	draft.steps = vec!["player".into()];
	draft.walk_speed = 4.25;
	apply(&mut w, &json!(draft));
	let current = w.backend.session().game_builder_current();
	let plan = w
		.project_plan(&json!({"profile":"top_down"}), true)
		.unwrap();
	let setup = &plan["setup"];
	assert_eq!(setup["profile"], "top_down");
	assert_eq!(setup["preset"], "courtyard");
	assert_eq!(setup["npc_companion"], true);
	assert_eq!(setup["walk_speed"], 4.25);
	assert_eq!(setup["spawn"], json!(current.spawn));
	assert_eq!(setup["player_key"], json!(current.player_key));
	apply(&mut w, setup);
	let result = w.backend.session().game_builder_current();
	assert_eq!(result.profile, "top_down");
	assert_eq!(result.walk_speed, 4.25);
	assert!(result.npc_companion);
}

#[test]
fn a_planned_course_applies_the_player_offset_once() {
	let root = tempfile::tempdir().unwrap();
	let mut w = open(root.path());
	apply(&mut w, &json!({"steps":["player"]}));
	let before = w.backend.session().game_builder_current().spawn;
	let plan = w
		.project_plan(&json!({"profile":"platformer"}), false)
		.unwrap();
	let draft = &plan["setup"];
	assert_eq!(draft["origin"], json!([0., 0., -5.]));
	assert_eq!(draft["spawn"], json!([0., 0., 5.]));
	assert_eq!(draft["supply_position"], json!([0., 0., -6.]));
	apply(&mut w, draft);
	let current = w.backend.session().game_builder_current();
	assert!(
		(glam::Vec3::from_array(before) - glam::Vec3::from_array(current.spawn)).length() < 0.02
	);
	assert_eq!(current.supply_position[2], -11.);
}

#[test]
fn existing_terrain_uses_world_coordinates_for_each_module() {
	let mut draft = GameBuilderDraft::for_profile("survival").unwrap();
	draft.steps.retain(|s| s != "map");
	align_setup(&mut draft, [31., 1., -8.]);
	assert_eq!(draft.origin, [0.; 3]);
	assert_eq!(draft.spawn, [31., 1., -8.]);
	assert_eq!(draft.supply_position, [31., 1., -10.]);
	assert_eq!(draft.npc_start, [29., 1., -10.]);
	assert_eq!(draft.door_position, [31., 1., -13.]);
}

#[test]
fn all_approved_tasks_contribute_to_each_page_of_the_plan() {
	let root = tempfile::tempdir().unwrap();
	let w = open(root.path());
	let mut text = String::from("# Journey\n## Vision\nExplore.\n## Core loop\n");
	for i in 0..16 {
		text.push_str(&format!("- [ ] Visit site {i}\n"));
	}
	text.push_str("- [ ] Collect [[setup:supplies]]");
	let doc = w
		.builder_design(
			json!({"action":"save","id":"story","kind":"game","markdown":text}),
			false,
		)
		.unwrap();
	w.builder_design(
		json!({"action":"share","id":"story","shared":true,"expected_hash":doc["hash"]}),
		false,
	)
	.unwrap();
	let first = w.project_plan(&json!({"id":"story"}), true).unwrap();
	let last = w
		.project_plan(&json!({"id":"story","offset":16}), true)
		.unwrap();
	assert_eq!(first["source"]["tasks"].as_array().unwrap().len(), 16);
	assert_eq!(last["source"]["tasks"].as_array().unwrap().len(), 1);
	assert_eq!(first["setup"], last["setup"]);
	assert!(first["setup"]["steps"]
		.as_array()
		.unwrap()
		.contains(&json!("supplies")));
	assert!(w
		.project_plan(&json!({"id":"story","offset":-1}), true)
		.is_err());
}

#[test]
fn planned_profiles_and_cancellation_are_scoped() {
	let root = tempfile::tempdir().unwrap();
	let mut w = open(root.path());
	assert!(w.project_plan(&json!({"id":"private"}), true).is_err());
	assert!(w
		.project_plan(&json!({"profile":"unknown"}), false)
		.is_err());
	let plan = w
		.project_plan(&json!({"profile":"survival"}), false)
		.unwrap();
	assert_eq!(plan["setup"]["profile"], "survival");
	apply(&mut w, &plan["setup"]);
	let report = check(&mut w);
	assert_eq!(report["state"], "passed", "{report}");
	assert!(report["evidence"]["checks"]
		.as_array()
		.unwrap()
		.iter()
		.any(|c| c["name"] == "Supply pickup" && c["passed"] == true));
	let job = call(&mut w, "run_checks", json!({})).unwrap();
	assert!(call(&mut w, "cancel_checks", json!({"id":"wrong"})).is_err());
	let result = call(&mut w, "cancel_checks", json!({"id":job["id"]})).unwrap();
	assert_eq!(result["state"], "cancelled");
}
