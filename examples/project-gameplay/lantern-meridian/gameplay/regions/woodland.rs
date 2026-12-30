use super::LIGHT;
use engine_script_sdk::{Game, Value};

// Each ward owns a separate sensor and attack clock. Both use the same lunge.
const WARDS: [(&str, &str, &str, f32); 2] = [
	("west-ward", "west-field", "west", -1.65),
	("east-ward", "east-field", "east", 1.65),
];

fn guard(game: &mut Game<'_>) {
	for (actor, field, clock, home) in WARDS {
		let phase = game.runtime(clock);
		if phase == 0 && !game.entered(field, "walker") {
			continue;
		}
		let [_, y, z] = game.local_position(actor).unwrap();
		let reach = (12 - (phase - 12).abs()) as f32 / 12.;
		let position = [home * (1. - 0.75 * reach), y, z];
		game.position(actor, position);
		if phase == 12 {
			game.emit("strike", position, 1);
		}
		game.set_runtime(clock, (phase + 1) % 25);
	}
}

pub fn restore(game: &mut Game<'_>) {
	for (actor, _, _, _) in WARDS {
		game.visible(actor, false);
	}
	game.visible("ember", false);
	game.tint("arch", LIGHT);
}

pub fn step(game: &mut Game<'_>) {
	if game.get("ember") == 0 {
		guard(game);
		if game.entered("pickup", "walker") {
			game.set("ember", 1);
			game.set_variable("bag", Value::Items(vec![101]));
			game.emit("gather", game.local_position("ember").unwrap(), 1);
			game.save();
		}
		let detail = if game.character("walker").is_some_and(|m| m.crouched) {
			"Follow the gold path to the ember"
		} else {
			"Hold C and W to duck under the trunk   /   M for menu"
		};
		game.hud("Woodland | Gather the last ember", detail, 0, false);
	} else {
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
