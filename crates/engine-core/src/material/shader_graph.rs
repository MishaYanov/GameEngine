//! A typed surface graph lowers into the same acyclic register program as an
//! authored effect. Each call expands once. Nested calls are deliberately absent.
use super::{
	definition::MaterialParameters,
	effect::{
		CompiledEffect, Expression, MAX_EXPRESSIONS, MaterialEffect, validate_parameter_name,
	},
};
use crate::material_graph::{GraphPosition, MaterialGraph};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const MAX_SUBGRAPHS: usize = 4;
// The input of a subgraph aliases its caller's register.
const MAX_CANVAS_NODES: usize = MAX_EXPRESSIONS + 1;
const MAX_COORDINATE: f32 = 1_000_000.;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ShaderGraph {
	pub version: u8,
	pub nodes: Vec<Node>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub base_color: Option<String>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub emission: Option<String>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub subgraphs: Vec<Subgraph>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Subgraph {
	pub id: String,
	pub nodes: Vec<Node>,
	pub output: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Node {
	pub id: String,
	pub position: GraphPosition,
	#[serde(flatten)]
	pub operation: Operation,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
	Float {
		value: f32,
	},
	Color {
		value: [f32; 3],
	},
	Parameter {
		name: String,
	},
	Base {},
	U {},
	V {},
	Time {},
	WorldY {},
	NormalY {},
	Add {
		a: String,
		b: String,
	},
	Multiply {
		a: String,
		b: String,
	},
	Mix {
		a: String,
		b: String,
		weight: String,
	},
	Sine {
		input: String,
	},
	Clamp {
		input: String,
	},
	Invert {
		input: String,
	},
	Fract {
		input: String,
	},
	Input {},
	Call {
		name: String,
		input: String,
	},
}

impl ShaderGraph {
	/// Resolve node IDs from both outputs and specialize each reachable call once.
	/// Reject disconnected nodes and cycles before publishing a register program.
	pub fn compile(&self, parameters: &MaterialParameters) -> Result<CompiledEffect, String> {
		if self.version != 2 || self.subgraphs.len() > MAX_SUBGRAPHS {
			return Err(format!(
				"Expected shader graph version 2 with at most {MAX_SUBGRAPHS} subgraphs"
			));
		}
		if self.base_color.is_none() && self.emission.is_none() {
			return Err("Connect base_color or emission to a shader node".into());
		}
		let mut compiler = Compiler::default();
		for function in &self.subgraphs {
			validate_id(&function.id)?;
			if compiler.functions.insert(&function.id, function).is_some() {
				return Err(format!("Duplicate shader subgraph {:?}", function.id));
			}
		}
		let mut scope = Scope::new(&self.nodes, None)?;
		let base_color = self
			.base_color
			.as_deref()
			.map(|id| scope.visit(id, &mut compiler))
			.transpose()?;
		let emission = self
			.emission
			.as_deref()
			.map(|id| scope.visit(id, &mut compiler))
			.transpose()?;
		scope.require_connected()?;
		if compiler.called.len() != self.subgraphs.len() {
			return Err("Connect all shader subgraphs to an output".into());
		}
		let program = MaterialEffect {
			version: 1,
			expressions: compiler.code,
			base_color,
			emission,
		};
		program.compile_named(parameters, &compiler.origins)
	}

	/// Explicitly convert the existing mesh color editor's version 1 document.
	/// A failed conversion leaves the source and current draft intact.
	pub fn migrate(legacy: &MaterialGraph) -> Result<Self, String> {
		legacy
			.compile_base_color()
			.map_err(|error| error.to_string())?;
		// Only the legacy output disappears. Each unwired factor needs a new register.
		if legacy.nodes.len() > MAX_EXPRESSIONS + 1 {
			return Err(format!(
				"Migrated shader graph exceeds {MAX_EXPRESSIONS} expressions"
			));
		}
		let mut nodes = Vec::with_capacity(legacy.nodes.len());
		let mut base_color = None;
		// At most one collision and one synthetic node per legacy node.
		let mut factor_ids = (1..=2 * legacy.nodes.len())
			.map(|suffix| format!("legacy-factor-{suffix}"))
			.filter(|id| !legacy.nodes.iter().any(|node| &node.id == id));
		for source in &legacy.nodes {
			let wire = |port: &str| {
				legacy
					.connections
					.iter()
					.find(|connection| {
						connection.to.node == source.id && connection.to.port == port
					})
					.map(|connection| connection.from.node.clone())
			};
			let value = |key: &str| {
				source
					.values
					.get(key)
					.copied()
					.ok_or_else(|| format!("Missing {key} on legacy node {:?}", source.id))
			};
			let operation = match source.kind.as_str() {
				"shader.output" => {
					base_color = wire("color");
					continue;
				}
				"shader.color" => Operation::Color {
					value: [value("red")?, value("green")?, value("blue")?],
				},
				"value" => Operation::Float {
					value: value("value")?,
				},
				"shader.multiply" => {
					let b = if let Some(id) = wire("factor") {
						id
					} else {
						let id = factor_ids.next().ok_or("Missing legacy factor ID")?;
						nodes.push(Node {
							id: id.clone(),
							operation: Operation::Float {
								value: value("factor")?,
							},
							position: GraphPosition {
								x: offset_coordinate(source.position.x, -210.),
								y: offset_coordinate(source.position.y, 128.),
							},
						});
						id
					};
					Operation::Multiply {
						a: wire("value").ok_or("Missing color wire")?,
						b,
					}
				}
				_ => return Err(format!("Unsupported legacy shader node {:?}", source.id)),
			};
			if nodes.len() >= MAX_EXPRESSIONS {
				return Err(format!(
					"Migrated shader graph exceeds {MAX_EXPRESSIONS} expressions"
				));
			}
			nodes.push(Node {
				id: source.id.clone(),
				position: source.position.clone(),
				operation,
			});
		}
		let result = Self {
			version: 2,
			nodes,
			base_color,
			emission: None,
			subgraphs: vec![],
		};
		result.compile(&MaterialParameters::default())?;
		Ok(result)
	}
}

impl Operation {
	fn emit(&self, mut read: impl FnMut(&str) -> Result<u8, String>) -> Result<Expression, String> {
		Ok(match self {
			Self::Float { value } => Expression::Float { value: *value },
			Self::Color { value } => Expression::Color { value: *value },
			Self::Parameter { name } => Expression::Parameter { name: name.clone() },
			Self::Base {} => Expression::Base {},
			Self::U {} => Expression::U {},
			Self::V {} => Expression::V {},
			Self::Time {} => Expression::Time {},
			Self::WorldY {} => Expression::WorldY {},
			Self::NormalY {} => Expression::NormalY {},
			Self::Add { a, b } => Expression::Add {
				a: read(a)?,
				b: read(b)?,
			},
			Self::Multiply { a, b } => Expression::Multiply {
				a: read(a)?,
				b: read(b)?,
			},
			Self::Mix { a, b, weight } => Expression::Mix {
				a: read(a)?,
				b: read(b)?,
				weight: read(weight)?,
			},
			Self::Sine { input } => Expression::Sine {
				input: read(input)?,
			},
			Self::Clamp { input } => Expression::Clamp {
				input: read(input)?,
			},
			Self::Invert { input } => Expression::Invert {
				input: read(input)?,
			},
			Self::Fract { input } => Expression::Fract {
				input: read(input)?,
			},
			Self::Input {} | Self::Call { .. } => {
				return Err("Expected an ordinary expression".into());
			}
		})
	}
}

#[derive(Default)]
struct Compiler<'a> {
	functions: BTreeMap<&'a str, &'a Subgraph>,
	called: BTreeSet<&'a str>,
	code: Vec<Expression>,
	origins: Vec<&'a str>,
}

struct Scope<'a> {
	nodes: BTreeMap<&'a str, &'a Node>,
	// Absent means unvisited. None marks recursion on the current path.
	registers: BTreeMap<&'a str, Option<u8>>,
	argument: Option<u8>,
}

