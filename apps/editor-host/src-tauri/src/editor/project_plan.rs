//! A shared, non-mutating plan for the desktop and MCP. Only a desktop action
//! may run project gameplay. The external client gets bounded evidence, never
//! the ability to run scripts or accept a proposed edit.
use super::{
	game_builder::{string, BuilderRequest},
	EditorWorkspace,
};
use runtime::{
	asset_catalog::AssetId,
	editor::game_builder::{GameBuilderDraft, GAME_BUILDER_STEPS},
};
use serde_json::{json, Value};
#[path = "project_plan/objective_routes.rs"]
mod objective_routes;
#[cfg(test)]
#[path = "project_plan_tests.rs"]
mod tests;
use std::sync::{
	atomic::{AtomicBool, Ordering},
	Arc, Mutex,
};

pub(super) struct CheckJob {
	id: String,
	revision: u64,
	asset_generation: u64,
	scene: String,
	cancel: Arc<AtomicBool>,
	result: Arc<Mutex<Option<Result<Value, String>>>>,
}
impl Drop for CheckJob {
	fn drop(&mut self) {
		self.cancel.store(true, Ordering::Release);
	}
}

impl EditorWorkspace {
	pub(crate) fn plan_action(&mut self, req: BuilderRequest) -> Result<Value, String> {
		self.check_builder(req.expected_generation, req.expected_revision)?;
		match req.action.as_str() {
			"project_plan" => self.project_plan(&req.data, false),
			"run_checks" => self.begin_checks(),
			"poll_checks" | "cancel_checks" => {
				let id = string(&req.data, "id")?;
				let job = self
					.plan_checks
					.as_ref()
					.filter(|j| j.id == id)
					.ok_or("This gameplay check has expired.")?;
				if req.action == "cancel_checks" {
					job.cancel.store(true, Ordering::Release);
				}
				self.check_evidence(false)
			}
			_ => Err("Unknown project action".into()),
		}
	}

