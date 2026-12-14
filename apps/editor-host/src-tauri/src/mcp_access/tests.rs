use super::*;
use crate::{project_location::ProjectLocation, test_project::ProjectFixture};
use bridge::editor::{EditorCommandDto as Command, EditorCommandRequest};
use std::{fs, io::Write, net::TcpStream, path::Path, process::Stdio};

#[test]
fn live_workspace_grants_allow_bounded_inspection_and_reject_old_tokens() {
	let first = ProjectFixture::new("component-lab");
	let second = ProjectFixture::new("camera-room");
	let shared = Arc::new(Mutex::new(Some(open(&first))));
	let access = Arc::new(Access::default());
	let exit = Arc::new(EditorExitState::default());
	let first_grant = issue(&access, &shared, &exit);

	let disk_before = fs::read(first.manifest_path()).unwrap();
	let revision_before = shared
		.lock()
		.unwrap()
		.as_ref()
		.unwrap()
		.backend
		.session()
		.revision();
	let Response::Ok(discovered) = call(&first_grant, Operation::List).unwrap() else {
		panic!("authorized discovery failed");
	};
	assert_eq!(
		discovered.as_array().unwrap().len(),
		6 + wire::BUILDER_READS.len() + wire::BUILDER_PROPOSALS.len()
	);
	assert_eq!(discovered[0]["annotations"]["readOnlyHint"], true);
	assert_eq!(discovered[1]["name"], "assets.query");
	assert!(matches!(
		relay(
			first_grant.port,
			"597de839-42fd-4f39-8c8b-7bb8a8752739",
			Operation::List
		),
		Some(Response::Denied)
	));
	assert!(matches!(
		call(
			&first_grant,
			Operation::Call {
				name: "scene.apply_batch".into(),
				arguments: json!({})
			}
		),
		Some(Response::ToolError(_))
	));
	assert!(matches!(
		call(
			&first_grant,
			Operation::Call {
				name: "assets.query".into(),
				arguments: json!({"query":"robot","limit":40})
			}
		),
		Some(Response::InvalidArguments)
	));
	let Response::Ok(assets) = call(
		&first_grant,
		Operation::Call {
			name: "assets.query".into(),
			arguments: json!({"query":"two-joint","limit":1}),
		},
	)
	.unwrap() else {
		panic!("authorized assets query failed");
	};
	assert_eq!(assets["assets"].as_array().unwrap().len(), 1);
	assert!(assets["assets"][0]["path"]
		.as_str()
		.unwrap()
		.starts_with("characters/"));
	assert_eq!(fs::read(first.manifest_path()).unwrap(), disk_before);
	assert_eq!(
		shared
			.lock()
			.unwrap()
			.as_ref()
			.unwrap()
			.backend
			.session()
			.revision(),
		revision_before
	);

	{
		let mut slot = shared.lock().unwrap();
		let workspace = slot.as_mut().unwrap();
		workspace
			.backend
			.execute(EditorCommandRequest {
				expected_revision: revision_before,
				command: Command::Select {
					keys: vec!["lab-player".into()],
				},
			})
			.unwrap();
	}
	let Response::Ok(inspection) = call(
		&first_grant,
		Operation::Call {
			name: "editor.inspect".into(),
			arguments: json!({}),
		},
	)
	.unwrap() else {
		panic!("live inspection failed");
	};
	assert_eq!(inspection["scene"], "component-lab");
	assert_eq!(inspection["selection"]["entity_key"], "lab-player");
	assert!(inspection["revision"].as_u64().unwrap() > revision_before);

	if let Some(worker) = std::env::var_os("GAME_ENGINE_TEST_MCP_WORKER") {
		let replies = external_client(Path::new(&worker), &first_grant);
		assert_eq!(
			replies[1]["result"]["tools"].as_array().unwrap().len(),
			6 + wire::BUILDER_READS.len() + wire::BUILDER_PROPOSALS.len()
		);
		assert_eq!(
			replies[2]["result"]["structuredContent"]["selection"]["entity_key"],
			"lab-player"
		);
	}

	{
		let mut slot = shared.lock().unwrap();
		let workspace = slot.as_mut().unwrap();
		let separator = std::path::MAIN_SEPARATOR;
		let mut alias = workspace.asset_root.as_os_str().to_owned();
		alias.push(format!("{separator}..{separator}assets"));
		workspace.asset_root = alias.into();
	}
	assert!(matches!(call(&first_grant, Operation::Call {
		name: "assets.query".into(), arguments: json!({"query":"two-joint"})
	}), Some(Response::ToolError(message)) if message.contains("asset root changed")));

	*shared.lock().unwrap() = Some(open(&second));
	assert_denied(&first_grant);
	if let Some(worker) = std::env::var_os("GAME_ENGINE_TEST_MCP_WORKER") {
		let replies = external_client(Path::new(&worker), &first_grant);
		assert_eq!(replies[1]["error"]["code"], -32001);
		assert_eq!(replies[2]["result"]["isError"], true);
	}

	let second_grant = issue(&access, &shared, &exit);
	let Response::Ok(inspection) = call(
		&second_grant,
		Operation::Call {
			name: "editor.inspect".into(),
			arguments: json!({}),
		},
	)
	.unwrap() else {
		panic!("new workspace grant failed");
	};
	assert_eq!(inspection["scene"], "camera-room");
	assert!(!access.revoke(first_grant.workspace_generation, &first_grant.token));
	assert!(access.revoke(second_grant.workspace_generation, &second_grant.token));
	assert_denied(&second_grant);
}

