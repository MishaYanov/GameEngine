//! A signal tower accepts W, S, W in order. A wrong signal extinguishes all lamps.
use engine_script_sdk::{Game, Gameplay, export_gameplay};
mod sequence;
use sequence::{CODE, LAMPS, PROMPTS, advance};

struct SignalTower;

impl Gameplay for SignalTower {
	fn enter(game: &mut Game<'_>) -> Result<(), String> {
		let progress = step(game)?;
		display(game, progress);
		Ok(())
	}

	fn update(game: &mut Game<'_>) -> Result<(), String> {
		let mut progress = step(game)?;
		if progress < CODE.len() {
			for signal in ["north", "south"] {
				if game.pressed(signal) {
					progress = advance(progress, signal);
					game.set("step", progress as i32);
					display(game, progress);
					if progress == CODE.len() {
						game.save();
					}
					break;
				}
			}
		}
		game.hud(
			"Signal Tower",
			PROMPTS[progress],
			progress as i32,
			progress == CODE.len(),
		);
		Ok(())
	}
}

fn step(game: &Game<'_>) -> Result<usize, String> {
	let index = game.get("step") as usize;
	if index > CODE.len() {
		return Err("Invalid signal sequence progress".into());
	}
	Ok(index)
}

fn display(game: &mut Game<'_>, progress: usize) {
	for (index, lamp) in LAMPS.iter().enumerate() {
		let color = if index < progress {
			[1.0, 0.64, 0.04, 1.0]
		} else {
			[0.12, 0.14, 0.2, 1.0]
		};
		game.tint(lamp, color);
	}
}

export_gameplay!(SignalTower);