	fn begin_checks(&mut self) -> Result<Value, String> {
		if let Some(job) = &self.plan_checks {
			if job
				.result
				.lock()
				.map_err(|_| "Gameplay result unavailable")?
				.is_none()
			{
				if job.revision == self.backend.session().revision()
					&& job.asset_generation == self.scene_warming.asset_generation()
					&& !job.cancel.load(Ordering::Acquire)
				{
					return self.check_evidence(false);
				}
				job.cancel.store(true, Ordering::Release);
				return Err("The previous check is stopping. Run again shortly.".into());
			}
		}
		let session = self.backend.session();
		let run = session.capture_gameplay_checks_with(|sim, cancel, report| {
			objective_routes::check(sim, cancel, report)?;
			super::crossroads::check_route(sim, cancel, report)
		})?;
		let cancel = Arc::new(AtomicBool::new(false));
		let result = Arc::new(Mutex::new(None));
		let job = CheckJob {
			id: AssetId::generate().as_str().to_owned(),
			revision: session.revision(),
			scene: session.active_scene_id().as_str().to_owned(),
			asset_generation: self.scene_warming.asset_generation(),
			cancel: cancel.clone(),
			result: result.clone(),
		};
		std::thread::Builder::new()
			.name("gameplay-check".into())
			.stack_size(8 * 1024 * 1024)
			.spawn(move || {
				let output = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
					run(&cancel).map(|report| json!(report))
				}))
				.unwrap_or_else(|_| Err("Gameplay worker stopped unexpectedly".into()));
				if let Ok(mut target) = result.lock() {
					*target = Some(output);
				}
			})
			.map_err(|e| e.to_string())?;
		self.plan_checks = Some(job);
		self.check_evidence(false)
	}

	pub(crate) fn check_evidence(&self, external: bool) -> Result<Value, String> {
		let session = self.backend.session();
		let Some(job) = &self.plan_checks else {
			return Ok(json!({"state":"not_run"}));
		};
		if session.revision() != job.revision
			|| job.scene != session.active_scene_id().as_str()
			|| self.scene_warming.asset_generation() != job.asset_generation
		{
			job.cancel.store(true, Ordering::Release);
			return Ok(json!({"state":"stale"}));
		}
		let mut report = json!({"scene":job.scene,"revision":job.revision});
		if !external {
			report["id"] = json!(job.id);
		}
		if job.cancel.load(Ordering::Acquire) {
			report["state"] = json!("cancelled");
			return Ok(report);
		}
		let result = job
			.result
			.lock()
			.map_err(|_| "Gameplay result unavailable")?;
		report["state"] = match result.as_ref() {
			None => json!("running"),
			Some(Err(error)) => {
				report["error"] = if external {
					json!("Gameplay could not start. Inspect the desktop editor for details.")
				} else {
					json!(error)
				};
				json!("error")
			}
			Some(Ok(evidence)) => {
				report["evidence"] = evidence.clone();
				if let Some(rows) = report["evidence"]["checks"].as_array_mut() {
					for row in rows {
						let id = row["name"]
							.as_str()
							.unwrap_or_default()
							.to_ascii_lowercase()
							.replace(' ', "-");
						if row["passed"] != true {
							row["fix"] = json!(check_fix(&id));
							// Route errors can originate in local asset and script loaders.
							// Only desktop reviewers receive their diagnostic text.
							if external
								&& matches!(
									id.as_str(),
									"expedition" | "key-and-door" | "supply-pickup"
								) {
								row["detail"] = json!("The route failed. Inspect the desktop gameplay checks for details.");
							}
						}
						row["id"] = json!(id);
					}
				}
				let passed = evidence["checks"].as_array().is_some_and(|items| {
					!items.is_empty() && items.iter().all(|c| c["passed"] == true)
				});
				if passed {
					json!("passed")
				} else {
					json!("failed")
				}
			}
		};
		Ok(report)
	}

	pub(crate) fn project_plan(&self, args: &Value, external: bool) -> Result<Value, String> {
		let session = self.backend.session();
		let ready = session.game_builder_status();
		let current = session.game_builder_current();
		let profile = args
			.get("profile")
			.map(|_| string(args, "profile"))
			.transpose()?
			.unwrap_or(&current.profile)
			.to_owned();
		let mut draft = GameBuilderDraft::for_profile(&profile)?;
		let starter = args
			.get("starter")
			.map(|_| string(args, "starter"))
			.transpose()?
			.unwrap_or("map");
		if !matches!(starter, "map" | "forest" | "village" | "crossroads") {
			return Err("Choose map, forest, village or crossroads.".into());
		}
		let mut source = Value::Null;
		// Use a single result even if the worker finishes while checking a document.
		let checks = self.check_evidence(external)?;
		let mut requested = draft.steps.clone();
		let task = args
			.get("task_id")
			.map(|_| string(args, "task_id"))
			.transpose()?;
		if task.is_some() && (args.get("id").is_none() || args.get("expected_hash").is_none()) {
			return Err("Select a document and its current hash before planning a task.".into());
		}
		if session.project().gameplay_module.as_deref() == Some("expedition") {
			// Expedition uses its own actors, pickups and objectives.
			requested.retain(|step| !matches!(step.as_str(), "npc" | "objective" | "supplies"));
		}
		if let Some(id) = args.get("id") {
			let id = id.as_str().ok_or("Expected a document identifier")?;
			let offset = args
				.get("offset")
				.map(|v| v.as_u64().ok_or("Expected a task offset"))
				.transpose()?
				.unwrap_or(0);
			source = self.design_with_evidence(
				json!({"action":"tasks","id":id,"offset":offset,"task_id":task}),
				external,
				&checks,
			)?;
			if args
				.get("expected_hash")
				.is_some_and(|hash| hash != &source["hash"])
			{
				return Err("The source document changed. Review the latest revision.".into());
			}
			if task.is_some() {
				requested.clear();
			}
			requested.extend(
				source["planned_steps"]
					.as_array()
					.into_iter()
					.flatten()
					.filter_map(Value::as_str)
					.map(str::to_owned),
			);
			if task.is_some() {
				// A focused review includes only the linked modules and essential dependencies.
				if requested.iter().any(|s| {
					matches!(
						s.as_str(),
						"camera" | "input" | "spawn" | "objective" | "supplies" | "npc"
					)
				}) {
					requested.push("player".into());
				}
				if requested
					.iter()
					.any(|s| matches!(s.as_str(), "spawn" | "objective" | "supplies" | "npc"))
				{
					requested.push("map".into());
				}
			}
		}
		let ready_json = json!(ready);
		let world = !ready.map && starter != "map" && requested.iter().any(|s| s == "map");
		let mut steps = vec![];
		let mut missing = vec![];
		for step in GAME_BUILDER_STEPS {
			if !requested.iter().any(|s| s == step) {
				continue;
			}
			let complete = ready_json[step] == true;
			let manual = step == "animation";
			if !complete && !manual && !(world && step == "map") {
				missing.push(step.to_owned());
			}
			steps.push(json!({"id":step,"complete":complete,"tool":if world&&step=="map"{"world.preview"}else if manual{"inspector"}else{"setup.preview"}}));
		}
		let mut target = draft.spawn;
		if ready.player {
			// Keep authored settings but use the selected profile for missing modules.
			draft.player_key = current.player_key;
			target = current.spawn;
			draft.walk_speed = current.walk_speed;
			draft.jump_speed = current.jump_speed;
			draft.acceleration = current.acceleration;
			draft.gravity = current.gravity;
			draft.movement = current.movement;
			draft.jump_key = current.jump_key;
			draft.input_asset = current.input_asset;
			draft.yaw_degrees = current.yaw_degrees;
		} else if ready.map {
			if let Some((recipe, _)) = super::world_builder::mcp::applied(self)? {
				let [a, b, c, d] = recipe.bounds;
				let (x, z) = recipe
					.drawings
					.iter()
					.find(|p| p.id.starts_with("spawn-"))
					.and_then(|p| p.points.first())
					.map(|p| (p.x, p.z))
					.unwrap_or_else(|| {
						if recipe.drawings.iter().any(|p| p.id == "perimeter") {
							(-8., 0.)
						} else {
							((a + c) / 2., (b + d) / 2.)
						}
					});
				target = [x, 0., z];
			}
		}
		draft.steps = missing;
		align_setup(&mut draft, target);
		let next = if world {
			"world.preview"
		} else if !draft.steps.is_empty() {
			"setup.preview"
		} else if steps.iter().any(|s| s["complete"] != true) {
			"inspector"
		} else if checks["state"] == "passed" {
			"review"
		} else {
			"project.checks"
		};
		let catalog = runtime::assets::project_assets::load_catalog(&self.asset_root)?;
		let mut assets = std::collections::BTreeMap::<String, usize>::new();
		for item in &catalog.assets {
			*assets.entry(format!("{:?}", item.kind)).or_default() += 1;
		}
		// Never expose a scene capture here. Selection transfers require an explicit blueprint request.
		draft.objects.clear();
		let setup = if world || draft.steps.is_empty() {
			Value::Null
		} else {
			json!(draft)
		};
		Ok(json!({
			"scene":session.active_scene_id(), "revision":session.revision(), "profile":profile,
			"assets":assets, "objects":session.authored_document().entities.len(),
			"steps":steps, "source":source, "checks":checks, "next":next,
			"setup":setup, "world":world.then_some(starter),
			"proposal_enabled":self.proposals_enabled(),
			"approval":"Preview first. Submit the preview hash for editor approval, refresh after each apply and run gameplay checks from the editor."
		}))
	}
}

