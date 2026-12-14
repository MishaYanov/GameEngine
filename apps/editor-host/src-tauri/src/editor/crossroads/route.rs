//! Exercise the ordinary keyboard path, including a checkpoint round trip.
//! A moved objective is reported as a route failure. Never teleport to it.
use bridge::editor::{EditorCommandDto, EditorCommandRequest};
use gameplay_catalog::expedition::{ExpeditionProgress, Settings, Stage, ID};
use runtime::{
	editor::{EditorSession, GameplayEvidence},
	input::{ActionBinding, InputActionMap, InputProfile},
};
use std::{
	collections::HashSet,
	sync::atomic::{AtomicBool, Ordering},
	time::{Duration, Instant},
};

pub(crate) fn check_route(
	sim: &mut EditorSession,
	cancel: &AtomicBool,
	report: &mut GameplayEvidence,
) -> Result<(), String> {
	if sim.project().gameplay_module.as_deref() != Some(ID)
		|| sim.active_scene_id() != &sim.project().startup_scene_id
	{
		return Ok(());
	}
	let result = run(sim, cancel, report);
	if cancel.load(Ordering::Acquire) {
		return Err("Check cancelled".into());
	}
	report.record(
		"Expedition",
		result.is_ok(),
		result.unwrap_or_else(|reason| reason),
	);
	Ok(())
}

// An authored Input Actions map takes precedence over the legacy key profile.
// Do not fall back to stale keys for gamepad-only bindings.
fn route_keys(
	map: Option<&InputActionMap>,
	profile: Option<&InputProfile>,
) -> Result<(String, String), String> {
	let (forward, interact) = if let Some(map) = map {
		let keyboard = |name: &str| {
			map.actions
				.iter()
				.find(|a| a.id == name)?
				.bindings
				.iter()
				.find_map(|binding| match binding {
					ActionBinding::KeyboardVector { keys } if name == "move" => {
						Some(keys.positive_y.physical_code())
					}
					ActionBinding::Key { key } if name == "interact" => Some(key.physical_code()),
					_ => None,
				})
		};
		(keyboard("move"), keyboard("interact"))
	} else {
		let defaults = InputProfile::default();
		let profile = profile.unwrap_or(&defaults);
		(
			Some(profile.movement.positive_y.physical_code()),
			profile
				.actions
				.iter()
				.find(|a| a.id == "interact")
				.map(|a| a.key.physical_code()),
		)
	};
	Ok((
		forward.ok_or("The automatic route requires a keyboard binding for move.")?,
		interact.ok_or("The automatic route requires a keyboard binding for interact.")?,
	))
}