#[test]
fn context_uses_live_selection_first_and_bundled_citations_when_empty() {
	let fixture = ProjectFixture::new("component-lab");
	let manifest = fixture.manifest_path();
	let help = manifest.parent().unwrap().join("engine-help");
	fs::create_dir(&help).unwrap();
	fs::write(
		help.join("authoring-objects.md"),
		"# Framing a gate\nUse Frame Selection to center the camera.",
	)
	.unwrap();
	fs::write(
		help.join("unapproved.md"),
		"# Framing a gate\nThis source must never be shared.",
	)
	.unwrap();
	let resources = ReadResources {
		worker_path: None,
		help: Some(EngineHelp::open(&help).unwrap()),
	};
	let shared = Arc::new(Mutex::new(Some(open(&fixture))));
	let access = Arc::new(Access::default());
	let exit = Arc::new(EditorExitState::default());
	let grant = issue_with_resources(&access, &shared, &exit, resources);
	let ask = |name: &str| tool(&grant, name, json!({"query":"Framing a gate","limit":2}));

	let fallback = ask("editor.context");
	assert_eq!(fallback["source"], "knowledge");
	assert_eq!(fallback["selection"], Value::Null);
	assert_eq!(fallback["selection_count"], 0);
	assert_eq!(fallback["selection_keys"], json!([]));
	assert_eq!(fallback["knowledge_available"], true);
	assert_eq!(fallback["references"].as_array().unwrap().len(), 1);
	assert_eq!(
		fallback["references"][0]["citation"]["relative_path"],
		"authoring-objects.md"
	);
	assert!(fallback["references"][0]["excerpt"]
		.as_str()
		.unwrap()
		.contains("Frame Selection"));
	assert_eq!(
		ask("knowledge.search")["references"],
		fallback["references"]
	);

	{
		let mut slot = shared.lock().unwrap();
		let workspace = slot.as_mut().unwrap();
		let revision = workspace.backend.session().revision();
		workspace
			.backend
			.execute(EditorCommandRequest {
				expected_revision: revision,
				command: Command::Select {
					keys: vec!["lab-player".into()],
				},
			})
			.unwrap();
	}
	let selected = ask("editor.context");
	assert_eq!(selected["source"], "selection");
	assert_eq!(selected["selection_count"], 1);
	assert_eq!(selected["selection_keys"], json!(["lab-player"]));
	assert_eq!(selected["selection"]["entity_key"], "lab-player");
	assert_eq!(selected["references"], json!([]));
	assert!(selected["revision"].as_u64().unwrap() > fallback["revision"].as_u64().unwrap());
	assert_eq!(
		ask("knowledge.search")["references"],
		fallback["references"]
	);
	assert!(access.revoke(grant.workspace_generation, &grant.token));
	assert_denied(&grant);
}