impl<'a> Scope<'a> {
	fn new(nodes: &'a [Node], argument: Option<u8>) -> Result<Self, String> {
		if !(1..=MAX_CANVAS_NODES).contains(&nodes.len()) {
			return Err(format!(
				"Use 1 to {MAX_CANVAS_NODES} shader nodes per canvas"
			));
		}
		let mut by_id = BTreeMap::new();
		let mut inputs = 0;
		for node in nodes {
			validate_id(&node.id)?;
			if by_id.insert(node.id.as_str(), node).is_some() {
				return Err(format!("Duplicate shader node {:?}", node.id));
			}
			if ![node.position.x, node.position.y]
				.iter()
				.all(|x| x.abs() <= MAX_COORDINATE)
			{
				return Err(format!("Invalid shader node position {:?}", node.id));
			}
			match &node.operation {
				Operation::Input {} => inputs += 1,
				Operation::Parameter { name } => validate_parameter_name(name)
					.map_err(|error| format!("Shader node {:?}: {error}", node.id))?,
				Operation::Call { name, .. } => validate_id(name)?,
				_ => {}
			}
		}
		if inputs != usize::from(argument.is_some()) {
			return Err("Only subgraphs have an input node and require exactly one".into());
		}
		Ok(Self {
			nodes: by_id,
			registers: BTreeMap::new(),
			argument,
		})
	}

