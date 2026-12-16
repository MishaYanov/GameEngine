//! Bounded, acyclic surface expressions. Each instruction has one destination,
//! its index. No project-defined entry points, resource bindings or loops.
use super::definition::{MaterialParameters, MaterialValue};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MAX_EXPRESSIONS: usize = 16;
pub const MAX_PROGRAMS: usize = 8;
pub const UNBOUND: u32 = 255;
// Finite half-float range shared with material-effect.glsl.
const MAX_COMPONENT: f32 = 65_504.;

/// Word zero is the register count and the two color output indices.
/// Remaining words are an opcode and three operands or linear RGB bits.
pub type EffectWords = [[u32; 4]; MAX_EXPRESSIONS + 1];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialEffect {
	pub version: u8,
	pub expressions: Vec<Expression>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub base_color: Option<u8>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub emission: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Expression {
	Float { value: f32 },
	Color { value: [f32; 3] },
	Parameter { name: String },
	Base {},
	U {},
	V {},
	Time {},
	WorldY {},
	NormalY {},
	Add { a: u8, b: u8 },
	Multiply { a: u8, b: u8 },
	Mix { a: u8, b: u8, weight: u8 },
	Sine { input: u8 },
	Clamp { input: u8 },
	Invert { input: u8 },
	Fract { input: u8 },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PortType {
	Float,
	Color,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Reflection {
	pub registers: Vec<PortType>,
	pub parameters: BTreeMap<String, PortType>,
}

#[derive(Clone, Debug)]
pub struct CompiledEffect {
	words: EffectWords,
	pub reflection: Reflection,
}

impl MaterialEffect {
	/// Compile against resolved asset values. Overrides change literals only.
	pub fn compile(&self, values: &MaterialParameters) -> Result<CompiledEffect, String> {
		self.compile_named(values, &[])
	}

	pub(super) fn compile_named(
		&self,
		values: &MaterialParameters,
		origins: &[&str],
	) -> Result<CompiledEffect, String> {
		if self.version != 1 {
			return Err("Unsupported material effect version".into());
		}
		let count = self.expressions.len();
		if !(1..=MAX_EXPRESSIONS).contains(&count) {
			return Err(format!(
				"Material effects require 1 to {MAX_EXPRESSIONS} expressions"
			));
		}
		if self.base_color.is_none() && self.emission.is_none() {
			return Err("An effect must write base_color or emission".into());
		}
		let mut words = [[0; 4]; MAX_EXPRESSIONS + 1];
		let mut reflection = Reflection {
			registers: Vec::with_capacity(count),
			parameters: BTreeMap::new(),
		};
		for (i, expression) in self.expressions.iter().enumerate() {
			let (ty, word) = expression.lower(values, &mut reflection).map_err(|error| {
				match origins.get(i) {
					Some(name) => format!("Shader node {name:?}: {error}"),
					None => format!("Effect expression {i}: {error}"),
				}
			})?;
			words[i + 1] = word;
			reflection.registers.push(ty);
		}
		let color = |name: &str, index: Option<u8>| match index {
			None => Ok(UNBOUND),
			Some(i) if reflection.registers.get(i as usize) == Some(&PortType::Color) => {
				Ok(u32::from(i))
			}
			Some(i) => Err(match origins.get(usize::from(i)) {
				Some(node) => format!("Shader node {node:?} must supply a color for {name}"),
				None => format!("Effect output {name} expects a color, received register {i}"),
			}),
		};
		words[0] = [
			count as u32,
			color("base_color", self.base_color)?,
			color("emission", self.emission)?,
			0,
		];
		Ok(CompiledEffect { words, reflection })
	}
}

impl Expression {
	fn lower(
		&self,
		values: &MaterialParameters,
		reflection: &mut Reflection,
	) -> Result<(PortType, [u32; 4]), String> {
		use PortType::{Color, Float};
		let port = |i: u8| {
			reflection
				.registers
				.get(i as usize)
				.copied()
				.ok_or_else(|| format!("register {i} must refer to an earlier expression"))
		};
		let constant = |ty, rgb: [f32; 3]| {
			if !rgb.iter().all(|v| v.abs() <= MAX_COMPONENT) {
				return Err(format!(
					"effect constants must be finite and within +/-{MAX_COMPONENT}"
				));
			}
			let [x, y, z] = rgb.map(f32::to_bits);
			Ok((ty, [0, x, y, z]))
		};
		// This compact ABI is also consumed by the fixed material shader.
		match *self {
			Self::Float { value } => constant(Float, [value; 3]),
			Self::Color { value } => constant(Color, value),
			Self::Parameter { ref name } => {
				validate_parameter_name(name)?;
				let (ty, rgb) = match values.get(name) {
					Some(MaterialValue::Float(v)) => (Float, [*v; 3]),
					Some(MaterialValue::Color([r, g, b, _])) => (Color, [*r, *g, *b]),
					_ => return Err(format!("{name:?} must name an exposed float or color")),
				};
				reflection.parameters.insert(name.clone(), ty);
				constant(ty, rgb)
			}
			Self::Base {} => Ok((Color, [1, 0, 0, 0])),
			Self::U {} => Ok((Float, [2, 0, 0, 0])),
			Self::V {} => Ok((Float, [3, 0, 0, 0])),
			Self::Time {} => Ok((Float, [4, 0, 0, 0])),
			Self::WorldY {} => Ok((Float, [5, 0, 0, 0])),
			Self::NormalY {} => Ok((Float, [6, 0, 0, 0])),
			Self::Add { a, b } | Self::Multiply { a, b } => {
				let types = (port(a)?, port(b)?);
				let ty = if types == (Float, Float) {
					Float
				} else {
					Color
				};
				let op = if matches!(self, Self::Add { .. }) {
					7
				} else {
					8
				};
				Ok((ty, [op, a.into(), b.into(), 0]))
			}
			Self::Mix { a, b, weight } => {
				let ty = port(a)?;
				if ty != port(b)? || port(weight)? != Float {
					return Err("mix requires two matching inputs and a float weight".into());
				}
				Ok((ty, [9, a.into(), b.into(), weight.into()]))
			}
			Self::Sine { input } => Ok((port(input)?, [10, input.into(), 0, 0])),
			Self::Clamp { input } => Ok((port(input)?, [11, input.into(), 0, 0])),
			Self::Invert { input } => Ok((port(input)?, [12, input.into(), 0, 0])),
			Self::Fract { input } => Ok((port(input)?, [13, input.into(), 0, 0])),
		}
	}
}

/// Reference view of the raw surface evaluated on a fixed UV grid. It deliberately
/// excludes scene lights, camera exposure, post-processing and project textures.
#[derive(Debug, Serialize)]
pub struct Preview {
	pub size: usize,
	pub rgb: Vec<u8>,
	pub reflection: Reflection,
}

impl CompiledEffect {
	pub fn words(&self) -> EffectWords {
		self.words
	}

	pub fn preview(self, seconds: f32) -> Result<Preview, String> {
		if !seconds.is_finite() {
			return Err("Preview time must be finite".into());
		}
		const SIDE: usize = 48;
		let time = seconds.rem_euclid(4096.);
		let mut rgb = Vec::with_capacity(SIDE * SIDE * 3);
		for y in 0..SIDE {
			for x in 0..SIDE {
				let uv = [x, y].map(|i| (i as f32 + 0.5) / SIDE as f32);
				let tile = if (x / 6 + y / 6) % 2 == 0 { 0.7 } else { 0.25 };
				let color = self.evaluate(uv, time, glam::Vec3::splat(tile));
				rgb.extend(
					color
						.to_array()
						.map(|v| (v.clamp(0., 1.).powf(1. / 2.2) * 255.).round() as u8),
				);
			}
		}
		Ok(Preview {
			size: SIDE,
			rgb,
			reflection: self.reflection,
		})
	}

	fn evaluate(&self, [u, v]: [f32; 2], time: f32, base: glam::Vec3) -> glam::Vec3 {
		use glam::Vec3;
		let [count, color, emission, _] = self.words[0];
		let mut registers = [Vec3::ZERO; MAX_EXPRESSIONS];
		for i in 0..count as usize {
			let [op, a, b, c] = self.words[i + 1];
			let read = |index: u32| registers[index as usize];
			let raw = match op {
				0 => Vec3::from_array([a, b, c].map(f32::from_bits)),
				1 => base,
				2 => Vec3::splat(u),
				3 => Vec3::splat(v),
				4 => Vec3::splat(time),
				5 => Vec3::splat(1. - 2. * v),
				6 => Vec3::ZERO,
				7 => read(a) + read(b),
				8 => read(a) * read(b),
				9 => read(a).lerp(read(b), read(c).x.clamp(0., 1.)),
				10 => Vec3::from_array(read(a).to_array().map(f32::sin)),
				11 => read(a).clamp(Vec3::ZERO, Vec3::ONE),
				12 => Vec3::ONE - read(a),
				13 => read(a) - read(a).floor(),
				_ => unreachable!("Only compiled programs are executable"),
			};
			registers[i] = raw.clamp(Vec3::splat(-MAX_COMPONENT), Vec3::splat(MAX_COMPONENT));
		}
		let output = |index, fallback| {
			if index == UNBOUND {
				fallback
			} else {
				registers[index as usize]
			}
		};
		output(color, base).clamp(Vec3::ZERO, Vec3::ONE)
			+ output(emission, Vec3::ZERO).clamp(Vec3::ZERO, Vec3::splat(16.))
	}
}

// Public compiler entry points also accept typed inputs outside a material file.
// Bound the name before copying it into an expression or reflection.
pub(super) fn validate_parameter_name(name: &str) -> Result<(), String> {
	if crate::input::valid_game_action_id(name) {
		Ok(())
	} else {
		Err("Use a material parameter ID of up to 32 lowercase letters, digits or underscores, starting with a letter".into())
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::{
		asset_catalog::AssetId,
		material::definition::{MaterialBinding, MaterialDefinition},
	};
	use serde_json::json;

	fn compile(value: serde_json::Value) -> Result<CompiledEffect, String> {
		let source = json!({"schema_version": 1, "parameters": {}, "effect": value});
		let material = MaterialDefinition::from_json(source.to_string())?;
		material
			.compile_effect(&material.parameters)?
			.ok_or("Effect was lost".into())
	}

	#[test]
	fn two_programs_produce_different_reference_images_without_template_changes() {
		let reverse = compile(json!({"version":1, "expressions":[
			{"op":"base"}, {"op":"invert","input":0}
		], "base_color":1}))
		.unwrap();
		assert_eq!(reverse.words()[0], [2, 1, UNBOUND, 0]);
		let gradient = compile(json!({"version":1, "expressions":[
			{"op":"color","value":[1,0,0]}, {"op":"color","value":[0,0,1]},
			{"op":"u"}, {"op":"mix","a":0,"b":1,"weight":2}
		], "base_color":3}))
		.unwrap();
		let left = gradient.evaluate([0., 0.], 0., glam::Vec3::ZERO);
		let right = gradient.evaluate([1., 0.], 0., glam::Vec3::ZERO);
		assert_eq!((left, right), (glam::Vec3::X, glam::Vec3::Z));
		assert_ne!(
			reverse.preview(0.).unwrap().rgb,
			gradient.preview(0.).unwrap().rgb
		);
	}

	#[test]
	fn typed_binding_reflects_the_name_and_only_changes_the_resolved_literal() {
		let source = json!({
			"schema_version":1, "parameters":{"amount":{"type":"float","value":0.25}},
			"effect":{"version":1, "expressions":[
				{"op":"base"},{"op":"parameter","name":"amount"},{"op":"multiply","a":0,"b":1}
			],"emission":2}
		});
		let material = MaterialDefinition::from_json(source.to_string()).unwrap();
		let mut binding = MaterialBinding {
			asset_id: AssetId::generate(),
			overrides: Default::default(),
		};
		let initial = material.resolve_surface(&binding).unwrap().1.unwrap();
		assert_eq!(initial.reflection.parameters["amount"], PortType::Float);
		binding
			.overrides
			.insert("amount".into(), MaterialValue::Float(0.5));
		let changed = material.resolve_surface(&binding).unwrap().1.unwrap();
		assert_eq!(changed.words()[2][1], 0.5_f32.to_bits());
		assert_eq!(initial.words()[2][1], 0.25_f32.to_bits());
		binding
			.overrides
			.insert("amount".into(), MaterialValue::Float(f32::MAX));
		assert!(material.resolve_surface(&binding).is_err());
		assert_eq!(
			material,
			MaterialDefinition::from_json(material.to_json().unwrap()).unwrap()
		);
	}

	#[test]
	fn malformed_edges_types_resources_and_large_programs_are_rejected() {
		for expressions in [
			json!([]),
			json!([{"op":"base","url":"file"}]),
			json!([{"op":"time"}]),
			json!([{"op":"parameter","name":"missing"}]),
			json!([{"op":"loop"}]),
			json!([{"op":"invert","input":0}]),
			json!([{"op":"invert","input":1},{"op":"base"}]),
			json!([{"op":"base"},{"op":"u"},{"op":"mix","a":0,"b":1,"weight":0}]),
			json!([{"op":"base"},{"op":"float","value":65505}]),
			json!(vec![json!({"op":"base"}); MAX_EXPRESSIONS + 1]),
		] {
			assert!(
				compile(json!({"version":1,"expressions":expressions,"base_color":0})).is_err()
			);
		}
		assert!(
			compile(json!({"version":2,"expressions":[{"op":"base"}],"base_color":0})).is_err()
		);
		assert!(compile(json!({"version":1,"expressions":[{"op":"base"}]})).is_err());
	}
}