fn run(
	sim: &mut EditorSession,
	cancel: &AtomicBool,
	report: &mut GameplayEvidence,
) -> Result<String, String> {
	let started = Instant::now();
	let hz = report.fixed_hz;
	let mut codes = HashSet::new();
	let mut sequence = 0;
	let mut step = |sim: &mut EditorSession, code: Option<&str>| -> Result<(), String> {
		if cancel.load(Ordering::Acquire) || started.elapsed() > Duration::from_secs(18) {
			return Err("Route cancelled or timed out.".into());
		}
		codes.clear();
		if let Some(key) = code {
			codes.insert(key.to_owned());
		}
		let scope = sim
			.local_input_scope()
			.ok_or("Route needs a local player.")?;
		sequence += 1;
		if !sim.submit_ordered_play_controls_from_codes(
			&scope,
			sequence,
			&codes,
			Default::default(),
			Default::default(),
		)? {
			return Err("Local player input changed.".into());
		}
		// The fixed stepper accepts at most 250 ms per call, including at 1–3 Hz.
		let chunks = 4u32.div_ceil(hz);
		for _ in 0..chunks {
			let outcome = sim.tick(1.0 / f64::from(hz * chunks))?;
			report.ticks += outcome.steps;
		}
		Ok(())
	};
	sim.execute_command(EditorCommandRequest {
		expected_revision: sim.revision(),
		command: EditorCommandDto::StartPlay,
	})?;
	let (forward, interact) = route_keys(
		sim.play_input_action_map(),
		sim.project().input_profile.as_ref(),
	)?;
	let doc = sim.authored_document();
	let position = |s: &EditorSession| {
		s.render_world()
			.and_then(|w| w.data().local_player())
			.map(|p| p.transform.position)
			.ok_or("No player in this scene.")
	};
	let target = |role: &str| {
		doc.bindings
			.get(role)
			.and_then(|key| doc.entities.iter().find(|e| &e.key == key))
			.map(|entity| entity.transform.position[2])
			.ok_or_else(|| format!("Bind {role} in the scene."))
	};
	// The template faces negative Z. Visit the supplies in encounter order
	// even when their bindings have been swapped by the author.
	let mut supplies = [("timber", target("timber")?), ("oil", target("oil")?)];
	supplies.sort_by(|a, b| b.1.total_cmp(&a.1));
	let either = Settings::from_project(sim.project())?.resource_target == 1;
	let mut checkpoint_checked = false;
	for (role, z) in [
		("keeper", target("keeper")?),
		supplies[0],
		supplies[1],
		("beacon", target("beacon")?),
	] {
		let supply = matches!(role, "timber" | "oil");
		if supply && either && checkpoint_checked {
			continue;
		}
		for _ in 0..hz * 6 {
			if position(sim)?[2] - z <= if role == "keeper" { 1.6 } else { 0.85 } {
				break;
			}
			step(sim, Some(&forward))?;
		}
		step(sim, None)?;
		step(sim, Some(&interact))?;
		step(sim, None)?;
		let p = sim
			.play_progress::<ExpeditionProgress>()
			.ok_or("Open the Expedition startup scene.")?;
		let passed = match role {
			"keeper" => p.stage() == Stage::Gather,
			"timber" | "oil" if either => p.stage() == Stage::Relight,
			"timber" => p.inventory().timber > 0,
			"oil" => p.inventory().oil > 0,
			_ => p.complete(),
		};
		if !passed {
			if either && role == supplies[0].0 && p.stage() == Stage::Gather {
				continue;
			}
			let at = position(sim)?;
			return Err(format!(
				"Couldn't reach {role} at {at:.1?}. Check the forward route and {interact} binding."
			));
		}
		if supply && !checkpoint_checked {
			let inventory = p.inventory();
			let restored = ExpeditionProgress::from_bytes(&p.to_bytes()?, sim.project())?;
			let checkpoint = restored
				.checkpoint()
				.ok_or("Supply pickup did not set a checkpoint.")?;
			let scene = restored.restored_document(&doc)?;
			let prepared = sim.prepare_restored_game(
				sim.play_scene_id().ok_or("No active scene.")?.clone(),
				scene.into(),
				restored,
			)?;
			sim.commit_play_scene(prepared)?;
			step(sim, None)?;
			let moved = glam::Vec3::from(position(sim)?).distance(checkpoint.into());
			if !moved.is_finite()
				|| moved > 0.2
				|| !sim
					.play_progress::<ExpeditionProgress>()
					.is_some_and(|p| p.inventory() == inventory)
			{
				return Err("Checkpoint lost the player or inventory.".into());
			}
			checkpoint_checked = true;
		}
	}
	Ok(format!("Used {forward} and {interact}, met the keeper, restored the checkpoint with supplies and lit the beacon."))
}

#[test]
fn route_uses_active_keyboard_bindings_and_rejects_gamepad_only_actions() {
	use runtime::input::{Key, MovementBindings};
	let mut map = InputActionMap::starter();
	let movement = map.actions.iter_mut().find(|a| a.id == "move").unwrap();
	movement.bindings = vec![ActionBinding::KeyboardVector {
		keys: MovementBindings::ARROWS,
	}];
	let button = map.actions.iter_mut().find(|a| a.id == "attack").unwrap();
	button.id = "interact".into();
	assert_eq!(
		route_keys(Some(&map), None).unwrap(),
		(Key::ArrowUp.physical_code(), Key::F.physical_code())
	);
	map.actions
		.iter_mut()
		.find(|a| a.id == "interact")
		.unwrap()
		.bindings
		.retain(|b| !matches!(b, ActionBinding::Key { .. }));
	assert!(route_keys(Some(&map), Some(&InputProfile::default()))
		.unwrap_err()
		.contains("interact"));
}
