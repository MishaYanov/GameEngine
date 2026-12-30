use super::{GOLD, LIGHT};
use engine_script_sdk::{Game, Value};

pub fn restore(game: &mut Game<'_>) {
	let Some(Value::Position([x, y, z])) = game.variable("focus_point").cloned() else {
		return;
	};
	game.position("focus-mark", [x, y, z + 0.08]);
	game.tint("lens", LIGHT);
	game.tint("shield", GOLD);
}

pub fn step(game: &mut Game<'_>) {
	if game.pressed("back") {
		game.travel("woodland");
		return;
	}
	if game.variable("focus_point").is_some() {
		if game.events().iter().any(|event| event.name == "focus") {
			restore(game);
		}
		game.hud(
			"Workshop | Lens charged",
			"E to enter the observatory  /  Q to return",
			2,
			false,
		);
		if game.pressed("use") {
			game.travel("observatory");
		}
		return;
	}
	let target = game.aim().and_then(|aim| aim.hit.as_ref());
	let detail = match target {
		Some(hit) if hit.entity == "lens" => {
			if game.pressed("use") && game.get("ember") != 0 {
				let point = hit.position;
				game.emit("focus", point, 1);
				game.set_variable("focus_point", Value::Position(point));
				game.save();
			}
			"Lens in sight! Press E to focus the ember"
		}
		Some(hit) if hit.entity == "shield" => "Shield in the way. Strafe right with D",
		_ => "Aim the center of the view at the cyan glass",
	};
	game.hud("Workshop | Focus the light", detail, 1, false);
}
