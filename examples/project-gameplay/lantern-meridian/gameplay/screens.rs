use engine_script_sdk::{Game, Value};

const PAGES: [&str; 5] = ["menu", "inventory", "book", "notes", "compass"];

fn show(game: &mut Game<'_>, page: i32) {
	if game.runtime("page") != 0 {
		game.pop_screen();
	}
	if page > 0 {
		game.push_priority_overlay(PAGES[page as usize - 1], 5, true, if page == 5 { 0.25 } else { 1. });
	}
	game.set_runtime("page", page);
}

pub fn update(game: &mut Game<'_>) -> bool {
	let page = game.runtime("page");
	if page == 0 && game.variable("bag").is_none() {
		game.set_variable("bag", Value::Items(Vec::new()));
	}
	for (action, destination) in [("menu", 1), ("inventory", 2), ("book", 3), ("compass", 5)] {
		if game.pressed(action) {
			if destination == 5 {
				game.set_runtime("sector", 1);
			}
			show(game, if page == destination { 0 } else { destination });
			return true;
		}
	}
	if page == 0 {
		return false;
	}
	if game.pressed("back") {
		show(game, 0);
	} else if page == 5 {
		let mut sector = game.runtime("sector");
		if game.pressed("next") {
			sector = sector % 4 + 1;
		} else if game.pointer_delta() != [0., 0.]
			&& let Some([x, y]) = game.pointer()
			&& let Some(index) = Game::radial_sector([x - 0.5, y - 0.5], 4, 0.07)
		{
			sector = i32::from(index) + 1;
		}
		if sector != game.runtime("sector") {
			game.set_runtime("sector", sector);
		}
		if game.pressed("use") {
			show(game, [0, 2, 3, 1, 0][sector as usize]);
		}
	} else if game.pressed("use") {
		show(game, match page { 3 => 4, 4 => 3, _ => 0 });
	}
	true
}