#[test]
fn context_reports_missing_bundled_help_without_disabling_the_grant() {
	let fixture = ProjectFixture::new("component-lab");
	let shared = Arc::new(Mutex::new(Some(open(&fixture))));
	let access = Arc::new(Access::default());
	let exit = Arc::new(EditorExitState::default());
	let grant = issue(&access, &shared, &exit);
	let context = tool(&grant, "editor.context", json!({"query":"Framing"}));
	assert_eq!(context["source"], "knowledge");
	assert_eq!(context["knowledge_available"], false);
	assert_eq!(context["references"], json!([]));
	assert!(matches!(call(&grant, Operation::Call {
		name: "knowledge.search".into(), arguments: json!({"query":"Framing"})
	}), Some(Response::ToolError(message)) if message.contains("help is unavailable")));
	assert_eq!(
		tool(&grant, "editor.inspect", json!({}))["selection"],
		Value::Null
	);
	assert!(matches!(
		call(
			&grant,
			Operation::Call {
				name: "editor.context".into(),
				arguments: json!({"query":"Framing","path":"private.md"})
			}
		),
		Some(Response::InvalidArguments)
	));
}

#[test]
fn expiry_and_webview_reload_retire_the_grant() {
	let fixture = ProjectFixture::new("component-lab");
	let shared = Arc::new(Mutex::new(Some(open(&fixture))));
	let access = Arc::new(Access::default());
	let exit = Arc::new(EditorExitState::default());
	let generation = shared.lock().unwrap().as_ref().unwrap().generation;
	let short = access
		.issue_for(
			access.page().unwrap(),
			generation,
			Arc::clone(&shared),
			Arc::clone(&exit),
			ReadResources::default(),
			Duration::from_millis(150),
		)
		.unwrap();
	thread::sleep(Duration::from_millis(180));
	assert_denied(&short);
	let page = access.page().unwrap();
	let grant = issue(&access, &shared, &exit);
	access.invalidate();
	assert_denied(&grant);
	assert!(access
		.issue_for(
			page,
			generation,
			shared,
			exit,
			ReadResources::default(),
			GRANT_LIFETIME
		)
		.is_err());
}

#[test]
fn game_builder_waits_for_the_complete_client_frame() {
	let fixture = ProjectFixture::new("camera-room");
	let shared = Arc::new(Mutex::new(Some(open(&fixture))));
	let access = Arc::new(Access::default());
	let exit = Arc::new(EditorExitState::default());
	let grant = issue(&access, &shared, &exit);
	let mut stream = TcpStream::connect(wire::address(grant.port)).unwrap();
	let packet = serde_json::to_vec(&Request {
		token: grant.token,
		operation: Operation::Call {
			name: "setup.profiles".into(),
			arguments: json!({}),
		},
	})
	.unwrap();
	stream.write_all(&packet).unwrap();
	// The terminator may be delivered separately, after the listener accepts.
	thread::sleep(Duration::from_millis(100));
	stream.write_all(b"\n").unwrap();
	let mut reader = BufReader::new(DeadlineRead::new(&stream, Duration::from_secs(2)));
	let bytes = read_frame(&mut reader, wire::MAX_RESPONSE_BYTES)
		.unwrap()
		.expect("complete response");
	assert!(matches!(
		serde_json::from_slice::<Response>(&bytes),
		Ok(Response::Ok(_))
	));
}

