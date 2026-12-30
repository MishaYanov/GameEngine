use super::LIGHT;
use engine_script_sdk::Game;

pub fn restore(game: &mut Game<'_>) {
	game.visible("ember", false);
	game.tint("arch", LIGHT);
}

pub fn step(game: &mut Game<'_>) {
	if game.get("ember") == 0 {
		if game.entered("pickup", "walker") {
			game.set("ember", 1);
			game.emit("gather", game.local_position("ember").unwrap(), 1);
			game.save();
		}
		let detail = if game.character("walker").is_some_and(|m| m.crouched) {
			"Follow the gold path to the ember"
		} else {
			"Hold C and W to duck under the trunk"
		};
		game.hud("Woodland | Gather the last ember", detail, 0, false);
	} else {
		if game.events().iter().any(|event| event.name == "gather") {
			restore(game);
		}
		game.hud(
			"Woodland | Ember secured",
			"E to enter the workshop",
			1,
			false,
		);
		if game.pressed("use") {
			game.travel_to("workshop", "south");
		}
	}
}
