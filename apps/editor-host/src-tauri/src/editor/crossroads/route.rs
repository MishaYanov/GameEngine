//! Plan from the actual scene and prove each leg in Play. Never teleport to a target.
use crate::editor::walking_check::{position, WalkingCheck};
use gameplay_catalog::expedition::{
	visible_distance_squared, ExpeditionProgress, Stage, ID, INTERACTION_RANGE,
};
use runtime::{
	editor::{EditorSession, GameplayEvidence},
	input::{ActionBinding, InputActionMap, InputProfile},
};
use std::sync::atomic::{AtomicBool, Ordering};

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
fn interact_key(
	map: Option<&InputActionMap>,
	profile: Option<&InputProfile>,
) -> Result<String, String> {
	let key = if let Some(map) = map {
		map.actions
			.iter()
			.find(|a| a.id == "interact")
			.and_then(|a| {
				a.bindings.iter().find_map(|b| match b {
					ActionBinding::Key { key } => Some(key.physical_code()),
					_ => None,
				})
			})
	} else {
		profile
			.and_then(|p| p.actions.iter().find(|a| a.id == "interact"))
			.map(|a| a.key.physical_code())
	};
	key.ok_or_else(|| "The automatic route requires a keyboard binding for interact.".into())
}

fn progress(sim: &EditorSession) -> Result<&ExpeditionProgress, String> {
	sim.play_progress::<ExpeditionProgress>()
		.ok_or_else(|| "Open the Expedition startup scene.".into())
}

fn advance(
	driver: &mut WalkingCheck,
	interact: &str,
	sim: &mut EditorSession,
	roles: &[&str],
) -> Result<(), String> {
	let before = progress(sim)?;
	let stage = before.stage();
	let pack = before.inventory();
	for _ in 0..3 {
		driver.walk_visible(sim, roles, INTERACTION_RANGE, visible_distance_squared)?;
		driver.step(sim, None)?;
		driver.step(sim, Some(interact))?;
		driver.step(sim, None)?;
		let state = progress(sim)?;
		if state.stage() != stage
			|| (stage == Stage::Gather
				&& state.inventory().timber + state.inventory().oil > pack.timber + pack.oil)
		{
			return Ok(());
		}
	}
	let at = position(sim)?.to_array();
	Err(format!(
		"Stopped at {at:.1?}. Check clearance, visibility and the {} binding.",
		interact
	))
}

fn checkpoint(driver: &mut WalkingCheck, sim: &mut EditorSession) -> Result<(), String> {
	let p = progress(sim)?;
	let inventory = p.inventory();
	let restored = ExpeditionProgress::from_bytes(&p.to_bytes()?, sim.project())?;
	let checkpoint = restored
		.checkpoint()
		.ok_or("Supply pickup did not set a checkpoint.")?;
	let scene = restored.restored_document(&sim.authored_document())?;
	let prepared = sim.prepare_restored_game(
		sim.play_scene_id().ok_or("No active scene.")?.clone(),
		scene.into(),
		restored,
	)?;
	sim.commit_play_scene(prepared)?;
	driver.step(sim, None)?;
	let moved = position(sim)?.distance(checkpoint.into());
	if !moved.is_finite() || moved > 0.2 || progress(sim)?.inventory() != inventory {
		return Err("Checkpoint lost the player or inventory.".into());
	}
	Ok(())
}

fn run(
	sim: &mut EditorSession,
	cancel: &AtomicBool,
	report: &mut GameplayEvidence,
) -> Result<String, String> {
	let mut driver = WalkingCheck::start(sim, cancel, report)?;
	let interact = interact_key(
		sim.play_input_action_map(),
		sim.project().input_profile.as_ref(),
	)?;
	let mut checked = false;
	loop {
		let state = progress(sim)?;
		let stage = state.stage();
		let roles: &[&str] = match stage {
			Stage::MeetKeeper => &["keeper"],
			Stage::Gather if state.inventory().timber != 0 => &["oil"],
			Stage::Gather if state.inventory().oil != 0 => &["timber"],
			Stage::Gather => &["timber", "oil"],
			Stage::Relight => &["beacon"],
			Stage::Complete => break,
		};
		advance(&mut driver, &interact, sim, roles)
			.map_err(|reason| format!("Couldn't reach {}. {reason}", roles.join(" or ")))?;
		if stage == Stage::Gather && !checked {
			checkpoint(&mut driver, sim)?;
			checked = true;
		}
	}
	if !checked {
		return Err("Could not verify the supply checkpoint.".into());
	}
	Ok(format!("Used movement keys and {}, met the keeper, restored the checkpoint with supplies and lit the beacon.", interact))
}

#[test]
fn route_uses_active_keyboard_bindings_and_rejects_gamepad_only_actions() {
	use crate::editor::walking_check::movement_keys;
	use runtime::input::{Key, MovementBindings};
	let mut map = InputActionMap::starter();
	let movement = map.actions.iter_mut().find(|a| a.id == "move").unwrap();
	movement.bindings = vec![ActionBinding::KeyboardVector {
		keys: MovementBindings::ARROWS,
	}];
	let button = map.actions.iter_mut().find(|a| a.id == "attack").unwrap();
	button.id = "interact".into();
	assert_eq!(
		movement_keys(Some(&map), None).unwrap(),
		MovementBindings::ARROWS
	);
	assert_eq!(
		interact_key(Some(&map), None).unwrap(),
		Key::F.physical_code()
	);
	map.actions
		.iter_mut()
		.find(|a| a.id == "interact")
		.unwrap()
		.bindings
		.retain(|b| !matches!(b, ActionBinding::Key { .. }));
	assert!(interact_key(Some(&map), Some(&InputProfile::default()))
		.unwrap_err()
		.contains("interact"));
}