#[test]
fn game_builder_external_approval_is_scoped_and_never_applies_directly() {
	let fixture = ProjectFixture::new("camera-room");
	let shared = Arc::new(Mutex::new(Some(open(&fixture))));
	let access = Arc::new(Access::default());
	let exit = Arc::new(EditorExitState::default());
	let grant = issue(&access, &shared, &exit);
	let before = tool(&grant, "setup.inspect", json!({}));
	assert_eq!(before["allow_proposals"], false);
	let draft = json!({"steps":["lighting"]});
	let review = tool(&grant, "setup.preview", json!({"draft":draft}));
	let arguments =
		json!({"draft":draft,"preview_hash":review["preview_hash"],"summary":"Check lighting"});
	let send = || {
		call(
			&grant,
			Operation::Call {
				name: "setup.propose".into(),
				arguments: arguments.clone(),
			},
		)
	};
	assert!(matches!(send(), Some(Response::ToolError(_))));
	{
		let mut slot = shared.lock().unwrap();
		let w = slot.as_mut().unwrap();
		w.game_builder(crate::editor::game_builder::BuilderRequest {
			expected_generation: w.generation,
			expected_revision: w.backend.session().revision(),
			action: "proposals".into(),
			data: json!({"allow":true}),
		})
		.unwrap();
		let doc = w
			.builder_design(
				json!({"action":"save","id":"brief","kind":"game","markdown":"# Courtyard\nA hidden orchard"}),
				false,
			)
			.unwrap();
		assert!(w
			.builder_design(json!({"action":"read","id":"brief"}), true)
			.is_err());
		w.builder_design(
			json!({"action":"share","id":"brief","shared":true,"expected_hash":doc["hash"]}),
			false,
		)
		.unwrap();
	}
	let hit = tool(&grant, "design.search", json!({"query":"orchard"}));
	assert_eq!(hit["hits"][0]["id"], "brief");
	assert!(
		matches!(send(), Some(Response::ToolError(_))),
		"A newly shared document expires the old preview"
	);
	let review = tool(&grant, "setup.preview", json!({"draft":draft}));
	let arguments =
		json!({"draft":draft,"preview_hash":review["preview_hash"],"summary":"Check lighting"});
	let send = || {
		call(
			&grant,
			Operation::Call {
				name: "setup.propose".into(),
				arguments: arguments.clone(),
			},
		)
	};
	assert!(matches!(send(), Some(Response::Ok(_))));
	assert!(matches!(send(), Some(Response::ToolError(_))));
	assert_eq!(
		tool(&grant, "setup.inspect", json!({}))["revision"],
		before["revision"]
	);
	let pending = || {
		shared
			.lock()
			.unwrap()
			.as_ref()
			.unwrap()
			.builder_status(true)
			.unwrap()["pending"]
			.clone()
	};
	assert_eq!(pending()["summary"], "Check lighting");
	assert!(access.revoke(grant.workspace_generation, &grant.token));
	assert_eq!(pending(), Value::Null);
}

#[test]
fn task_proposals_only_queue_one_reviewed_checkbox_in_a_shared_revision() {
	let fixture = ProjectFixture::new("camera-room");
	let editor = open(&fixture);
	let markdown = "# River\n## Setting\nA trail.\n## Characters\n- [ ] Arrive [[task:start]]\n- [ ] Enter [[after:start]] [[task:enter]]";
	let doc = editor
		.builder_design(
			json!({"action":"save","kind":"story","id":"story","markdown":markdown}),
			false,
		)
		.unwrap();
	let shared = Arc::new(Mutex::new(Some(editor)));
	let access = Arc::new(Access::default());
	let exit = Arc::new(EditorExitState::default());
	let grant = issue(&access, &shared, &exit);
	let send = |arguments: Value| {
		call(
			&grant,
			Operation::Call {
				name: "tasks.propose".into(),
				arguments,
			},
		)
	};
	let input = json!({"id":"story","task_id":"start","expected_hash":doc["hash"],"summary":"Reviewed arrival in the scene"});
	assert!(matches!(send(input.clone()), Some(Response::ToolError(_))));
	{
		let mut slot = shared.lock().unwrap();
		let w = slot.as_mut().unwrap();
		w.game_builder(crate::editor::game_builder::BuilderRequest {
			expected_generation: w.generation,
			expected_revision: w.backend.session().revision(),
			action: "proposals".into(),
			data: json!({"allow":true}),
		})
		.unwrap();
	}
	assert!(matches!(send(input.clone()), Some(Response::ToolError(_))));
	shared
		.lock()
		.unwrap()
		.as_ref()
		.unwrap()
		.builder_design(
			json!({"action":"share","shared":true,"id":"story","expected_hash":doc["hash"]}),
			false,
		)
		.unwrap();
	let mut waiting = input.clone();
	waiting["task_id"] = json!("enter");
	assert!(matches!(send(waiting), Some(Response::ToolError(_))));
	let progress = tool(&grant, "tasks.verify", json!({"id":"story"}));
	assert_eq!(progress["progress"]["blocked"], 1);
	assert_eq!(
		tool(&grant, "tasks.propose", input)["state"],
		"awaiting_editor_review"
	);
	assert_eq!(
		tool(&grant, "design.read", json!({"id":"story"}))["markdown"],
		markdown
	);
	let pending = shared
		.lock()
		.unwrap()
		.as_ref()
		.unwrap()
		.builder_status(true)
		.unwrap();
	assert_eq!(
		pending["pending"]["design"]["markdown"],
		markdown.replacen("- [ ]", "- [x]", 1)
	);
	assert_eq!(pending["pending"]["design"]["task_id"], "start");
}