fn check_fix(id: &str) -> Option<&'static str> {
	Some(match id {
		"player" => "Set up one active local player in Game Builder. Confirm it owns local input.",
		"camera" => "In Game Builder, attach Camera to the active player. Check the game camera and its parents are active.",
		"spawn" => "Place the spawn on a collidable floor with headroom. Review Spawn in Game Builder.",
		"movement" => "Bind a forward key in Input, check walk speed, then clear the path directly ahead of spawn.",
		"ground" => "Check terrain seams, floor collision and the route ahead of spawn for gaps. Retest from the same start.",
		"jump" => "Bind a keyboard Jump action and check the controller's jump speed, ground contact and clearance.",
		"npc-movement" => "Place both NPC endpoints on connected walkable cells. Rebuild navigation if the terrain changed.",
		"key-and-door" => "Check the key sensor and gate bindings. Keep a walkable path to the key while the gate is closed.",
		"supply-pickup" => "Check the pack sensor and the walkable path from spawn. Use Replay if the route requires jumping.",
		"restart" => "Reset gameplay state on scene start. Compare the player, interactions and inventory across two Play sessions.",
		"expedition" => "Check the keeper, timber, oil, herbs, beacon and camp bindings. Walk the route in Play and inspect the first missing objective.",
		_ => return None,
	})
}

pub(super) fn known_check(id: &str) -> bool {
	check_fix(id).is_some()
}

fn align_setup(draft: &mut GameBuilderDraft, target: [f32; 3]) {
	// A new map transforms the local spawn and every module together. On existing
	// terrain the same points are world coordinates and must be translated individually.
	let offset = glam::Vec3::from_array(target) - glam::Vec3::from_array(draft.spawn);
	if draft.includes("map") {
		draft.origin = offset.to_array();
		return;
	}
	draft.spawn = target;
	for point in [
		&mut draft.supply_position,
		&mut draft.key_position,
		&mut draft.door_position,
		&mut draft.npc_start,
		&mut draft.npc_destination,
	] {
		*point = (glam::Vec3::from_array(*point) + offset).to_array();
	}
}
