//! The short movement probe can miss objectives away from the spawn heading.
//! Follow their bindings on a fresh detached run and verify the actual trigger effects.
use crate::editor::walking_check::WalkingCheck;
use bridge::editor::{EditorCommandDto, EditorCommandRequest};
use runtime::editor::{EditorSession, GameplayEvidence};
use std::sync::atomic::{AtomicBool, Ordering};

const GATE: &str = "game_builder_door";
const PACK: &str = "game_builder_supply";
const DOOR_CHECK: &str = "Key and door";
const PACK_CHECK: &str = "Supply pickup";

pub(super) fn check(
	sim: &mut EditorSession,
	cancel: &AtomicBool,
	report: &mut GameplayEvidence,
) -> Result<(), String> {
	let doc = sim.authored_document();
	let passed = |name| {
		report
			.checks
			.iter()
			.any(|row| row.name == name && row.passed)
	};
	let gate = doc.bindings.contains_key(GATE);
	let need_key = gate && !passed(DOOR_CHECK);
	let need_pack = doc.bindings.contains_key(PACK) && !passed(PACK_CHECK);
	if !passed("Player") || !(need_key || need_pack) {
		return Ok(());
	}

	let run = (|| -> Result<_, String> {
		let mut driver = WalkingCheck::start(sim, cancel, report)?;
		// Open the gate in this run even if the straight movement probe opened
		// it in a previous run. The pack can be on the far side of the gate.
		let key = gate.then(|| visit(sim, &mut driver, "game_builder_key", GATE));
		let pack = need_pack.then(|| visit(sim, &mut driver, PACK, PACK));
		Ok((key, pack))
	})();
	if sim.is_playing() {
		sim.execute_command(EditorCommandRequest {
			expected_revision: sim.revision(),
			command: EditorCommandDto::StopPlay,
		})?;
	}
	if cancel.load(Ordering::Acquire) {
		return Err("Check cancelled".into());
	}
	let (key, pack) = run.unwrap_or_else(|reason| {
		(
			need_key.then(|| Err(reason.clone())),
			need_pack.then_some(Err(reason)),
		)
	});
	for (name, result, success) in [
		(
			DOOR_CHECK,
			key.filter(|_| need_key),
			"Walking to the key opened the gate",
		),
		(PACK_CHECK, pack, "Walking to the supply pack collected it"),
	] {
		if let Some(result) = result {
			report.checks.retain(|row| row.name != name);
			report.record(
				name,
				result.is_ok(),
				result.map_or_else(|why| why, |_| success.into()),
			);
		}
	}
	Ok(())
}

fn visit(
	sim: &mut EditorSession,
	driver: &mut WalkingCheck<'_>,
	trigger: &str,
	effect: &str,
) -> Result<(), String> {
	let active = |session: &EditorSession| {
		let data = session.render_world()?.data();
		let key = data.bindings.get(effect)?;
		data.entities
			.iter()
			.find(|e| &e.key == key)
			.map(|e| e.collision_enabled)
	};
	let original = sim.authored_document();
	let key = original
		.bindings
		.get(effect)
		.ok_or("Missing objective binding")?;
	if !original
		.entities
		.iter()
		.any(|e| &e.key == key && e.active && e.collision_enabled)
	{
		return Err(format!(
			"Expected an enabled {effect} at the start of the route."
		));
	}
	// The route to the key may already have crossed the supply sensor.
	if active(sim) == Some(false) {
		return Ok(());
	}
	let walked = driver.walk_to(sim, &[trigger], 0.45);
	if walked.is_ok() {
		driver.step(sim, None)?;
	}
	// Native sensors may fire before the controller reaches the exact target.
	if active(sim) == Some(false) {
		return Ok(());
	}
	walked?;
	Err(format!(
		"Reached {trigger} without triggering {effect}. Check the sensor and actor."
	))
}
