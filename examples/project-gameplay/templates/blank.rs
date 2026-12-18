//! Edit this file to define your project's rules.
use engine_script_sdk::{Game, Gameplay, export_gameplay};

struct Rules;

impl Gameplay for Rules {
	fn update(game: &mut Game<'_>) -> Result<(), String> {
		game.hud("Project gameplay", "Ready", 0, false);
		Ok(())
	}
}

export_gameplay!(Rules);
