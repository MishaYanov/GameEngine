//! Count simulation time across scenes. Inspect ticks and seconds during Play.
use engine_script_sdk::{Game, Gameplay, export_gameplay};

struct Counter;

impl Gameplay for Counter {
	fn update(game: &mut Game<'_>) -> Result<(), String> {
		let ticks_per_second = game.step_seconds().recip().round() as i32;
		let ticks = game.get("ticks").saturating_add(1);
		if ticks >= ticks_per_second {
			game.set("ticks", 0);
			game.set("seconds", game.get("seconds").saturating_add(1));
		} else {
			game.set("ticks", ticks);
		}
		game.hud("Counter", "Elapsed seconds", game.get("seconds"), false);
		Ok(())
	}
}

export_gameplay!(Counter);