	fn require_connected(&self) -> Result<(), String> {
		if let Some(id) = self
			.nodes
			.keys()
			.find(|id| !self.registers.contains_key(**id))
		{
			return Err(format!("Connect shader node {id:?} to an output"));
		}
		Ok(())
	}

	fn visit(&mut self, id: &str, compiler: &mut Compiler<'a>) -> Result<u8, String> {
		validate_id(id)?;
		if let Some(&slot) = self.registers.get(id) {
			return slot.ok_or_else(|| format!("Cycle at shader node {id:?}"));
		}
		let node = *self
			.nodes
			.get(id)
			.ok_or_else(|| format!("Unknown shader node {id:?}"))?;
		self.registers.insert(&node.id, None);
		let slot = match &node.operation {
			Operation::Input {} => self.argument.ok_or("Only a subgraph has an input")?,
			Operation::Call { name, input } => {
				if self.argument.is_some() {
					return Err("Nested shader subgraphs are unsupported".into());
				}
				let function = *compiler
					.functions
					.get(name.as_str())
					.ok_or_else(|| format!("Unknown subgraph {name:?}"))?;
				let argument = self.visit(input, compiler)?;
				compiler.called.insert(&function.id);
				let mut scope = Scope::new(&function.nodes, Some(argument))?;
				let slot = scope.visit(&function.output, compiler)?;
				scope.require_connected()?;
				slot
			}
			operation => {
				let instruction = operation.emit(|other| self.visit(other, compiler))?;
				let index = compiler.code.len();
				if index >= MAX_EXPRESSIONS {
					return Err(format!(
						"Expanded shader graph exceeds {MAX_EXPRESSIONS} expressions"
					));
				}
				compiler.origins.push(&node.id);
				compiler.code.push(instruction);
				index as u8
			}
		};
		self.registers.insert(&node.id, Some(slot));
		Ok(slot)
	}
}

fn validate_id(id: &str) -> Result<(), String> {
	if (1..=128).contains(&id.len())
		&& id
			.bytes()
			.all(|x| x.is_ascii_alphanumeric() || matches!(x, b'_' | b'-' | b'.'))
	{
		return Ok(());
	}
	Err("Shader IDs require 1 to 128 ASCII letters, digits, underscores, periods or hyphens".into())
}

// Place the generated node on the opposite side when a canvas edge is too near.
fn offset_coordinate(origin: f32, offset: f32) -> f32 {
	if (origin + offset).abs() <= MAX_COORDINATE {
		origin + offset
	} else {
		origin - offset
	}
}
