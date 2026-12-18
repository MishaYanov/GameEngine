pub const CODE: [&str; 3] = ["north", "south", "north"];
pub const LAMPS: [&str; 3] = ["left", "middle", "right"];
pub const PROMPTS: [&str; 4] = ["Send north", "Send south", "Repeat north", "Beacon active"];

pub fn advance(step: usize, signal: &str) -> usize {
	if CODE[step] == signal { step + 1 } else { 0 }
}