#[test]
fn world_builder_live_agent_preview_and_cited_approval_are_scoped() {
	use crate::editor::game_builder::BuilderRequest;
	let fixture = ProjectFixture::new("camera-room");
	let editor = open(&fixture);
	let recipe = runtime::editor::world_builder::forest();
	let saved = editor
		.world_library_action("save_world", json!({"recipe":recipe}))
		.unwrap();
	let trees = recipe.buckets.iter().find(|b| b.id == "trees").unwrap();
	editor
		.world_library_action("save_bucket", json!({"bucket":trees}))
		.unwrap();
	let doc=editor.builder_design(json!({"action":"save","kind":"level","id":"trail","markdown":"# Forest\n## Layout\nPreserve the gate."}),false).unwrap();
	editor
		.builder_design(
			json!({"action":"share","shared":true,"id":"trail","expected_hash":doc["hash"]}),
			false,
		)
		.unwrap();
	let generation = editor.generation;
	let revision = editor.backend.session().revision();
	let shared = Arc::new(Mutex::new(Some(editor)));
	let access = Arc::new(Access::default());
	let exit = Arc::new(EditorExitState::default());
	let grant = issue(&access, &shared, &exit);

	let profiles = tool(&grant, "setup.profiles", json!({}));
	assert_eq!(profiles["profiles"].as_array().unwrap().len(), 5);
	assert_eq!(profiles["profiles"][2]["defaults"]["profile"], "survival");
	let plan = tool(
		&grant,
		"project.plan",
		json!({"id":"trail","profile":"survival","starter":"village"}),
	);
	assert_eq!(plan["source"]["hash"], doc["hash"]);
	assert_eq!(plan["profile"], "survival");
	assert_eq!(
		tool(&grant, "project.checks", json!({}))["state"],
		"not_run"
	);
	assert_eq!(
		tool(&grant, "world.inspect", json!({}))["worlds"][0]["id"],
		recipe.id
	);
	assert_eq!(
		tool(&grant, "world.buckets.list", json!({}))["buckets"][0]["id"],
		"trees"
	);
	assert_eq!(
		tool(&grant, "world.buckets.read", json!({"id":"trees"}))["bucket"]["entries"][1]["asset"],
		"starter:pine"
	);
	let drawings = tool(&grant, "world.drawings.list", json!({"world_id":recipe.id}));
	assert_eq!(drawings["total"], recipe.drawings.len());
	let ring = tool(
		&grant,
		"world.drawings.read",
		json!({"world_id":recipe.id,"id":"woodland","ring":1}),
	);
	assert_eq!(ring["points_total"], 4);
	assert_eq!(ring["world_hash"], saved["hash"]);
	let input = json!({"world_id":recipe.id,"expected_hash":saved["hash"],
		"edits":[{"op":"library_bucket","id":"trees"},{"op":"reroll","drawing":"woodland"}],
		"citations":[{"id":"trail","hash":doc["hash"],"line":3}]});
	let send = |name: &str, arguments: Value| {
		call(
			&grant,
			Operation::Call {
				name: name.to_owned(),
				arguments,
			},
		)
	};
	assert!(matches!(
		send("world.apply", json!({})),
		Some(Response::ToolError(_))
	));
	let mut invalid = input.clone();
	invalid["citations"][0]["line"] = json!(999);
	assert!(matches!(
		send("world.preview", invalid),
		Some(Response::ToolError(_))
	));
	let started = tool(&grant, "world.preview", input);
	let until = Instant::now() + Duration::from_secs(20);
	let state = loop {
		thread::sleep(Duration::from_millis(100));
		let report = tool(
			&grant,
			"world.preview.status",
			json!({"job_id":started["job_id"]}),
		);
		if report["state"] != "pending" {
			break report;
		}
		assert!(Instant::now() < until, "world preview timed out");
	};
	assert_eq!(state["state"], "ready", "{state}");
	assert!(state["placements"].as_array().unwrap().len() <= 24);
	let submit = json!({"job_id":started["job_id"],"summary":"Preserve the trail and move unpinned trees","preview_hash":state["preview_hash"]});
	assert!(matches!(
		send("world.propose", submit.clone()),
		Some(Response::ToolError(_))
	));
	shared
		.lock()
		.unwrap()
		.as_mut()
		.unwrap()
		.game_builder(BuilderRequest {
			expected_generation: generation,
			expected_revision: revision,
			action: "proposals".into(),
			data: json!({"allow":true}),
		})
		.unwrap();
	let mut stale = submit.clone();
	stale["preview_hash"] = json!("stale");
	assert!(matches!(
		send("world.propose", stale),
		Some(Response::ToolError(_))
	));
	let receipt = tool(&grant, "world.propose", submit);
	let id = receipt["id"].as_str().unwrap();
	let hash = state["preview_hash"].as_str().unwrap();
	{
		let mut slot = shared.lock().unwrap();
		let w = slot.as_mut().unwrap();
		let pending = w.world_builder_status().unwrap()["pending"].clone();
		assert_eq!(pending["id"], id);
		assert_eq!(pending["citations"][0]["id"], "trail");
		assert_eq!(w.builder_status(true).unwrap()["pending"], Value::Null);
		let reviewed: runtime::editor::world_builder::WorldRecipe =
			serde_json::from_value(pending["world"].clone()).unwrap();
		assert_eq!(
			reviewed
				.drawings
				.iter()
				.find(|d| d.id == "woodland")
				.unwrap()
				.reroll,
			1
		);
		let mut desktop = |action: &str, data: Value| {
			w.world_builder(BuilderRequest {
				expected_generation: generation,
				expected_revision: revision,
				action: action.into(),
				data,
			})
			.unwrap()
		};
		let local = desktop("preview", json!({"recipe":pending["world"]}));
		assert_ne!(local["job_id"], started["job_id"]);
		let until = Instant::now() + Duration::from_secs(20);
		loop {
			let result = desktop("poll", json!({"job_id":local["job_id"]}));
			if result["state"] != "pending" {
				assert_eq!(result["state"], "ready", "{result}");
				assert_eq!(result["preview_hash"], hash);
				break;
			}
			assert!(Instant::now() < until);
			thread::sleep(Duration::from_millis(20));
		}
		w.check_world_proposal(id, &reviewed, hash).unwrap();
		assert!(w.check_world_proposal(id, &recipe, hash).is_err());
		assert_eq!(w.backend.session().revision(), revision);
		let original = w
			.world_library_action("read_bucket", json!({"id":"trees"}))
			.unwrap();
		let mut changed = original["bucket"].clone();
		changed["name"] = json!("Changed after approval");
		let saved = w
			.world_library_action(
				"save_bucket",
				json!({"bucket":changed,"expected_hash":original["hash"]}),
			)
			.unwrap();
		assert!(w.check_world_proposal(id, &reviewed, hash).is_err());
		w.world_library_action(
			"save_bucket",
			json!({"bucket":original["bucket"],"expected_hash":saved["hash"]}),
		)
		.unwrap();
		w.check_world_proposal(id, &reviewed, hash).unwrap();
		w.builder_design(json!({"action":"share","shared":false,"id":"trail"}), false)
			.unwrap();
		assert!(w.check_world_proposal(id, &reviewed, hash).is_err());
	}
	assert!(access.revoke(grant.workspace_generation, &grant.token));
	let slot = shared.lock().unwrap();
	let w = slot.as_ref().unwrap();
	assert_eq!(w.world_builder_status().unwrap()["pending"], Value::Null);
	assert_eq!(w.backend.session().revision(), revision);
}

