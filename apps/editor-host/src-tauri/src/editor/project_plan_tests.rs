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
fn crossroads_starter_and_failure_reports_respect_the_desktop_boundary() {
	let root = tempfile::tempdir().unwrap();
	let mut w = open(root.path());
	for external in [true, false] {
		let plan = w
			.project_plan(
				&json!({"starter":"crossroads","profile":"survival"}),
				external,
			)
			.unwrap();
		assert_eq!(plan["next"], "world.preview");
		assert_eq!(plan["world"], "crossroads");
	}
	assert!(w.project_plan(&json!({"starter":"unknown"}), true).is_err());
	check(&mut w);
	let local = "Local asset loader diagnostic";
	*w.plan_checks.as_ref().unwrap().result.lock().unwrap() = Some(Ok(json!({
		"checks": [{"name":"Expedition","passed":false,"detail":local}]
	})));
	let external = w.project_plan(&json!({}), true).unwrap();
	assert!(!external.to_string().contains(local));
	assert_eq!(external["checks"]["state"], "failed");
	assert!(external["checks"]["evidence"]["checks"][0]["fix"].is_string());
	assert_eq!(
		w.check_evidence(false).unwrap()["evidence"]["checks"][0]["detail"],
		local
	);
}

#[test]
fn revoking_design_access_retires_its_review_and_task_edits_preserve_source_bytes() {
	use crate::editor::game_builder::store;
	let root = tempfile::tempdir().unwrap();
	let mut w = open(root.path());
	call(&mut w, "proposals", json!({"allow":true})).unwrap();
	for (id, marker) in [
		("plain", ""),
		("marked", "<!-- Game Builder: Game Design -->\r\n"),
	] {
		let source = format!("{marker}# Walk\r\n## Vision\r\nA village.\r\n## Core loop\r\n  - [ ] Visit [[task:visit]]\r\n");
		let hash = store::write(&w.asset_root, "design", id, &source, None).unwrap();
		let share = json!({"action":"share","id":id,"shared":true,"expected_hash":hash});
		w.builder_design(share.clone(), false).unwrap();
		let design = w.propose_design_task(id, &hash, "visit").unwrap();
		let submit = |w: &EditorWorkspace| {
			w.submit_builder(
				"Visited village",
				None,
				Some(design.clone()),
				None,
				Box::new(|| true),
			)
			.unwrap()
		};
		submit(&w);
		let accept = json!({"action":"save","proposal":true,"id":id,"kind":"game","markdown":design["markdown"],"expected_hash":hash});
		w.builder_design(json!({"action":"share","id":id,"shared":false}), false)
			.unwrap();
		w.builder_design(share, false).unwrap();
		assert!(call(&mut w, "design", accept.clone()).is_err());
		submit(&w);
		call(&mut w, "design", accept).unwrap();
		assert_eq!(
			store::read(&w.asset_root, "design", id).unwrap(),
			source.replace("- [ ]", "- [x]")
		);
		assert!(w.builder_status(true).unwrap()["pending"].is_null());
	}
}

