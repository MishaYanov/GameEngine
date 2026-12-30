use super::{GOLD, LIGHT};
use engine_script_sdk::Game;

pub fn place(game: &mut Game<'_>, phase: i32) {
	let t = phase as f32 / 90.;
	for (i, star) in ["star-0", "star-1", "star-2"].iter().enumerate() {
		let angle = (t + i as f32 / 3.) * std::f32::consts::TAU;
		let (s, c) = angle.sin_cos();
		let radius = 2. - 1.1 * t;
		game.position(star, [c * radius, 2.4 + s * radius, -1.55]);
		if phase == 90 {
			game.tint(star, LIGHT);
		}
	}
	if phase == 90 {
		game.tint("disc", GOLD);
	}
}

pub fn step(game: &mut Game<'_>) {
	let phase = game.runtime("phase");
	if game.get("dawn") != 0 {
		game.hud(
			"Observatory | Dawn restored",
			"The meridian shines again. Q to revisit the workshop",
			3,
			true,
		);
		if game.pressed("back") {
			game.set_runtime("phase", 0);
			game.travel("workshop");
		}
	} else if game.events().iter().any(|event| event.name == "kindle") || phase > 0 {
		if phase == 0 {
			game.blend_camera(Some("vista"), 45);
		}
		let next = phase + 1;
		game.set_runtime("phase", next);
		place(game, next);
		game.hud(
			"Observatory | Aligning the stars",
			"Watch the three lights converge",
			2,
			false,
		);
		if next == 90 {
			game.set("dawn", 1);
			game.save();
		}
	} else if game.runtime("darkness") >= 480 {
		game.hud(
			"Observatory | Lost to the dark",
			"R to retry from the charged lens",
			0,
			false,
		);
	} else {
		let elapsed = game.runtime("darkness");
		game.set_runtime("darkness", elapsed + 1);
		game.hud(
			"Observatory | Restore dawn",
			&format!(
				"E to kindle the sun within {} s  /  Q to return",
				8 - elapsed / 60
			),
			2,
			false,
		);
		if game.pressed("back") {
			game.set_runtime("darkness", 0);
			game.travel("workshop");
		} else if game.pressed("use") && game.variable("focus_point").is_some() {
			game.emit("kindle", game.local_position("disc").unwrap(), 1);
		}
	}
}