#[test]
fn world_builder_approved_snapshot_is_readable_without_saving_a_blueprint() {
	use crate::editor::game_builder::BuilderRequest;
	let root = tempfile::tempdir().unwrap();
	let dir = compiler::create_blank_project("Forest", root.path().to_str().unwrap()).unwrap();
	let location = ProjectLocation::from_manifest(&dir.join("project.json")).unwrap();
	let mut w = EditorWorkspace::open_project_with_notifier(location, || {}).unwrap();
	let request = |w: &EditorWorkspace, action: &str, data: Value| BuilderRequest {
		expected_generation: w.generation,
		expected_revision: w.backend.session().revision(),
		action: action.into(),
		data,
	};
	w.game_builder(request(&w, "proposals", json!({"allow":true})))
		.unwrap();
	let shared = Arc::new(Mutex::new(Some(w)));
	let access = Arc::new(Access::default());
	let exit = Arc::new(EditorExitState::default());
	let grant = issue(&access, &shared, &exit);
	let started = tool(
		&grant,
		"world.preview",
		json!({"starter":"forest","edits":[{"op":"seed","value":4289}]}),
	);
	let until = Instant::now() + Duration::from_secs(20);
	let state = loop {
		thread::sleep(Duration::from_millis(100));
		let report = tool(
			&grant,
			"world.preview.status",
			json!({"job_id":started["job_id"]}),
		);
		if report["state"] != "pending" {
			break report;
		}
		assert!(Instant::now() < until, "preview timed out");
	};
	assert_eq!(state["state"], "ready", "{state}");
	let receipt = tool(
		&grant,
		"world.propose",
		json!({"job_id":started["job_id"],
		"summary":"Create the forest","preview_hash":state["preview_hash"]}),
	);
	assert!(tool(&grant, "world.inspect", json!({}))["current"].is_null());
	{
		let mut slot = shared.lock().unwrap();
		let w = slot.as_mut().unwrap();
		let pending = w.world_builder_status().unwrap()["pending"].clone();
		let launched = w
			.world_builder(request(w, "preview", json!({"recipe":pending["world"]})))
			.unwrap();
		let until = Instant::now() + Duration::from_secs(20);
		let mut approval = loop {
			let preview = w
				.world_builder(request(w, "poll", launched.clone()))
				.unwrap();
			if preview["state"] != "pending" {
				break preview;
			}
			thread::sleep(Duration::from_millis(20));
			assert!(Instant::now() < until);
		};
		assert_eq!(approval["preview_hash"], state["preview_hash"]);
		approval["proposal_id"] = json!("other-proposal");
		assert!(w
			.world_builder(request(w, "apply", approval.clone()))
			.is_err());
		approval["proposal_id"] = receipt["id"].clone();
		w.world_builder(request(w, "apply", approval)).unwrap();
		assert!(w.world_builder_status().unwrap()["pending"].is_null());
	}
	let info = tool(&grant, "world.inspect", json!({}));
	assert_eq!(info["total"], 0);
	assert_eq!(info["current"]["id"], "forest");
	let detail = tool(&grant, "world.inspect", json!({"current":true}));
	assert_eq!(detail["world_hash"], info["current"]["hash"]);
	let border = tool(
		&grant,
		"world.drawings.read",
		json!({"current":true,"id":"perimeter"}),
	);
	assert_eq!(border["points"][2]["asset"], "gate");
	let stale = call(
		&grant,
		Operation::Call {
			name: "world.preview".into(),
			arguments: json!({"current":true,"expected_hash":"old"}),
		},
	);
	assert!(matches!(stale, Some(Response::ToolError(_))));
	assert!(access.revoke(grant.workspace_generation, &grant.token));
}

