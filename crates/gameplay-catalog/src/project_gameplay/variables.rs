//! Declared state uses a separate namespace and checkpoint policy from legacy scores.
use super::progress::valid_id;
use engine_script_runtime::{GameReader, GameWriter};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type Values = BTreeMap<String, Value>;
pub(super) type Schema = BTreeMap<String, Declaration>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Declaration {
	kind: Kind,
	#[serde(default)]
	pub persistent: bool,
}

#[derive(PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
	Flag,
	Number,
	Text,
	Position,
	Items,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Value {
	Flag(bool),
	Number(f32),
	Text(String),
	Position([f32; 3]),
	Items(Vec<i32>),
}

impl Value {
	pub(super) fn read(reader: &mut GameReader) -> Result<Self, String> {
		Ok(match reader.byte()? {
			0 => Self::Flag(reader.boolean()?),
			1 => Self::Number(reader.float()?),
			2 => Self::Text(reader.text(256)?.to_owned()),
			3 => Self::Position(reader.vector()?),
			4 => {
				let n = reader.integer()?;
				if n > 64 {
					return Err("Items exceed 64 entries".into());
				}
				Self::Items(
					(0..n)
						.map(|_| reader.integer().map(|x| x as i32))
						.collect::<Result<_, _>>()?,
				)
			}
			_ => return Err("Unknown gameplay value type".into()),
		})
	}
	pub(super) fn write(&self, w: &mut GameWriter) {
		match self {
			Self::Flag(v) => {
				w.byte(0);
				w.byte((*v).into());
			}
			Self::Number(v) => {
				w.byte(1);
				w.float(*v);
			}
			Self::Text(v) => {
				w.byte(2);
				w.text(v);
			}
			Self::Position(v) => {
				w.byte(3);
				w.vector(*v);
			}
			Self::Items(v) => {
				w.byte(4);
				w.integer(v.len() as u32);
				for x in v {
					w.integer(*x as u32);
				}
			}
		}
	}
	fn kind(&self) -> Kind {
		match self {
			Self::Flag(_) => Kind::Flag,
			Self::Number(_) => Kind::Number,
			Self::Text(_) => Kind::Text,
			Self::Position(_) => Kind::Position,
			Self::Items(_) => Kind::Items,
		}
	}
	pub(super) fn bytes(&self) -> usize {
		192 + match self {
			Self::Text(s) => s.capacity(),
			Self::Items(v) => 4 * v.capacity(),
			_ => 0,
		}
	}
}

pub(super) fn validate(values: &Values) -> Result<(), String> {
	if values.len() > 32
		|| values.iter().any(|(id, v)| {
			!valid_id(id)
				|| match v {
					Value::Flag(_) => false,
					Value::Number(n) => !n.is_finite(),
					Value::Position(p) => !p.iter().all(|x| x.is_finite()),
					Value::Text(s) => s.len() > 256,
					Value::Items(v) => v.len() > 64,
				}
		}) {
		return Err("Invalid or oversized gameplay variable".into());
	}
	Ok(())
}
pub(super) fn persistent(schema: &Schema, key: &str, value: &Value) -> Result<bool, String> {
	schema
		.get(key)
		.filter(|d| d.kind == value.kind())
		.map(|d| d.persistent)
		.ok_or_else(|| format!("Undeclared variable or incompatible gameplay type: {key}"))
}
