//! Lantern Meridian. Every checkpoint stores completed objectives, never animation clocks.
use engine_script_sdk::{Game, Gameplay, export_gameplay};

mod regions;
mod screens;

struct LanternMeridian;

impl Gameplay for LanternMeridian {
	fn enter(game: &mut Game<'_>) -> Result<(), String> {
		match game.scene() {
			"woodland" if game.get("ember") != 0 => regions::woodland::restore(game),
			"workshop" => regions::workshop::restore(game),
			"observatory" => {
				regions::observatory::place(game, if game.get("dawn") != 0 { 90 } else { 0 })
			}
			_ => (),
		}
		Ok(())
	}

	fn update(game: &mut Game<'_>) -> Result<(), String> {
		if game.pressed("retry") && game.get("ember") != 0 {
			game.retry_checkpoint();
			return Ok(());
		}
		// Apply committed world changes even when a screen takes input this tick.
		match game.scene() {
			"woodland" if game.events().iter().any(|e| e.name == "gather") => regions::woodland::restore(game),
			"workshop" if game.events().iter().any(|e| e.name == "focus") => regions::workshop::restore(game),
			_ => (),
		}
		if screens::update(game) {
			return Ok(());
		}
		match game.scene() {
			"woodland" => regions::woodland::step(game),
			"workshop" => regions::workshop::step(game),
			"observatory" => regions::observatory::step(game),
			_ => return Err("Unknown area".into()),
		}
		Ok(())
	}
}

export_gameplay!(LanternMeridian);
