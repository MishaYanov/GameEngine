use super::ColliderInteraction;
use crate::Bounds3;
use serde::{
	Deserialize, Deserializer, Serialize,
	de::{Error, SeqAccess, Visitor},
};
use std::fmt;

pub const MAX_COMPOUND_PARTS: usize = 16;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompoundData {
	#[serde(default)]
	pub offset: [f32; 3],
	#[serde(deserialize_with = "deserialize_parts")]
	pub parts: Vec<ColliderPart>,
	#[serde(default, skip_serializing_if = "ColliderInteraction::is_default")]
	pub interaction: ColliderInteraction,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ColliderPart {
	OrientedBox {
		half_extents: [f32; 3],
		#[serde(default)]
		offset: [f32; 3],
		/// Euler rotation in radians, using the same order as scene transforms.
		#[serde(default)]
		rotation: [f32; 3],
	},
	Sphere {
		radius: f32,
		#[serde(default)]
		offset: [f32; 3],
	},
}

impl CompoundData {
	/// Encloses the complete shape, including the shared offset and part rotations.
	pub fn local_bounds(&self) -> Result<Bounds3, String> {
		self.validate()?;
		crate::collision::compound_local_bounds(self)
	}

	pub(super) fn validate(&self) -> Result<(), String> {
		if self.parts.is_empty() || self.parts.len() > MAX_COMPOUND_PARTS {
			return Err(format!(
				"Compound collider needs 1 to {MAX_COMPOUND_PARTS} parts"
			));
		}
		if !self.offset.iter().all(|value| value.is_finite()) {
			return Err("Compound collider offset must be finite".into());
		}
		for (index, part) in self.parts.iter().enumerate() {
			let valid = match part {
				ColliderPart::OrientedBox {
					half_extents,
					offset,
					rotation,
				} => {
					half_extents
						.iter()
						.all(|value| value.is_finite() && *value > 0.0)
						&& offset.iter().chain(rotation).all(|value| value.is_finite())
				}
				ColliderPart::Sphere { radius, offset } => {
					radius.is_finite()
						&& *radius > 0.0 && offset.iter().all(|value| value.is_finite())
				}
			};
			if !valid {
				return Err(format!(
					"Compound collider part {} needs positive dimensions and finite values",
					index + 1
				));
			}
		}
		Ok(())
	}
}

fn deserialize_parts<'de, D: Deserializer<'de>>(
	deserializer: D,
) -> Result<Vec<ColliderPart>, D::Error> {
	struct PartsVisitor;

	impl<'de> Visitor<'de> for PartsVisitor {
		type Value = Vec<ColliderPart>;

		fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
			write!(formatter, "one to {MAX_COMPOUND_PARTS} collider parts")
		}

		fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<Self::Value, A::Error> {
			let mut parts =
				Vec::with_capacity(sequence.size_hint().unwrap_or(0).min(MAX_COMPOUND_PARTS));
			while let Some(part) = sequence.next_element()? {
				if parts.len() == MAX_COMPOUND_PARTS {
					return Err(A::Error::invalid_length(MAX_COMPOUND_PARTS + 1, &self));
				}
				parts.push(part);
			}
			if parts.is_empty() {
				return Err(A::Error::invalid_length(0, &self));
			}
			Ok(parts)
		}
	}

	deserializer.deserialize_seq(PartsVisitor)
}