#[test]
fn gameplay_checks_walk_to_off_axis_triggers_and_verify_their_effects() {
	let root = tempfile::tempdir().unwrap();
	let mut w = open(root.path());
	let mut draft = GameBuilderDraft::default();
	draft.steps.extend(["objective".into(), "supplies".into()]);
	draft.key_position = [-3., 0., 1.];
	draft.supply_position = [3., 0., 2.];
	apply(&mut w, &json!(draft));
	let original = w.backend.session().authored_document();
	let report = check(&mut w);
	assert_eq!(report["state"], "passed", "{report}");
	let rows = report["evidence"]["checks"].as_array().unwrap();
	for id in ["key-and-door", "supply-pickup"] {
		let mut matching = rows.iter().filter(|c| c["id"] == id);
		let row = matching.next().unwrap();
		assert_eq!(row["passed"], true);
		assert!(row["detail"].as_str().unwrap().contains("Walking"));
		assert!(matching.next().is_none());
	}
	assert_eq!(w.backend.session().authored_document(), original);
	assert!(!w.backend.session().is_playing());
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
fn focused_plans_use_only_explicit_steps_and_check_live_prerequisites() {
	let root = tempfile::tempdir().unwrap();
	let mut w = open(root.path());
	let markdown = "# Build\n## Vision\nA hill.\n## Core loop\n- [ ] See the trail [[task:view]] [[setup:camera]]\n- [ ] Find supplies [[task:pack]] [[after:view]] [[setup:supplies]]\n- [ ] Patrol [[task:patrol]] [[setup:npc]]";
	let saved = w
		.builder_design(
			json!({"action":"save","kind":"game","id":"hill","markdown":markdown}),
			false,
		)
		.unwrap();
	let hash = &saved["hash"];
	let args = json!({"id":"hill", "expected_hash":hash, "task_id":"view","starter":"forest","profile":"survival"});
	assert!(w.project_plan(&args, true).is_err());
	assert!(w
		.project_plan(&json!({"id":"hill","task_id":"view"}), false)
		.is_err());
	let plan = w.project_plan(&args, false).unwrap();
	assert_eq!(plan["setup"]["steps"], json!(["player", "camera"]));
	assert_eq!(plan["source"]["progress"]["setup"], 2);
	assert_eq!(plan["source"]["tasks"][1]["waiting_for"], json!(["view"]));
	assert!(w
		.project_plan(
			&json!({"id":"hill","task_id":"pack","expected_hash":hash}),
			false
		)
		.is_err());
	apply(&mut w, &plan["setup"]);
	let next = call(
		&mut w,
		"design",
		json!({"action":"complete_task","id":"hill","task_id":"view","expected_hash":hash}),
	)
	.unwrap();
	assert!(w.project_plan(&args, false).is_err());
	let plan = w
		.project_plan(
			&json!({"id":"hill","task_id":"pack","expected_hash":next["hash"]}),
			false,
		)
		.unwrap();
	assert_eq!(plan["setup"]["steps"], json!(["map", "supplies"]));
	assert_eq!(plan["source"]["progress"]["done"], 1);
	apply(&mut w, &plan["setup"]);
}

#[test]
fn manual_progress_is_source_preserving_private_and_invalidated_by_stale_evidence() {
	let root = tempfile::tempdir().unwrap();
	let mut w = open(root.path());
	let markdown = "# Journey\r\n## Setting\r\nA river.\r\n## Characters\r\n  - [ ] Meet Ana [[task:meet]] [[check:movement]] | Rehearse.\r\n- [x] Return [[task:home]] [[after:meet]] [[check:jump]]\r\n- [ ] Wait [[binding:unknown]]\r\nA scout must return.";
	let saved = w
		.builder_design(
			json!({"action":"save","kind":"story","id":"journey","markdown":markdown}),
			false,
		)
		.unwrap();
	let hash = &saved["hash"];
	w.builder_design(
		json!({"action":"share","id":"journey","shared":true,"expected_hash":hash}),
		false,
	)
	.unwrap();
	let complete =
		json!({"action":"complete_task","id":"journey","expected_hash":hash,"task_id":"meet"});
	assert!(w.builder_design(complete.clone(), true).is_err());
	assert!(w.builder_design(complete.clone(), false).is_err());
	let report = check(&mut w);
	assert_eq!(report["state"], "failed");
	assert!(report["evidence"]["checks"][0]["fix"].is_string());
	apply(&mut w, &json!(GameBuilderDraft::default()));
	assert_eq!(check(&mut w)["state"], "passed");
	let source = json!({"id":"journey"});
	let report = w.project_plan(&source, true).unwrap();
	assert_eq!(report["source"]["progress"]["total"], 3);
	assert_eq!(report["source"]["progress"]["ready"], 1);
	assert_eq!(report["source"]["progress"]["suggested"], 1);
	assert_eq!(
		report["source"]["tasks"][2]["missing"],
		json!(["binding:unknown"])
	);
	let result = w.builder_design(complete.clone(), false).unwrap();
	assert_eq!(result["markdown"], markdown.replacen("- [ ]", "- [x]", 1));
	assert!(!w
		.design_sharing
		.still_shared(&[("journey".into(), hash.as_str().unwrap().into())]));
	assert!(w.project_plan(&source, true).is_err());
	assert!(w.builder_design(complete, false).is_err());
	assert_eq!(
		w.project_plan(&source, false).unwrap()["source"]["progress"]["done"],
		2
	);
	w.scene_warming.invalidate_assets();
	let stale = w.project_plan(&source, false).unwrap();
	assert_eq!(stale["source"]["progress"]["done"], 0);
	assert_eq!(stale["source"]["tasks"][0]["action"], "checks");
	assert_eq!(stale["source"]["tasks"][1]["action"], "blocked");
}

#[test]
fn task_proposal_rechecks_live_evidence_at_desktop_approval() {
	let root = tempfile::tempdir().unwrap();
	let mut w = open(root.path());
	apply(&mut w, &json!(GameBuilderDraft::default()));
	assert_eq!(check(&mut w)["state"], "passed");
	let saved = w.builder_design(json!({"action":"save","id":"intro","kind":"story","markdown":"# Walk\n## Setting\nTown.\n## Characters\n- [ ] Walk [[check:movement]] [[task:walk]]"}),false).unwrap();
	let hash = saved["hash"].as_str().unwrap();
	w.builder_design(
		json!({"action":"share","id":"intro","shared":true,"expected_hash":hash}),
		false,
	)
	.unwrap();
	call(&mut w, "proposals", json!({"allow":true})).unwrap();
	let design = w.propose_design_task("intro", hash, "walk").unwrap();
	w.submit_builder(
		"Walk the route",
		None,
		Some(design.clone()),
		None,
		Box::new(|| true),
	)
	.unwrap();
	let accept = json!({"action":"save","id":"intro","kind":"story","expected_hash":hash,"markdown":design["markdown"],"proposal":true});
	w.scene_warming.invalidate_assets();
	assert!(call(&mut w, "design", accept.clone()).is_err());
	assert_eq!(w.shared_design_hash("intro").unwrap(), hash);
	assert_eq!(check(&mut w)["state"], "passed");
	assert_eq!(call(&mut w, "design", accept).unwrap()["shared"], false);
	assert!(w.shared_design_hash("intro").is_err());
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
fn crossroads_game_and_story_tasks_validate_against_the_played_route() {
	let root = tempfile::tempdir().unwrap();
	let folder = crate::editor::crossroads::create("Route", root.path().to_str().unwrap()).unwrap();
	let mut w = EditorWorkspace::open_project_with_notifier(
		ProjectLocation::from_manifest(&folder.join("project.json")).unwrap(),
		|| {},
	)
	.unwrap();
	let report = check(&mut w);
	assert_eq!(report["state"], "passed", "{report}");
	for (id, task_ids) in [
		("crossroads", &["walk", "meet", "pack", "signal"][..]),
		("story", &["directions", "ranger", "ending"][..]),
	] {
		let args = json!({"id":id});
		let plan = w.project_plan(&args, false).unwrap();
		assert!(
			plan["setup"].is_null(),
			"Expedition already has a playable setup. {}",
			plan["setup"]
		);
		assert!(
			plan["source"]["tasks"]
				.as_array()
				.unwrap()
				.iter()
				.all(|t| t["missing"] == json!([])),
			"{}",
			plan["source"]
		);
		let mut hash = plan["source"]["hash"].clone();
		for task in task_ids {
			let saved = call(
				&mut w,
				"design",
				json!({
					"action":"complete_task","id":id,"task_id":task,"expected_hash":hash
				}),
			)
			.unwrap();
			hash = saved["hash"].clone();
		}
		let source = &w.project_plan(&args, false).unwrap()["source"];
		assert_eq!(source["progress"]["done"], source["progress"]["total"]);
		assert_eq!(source["issues"], json!([]));
	}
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
