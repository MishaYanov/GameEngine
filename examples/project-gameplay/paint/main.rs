//! W samples the bucket or changes rooms. S transfers the sample once.
use engine_script_sdk::{Game, Gameplay, export_gameplay};

const AZURE: i32 = 1;
const BLUE: [f32; 4] = [0.03, 0.38, 0.95, 1.0];

struct PaintRooms;

impl Gameplay for PaintRooms {
	fn enter(game: &mut Game<'_>) -> Result<(), String> {
		if game.scene() == "studio" && game.get("seal") == AZURE {
			paint(game);
		}
		Ok(())
	}

	fn update(game: &mut Game<'_>) -> Result<(), String> {
		let studio = game.scene() == "studio";
		if !studio && game.entered("arrival", "actor") {
			game.set("visited", 1);
		}
		if game.pressed("interact") {
			if !studio {
				game.travel("studio");
			} else if game.get("seal") == AZURE {
				game.travel("hall");
			} else if game.color("bucket").is_some() {
				game.set("sample", AZURE);
			} else {
				return Err("Studio requires a bucket".into());
			}
		} else if studio && game.pressed("apply") && game.get("sample") == AZURE {
			if game.get("seal") == 0 {
				game.set("seal", AZURE);
				game.set("rewards", game.get("rewards") + 1);
				paint(game);
			} else if game.get("visited") == 1 {
				game.set("confirmed", 1);
			}
		}

		let label = if game.get("sample") == AZURE {
			"Paint Azure"
		} else {
			"Paint Empty"
		};
		let visited = game.get("visited") == 1;
		let colored = game.color("seal") == Some(BLUE);
		let detail = if !studio {
			if visited { "Hall arrived" } else { "Hall" }
		} else if colored {
			"Seal Azure"
		} else {
			"Seal gray"
		};
		game.hud(
			label,
			detail,
			game.get("rewards"),
			studio && colored && game.get("confirmed") == 1,
		);
		Ok(())
	}
}

fn paint(game: &mut Game<'_>) {
	game.tint("bucket", [0.2, 0.2, 0.2, 1.0]);
	game.tint("seal", BLUE);
}

export_gameplay!(PaintRooms);