#[test]
fn shared_budget_caps_authenticated_reads_and_resets() {
	let now = Instant::now();
	let mut budget = ReadBudget {
		period_started: now,
		used: 0,
	};
	for _ in 0..MAX_READS_PER_SECOND {
		assert!(budget.allow(now));
	}
	assert!(!budget.allow(now));
	assert!(budget.allow(now + Duration::from_secs(1)));
}

fn open(fixture: &ProjectFixture) -> EditorWorkspace {
	let location = ProjectLocation::from_manifest(&fixture.manifest_path()).unwrap();
	EditorWorkspace::open_project_with_notifier(location, || {}).unwrap()
}

fn issue(access: &Arc<Access>, shared: &WorkspaceSlot, exit: &Arc<EditorExitState>) -> Connection {
	issue_with_resources(access, shared, exit, ReadResources::default())
}

fn issue_with_resources(
	access: &Arc<Access>,
	shared: &WorkspaceSlot,
	exit: &Arc<EditorExitState>,
	resources: ReadResources,
) -> Connection {
	let workspace = shared.lock().unwrap();
	access
		.issue(
			access.page().unwrap(),
			workspace.as_ref().unwrap(),
			Arc::clone(shared),
			Arc::clone(exit),
			resources,
		)
		.unwrap()
}

