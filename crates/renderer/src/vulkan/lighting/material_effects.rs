//! The renderer accepts only the fixed words produced by engine-core material effects.
//! Source types and parameter resolution live in the compiler. The device receives
//! three-component registers, with scalars broadcast across their components.

use super::LightingUniform;

const CLOCK_INPUT: u32 = 1 << 8;
const COUNT_MASK: u32 = 255;
const UNBOUND: u32 = 255;
const EMPTY: [[u32; 4]; 17] = [[0; 4]; 17];

impl LightingUniform {
	pub(crate) fn set_material_effects(&mut self, programs: &[[[u32; 4]; 17]]) -> Result<(), String> {
		if programs.len() > Self::MAX_MATERIAL_EFFECTS {
			return Err("At most eight material effects are supported per view".into());
		}
		let prior = (self.features[3] & COUNT_MASK) as usize;
		if &self.material_effects[..prior] == programs {
			return Ok(());
		}
		let mut flags = programs.len() as u32;
		for (index, program) in programs.iter().enumerate() {
			if validate(program).map_err(|message| format!("Material effect {}: {message}", index + 1))? {
				flags |= CLOCK_INPUT;
			}
		}
		// Validate the complete table before making any slot visible to the next draw.
		self.material_effects[..programs.len()].copy_from_slice(programs);
		if prior > programs.len() {
			self.material_effects[programs.len()..prior].fill(EMPTY);
		}
		self.features[3] = flags;
		Ok(())
	}

	pub(super) fn same_meter_effects(&self, other: &Self) -> bool {
		let flags = self.features[3];
		let count = (flags & COUNT_MASK) as usize;
		flags == other.features[3]
			&& (flags & CLOCK_INPUT == 0 || self.wet_horizon_time[3] == other.wet_horizon_time[3])
			&& self.material_effects[..count] == other.material_effects[..count]
	}
}

/// Return whether the program reads environmental time.
fn validate(words: &[[u32; 4]; 17]) -> Result<bool, &'static str> {
	let [count, base, emission, reserved] = words[0];
	if !(1..=16).contains(&count) || reserved != 0 {
		return Err("expected 1 to 16 registers and a zero reserved word");
	}
	if (base == UNBOUND && emission == UNBOUND)
		|| [base, emission].into_iter().any(|index| index != UNBOUND && index >= count)
	{
		return Err("invalid output register");
	}
	let mut animated = false;
	for (i, &[op, a, b, c]) in words[1..=count as usize].iter().enumerate() {
		let next = i as u32;
		let valid = match op {
			0 => [a, b, c].into_iter().all(|bits| f32::from_bits(bits).abs() <= 65504.0),
			1..=6 => a == 0 && b == 0 && c == 0,
			7 | 8 => a < next && b < next && c == 0,
			9 => a < next && b < next && c < next,
			10..=13 => a < next && b == 0 && c == 0,
			_ => false,
		};
		if !valid {
			return Err("invalid instruction, constant or forward register reference");
		}
		animated |= op == 4;
	}
	if words[1 + count as usize..].iter().any(|&word| word != [0; 4]) {
		return Err("unused instruction words must be zero");
	}
	Ok(animated)
}

#[cfg(test)]
mod tests {
	use super::*;

	fn base_program() -> [[u32; 4]; 17] {
		let mut program = EMPTY;
		program[0] = [1, 0, UNBOUND, 0];
		program[1] = [1, 0, 0, 0];
		program
	}

	#[test]
	fn effect_validation_rejects_bad_headers_literals_and_register_edges_atomically() {
		let mut lighting = LightingUniform::default();
		let valid = base_program();
		lighting.set_material_effects(&[valid; 8]).unwrap();
		let previous = lighting;
		assert!(lighting.set_material_effects(&[valid; 9]).is_err());
		for (index, bad) in [
			(0, [0, 0, UNBOUND, 0]),
			(0, [17, 0, UNBOUND, 0]),
			(0, [1, 1, UNBOUND, 0]),
			(0, [1, UNBOUND, u32::MAX, 0]),
			(0, [1, UNBOUND, UNBOUND, 0]),
			(0, [1, 0, 0, 1]),
			(1, [0, f32::INFINITY.to_bits(), 0, 0]),
			(1, [0, 0, f32::NAN.to_bits(), 0]),
			(1, [0, 0, 0, 65505.0_f32.to_bits()]),
			(1, [1, 1, 0, 0]),
			(1, [7, 0, 0, 0]),
			(1, [8, 0, u32::MAX, 0]),
			(1, [9, 0, 0, 1]),
			(1, [12, 0, 1, 0]),
			(1, [14, 0, 0, 0]),
			(16, [1, 0, 0, 0]),
		] {
			let mut program = valid;
			program[index] = bad;
			assert!(lighting.set_material_effects(&[valid, program]).is_err());
			assert!(previous.same_meter_lighting(&lighting));
		}
	}

	#[test]
	fn light_replacement_preserves_programs_and_only_time_inputs_wake_the_meter() {
		let mut program = base_program();
		let mut prior = LightingUniform::default();
		prior.set_material_effects(&[program]).unwrap();
		let mut next = LightingUniform::default();
		next.retain_environment(&prior);
		next.set_surface_time_seconds(1.0);
		assert!(prior.same_meter_lighting(&next));
		program[0] = [16, 15, UNBOUND, 0];
		program[2] = [4, 0, 0, 0];
		for i in 2..16 {
			program[i + 1] = [7, i as u32 - 1, 0, 0];
		}
		prior.set_material_effects(&[program; 8]).unwrap();
		next.retain_environment(&prior);
		assert!(prior.same_meter_lighting(&next));
		next.set_surface_time_seconds(1.0);
		assert!(!prior.same_meter_lighting(&next));
		next.set_material_effects(&[]).unwrap();
		assert_eq!(next.features[3], 0);
		assert_eq!(next.material_effects, [EMPTY; 8]);
	}
}