fn tool(grant: &Connection, name: &str, arguments: Value) -> Value {
	match call(
		grant,
		Operation::Call {
			name: name.into(),
			arguments,
		},
	) {
		Some(Response::Ok(result)) => result,
		Some(Response::ToolError(message)) => panic!("{name} returned an error: {message}"),
		Some(Response::Denied) => panic!("{name} was denied"),
		Some(Response::InvalidArguments) => panic!("{name} rejected its arguments"),
		None => panic!("{name} transport closed without a response"),
	}
}

fn call(grant: &Connection, operation: Operation) -> Option<Response> {
	relay(grant.port, &grant.token, operation)
}

fn relay(port: u16, token: &str, operation: Operation) -> Option<Response> {
	let mut stream =
		TcpStream::connect_timeout(&wire::address(port).into(), Duration::from_secs(1)).ok()?;
	let request = serde_json::to_string(&Request {
		token: token.into(),
		operation,
	})
	.unwrap();
	writeln!(stream, "{request}").ok()?;
	let bytes = read_frame(
		&mut BufReader::new(DeadlineRead::new(&stream, Duration::from_secs(2))),
		wire::MAX_RESPONSE_BYTES,
	)
	.ok()??;
	serde_json::from_slice(&bytes).ok()
}

fn assert_denied(grant: &Connection) {
	assert!(matches!(
		call(grant, Operation::List),
		None | Some(Response::Denied)
	));
}

fn external_client(worker: &Path, grant: &Connection) -> Vec<Value> {
	let mut child = std::process::Command::new(worker)
		.arg("--mcp")
		.env(wire::PORT_ENV, grant.port.to_string())
		.env(wire::TOKEN_ENV, &grant.token)
		.stdin(Stdio::piped())
		.stdout(Stdio::piped())
		.stderr(Stdio::piped())
		.spawn()
		.unwrap();
	let mut stdin = child.stdin.take().unwrap();
	for request in [
		json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
			"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"fixture","version":"1"}
		}}),
		json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
		json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
		json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"editor.inspect"}}),
	] {
		writeln!(stdin, "{request}").unwrap();
	}
	drop(stdin);
	let output = child.wait_with_output().unwrap();
	assert!(
		output.status.success(),
		"{}",
		String::from_utf8_lossy(&output.stderr)
	);
	String::from_utf8(output.stdout)
		.unwrap()
		.lines()
		.map(|line| serde_json::from_str(line).unwrap())
		.collect()
}
