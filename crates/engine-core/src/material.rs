//! Authored and live material parameters shared by editor and game hosts.

use crate::{EntityKey, scene_data::EntityData};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub mod definition;
pub mod effect;
pub mod shader_graph;
pub mod pbr;

/// Each omitted entity or channel inherits its authored surface. Committed
/// snapshots retain no texture, asset or GPU handles.
pub type MaterialSnapshot = BTreeMap<EntityKey, MaterialOverrides>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct MaterialOverrides {
	#[serde(skip_serializing_if = "Option::is_none")]
	pub saturation: Option<f32>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub texture_contribution: Option<f32>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub normal_strength: Option<f32>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub emission_intensity: Option<f32>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub dissolve: Option<f32>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub transparency: Option<f32>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub displacement: Option<f32>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub reflection: Option<f32>,
}

impl MaterialOverrides {
	/// Extract the standard scalar channels from a validated material definition.
	pub fn from_parameters(parameters: &definition::MaterialParameters) -> Self {
		let mut overrides = Self::default();
		for parameter in MaterialFloat::ALL {
			if let Some(definition::MaterialValue::Float(value)) = parameters.get(parameter.name())
			{
				overrides.set(parameter, *value);
			}
		}
		overrides
	}

	pub fn get(&self, parameter: MaterialFloat) -> Option<f32> {
		match parameter {
			MaterialFloat::Saturation => self.saturation,
			MaterialFloat::TextureContribution => self.texture_contribution,
			MaterialFloat::NormalStrength => self.normal_strength,
			MaterialFloat::EmissionIntensity => self.emission_intensity,
			MaterialFloat::Dissolve => self.dissolve,
			MaterialFloat::Transparency => self.transparency,
			MaterialFloat::Displacement => self.displacement,
			MaterialFloat::Reflection => self.reflection,
		}
	}

	pub(crate) fn set(&mut self, parameter: MaterialFloat, value: f32) {
		let slot = match parameter {
			MaterialFloat::Saturation => &mut self.saturation,
			MaterialFloat::TextureContribution => &mut self.texture_contribution,
			MaterialFloat::NormalStrength => &mut self.normal_strength,
			MaterialFloat::EmissionIntensity => &mut self.emission_intensity,
			MaterialFloat::Dissolve => &mut self.dissolve,
			MaterialFloat::Transparency => &mut self.transparency,
			MaterialFloat::Displacement => &mut self.displacement,
			MaterialFloat::Reflection => &mut self.reflection,
		};
		*slot = Some(value);
	}
}

/// Scalar parameters exposed by the standard surface to simulation actions.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialFloat {
	Saturation,
	TextureContribution,
	NormalStrength,
	EmissionIntensity,
	Dissolve,
	Transparency,
	/// Maximum vertical excursion in world units. Rendering only.
	Displacement,
	Reflection,
}

impl MaterialFloat {
	/// Keep authored and scripted transitions within the same fixed-step budget.
	pub const MAX_DURATION_TICKS: u32 = 1_000_000;

	pub const ALL: [Self; 8] = [
		Self::Saturation,
		Self::TextureContribution,
		Self::NormalStrength,
		Self::EmissionIntensity,
		Self::Dissolve,
		Self::Transparency,
		Self::Displacement,
		Self::Reflection,
	];

	pub const fn name(self) -> &'static str {
		match self {
			Self::Saturation => "saturation",
			Self::TextureContribution => "texture_contribution",
			Self::NormalStrength => "normal_strength",
			Self::EmissionIntensity => "emission_intensity",
			Self::Dissolve => "dissolve",
			Self::Transparency => "transparency",
			Self::Displacement => "displacement",
			Self::Reflection => "reflection",
		}
	}

	/// The neutral value used when no authored override exists.
	pub const fn default_value(self) -> f32 {
		match self {
			Self::Saturation
			| Self::TextureContribution
			| Self::NormalStrength
			| Self::EmissionIntensity => 1.0,
			Self::Dissolve | Self::Transparency | Self::Displacement | Self::Reflection => 0.0,
		}
	}

	pub fn validate(self, value: f32) -> Result<(), String> {
		let maximum = match self {
			Self::NormalStrength | Self::Displacement => 2.0,
			Self::EmissionIntensity => 16.0,
			Self::Saturation | Self::TextureContribution | Self::Dissolve | Self::Transparency | Self::Reflection => {
				1.0
			}
		};
		if !(0.0..=maximum).contains(&value) {
			return Err(format!(
				"Material {} must be finite and within 0..={maximum}",
				self.name()
			));
		}
		Ok(())
	}

	/// Zero ticks applies the value immediately.
	pub fn validate_transition(self, value: f32, duration_ticks: u32) -> Result<(), String> {
		self.validate(value)?;
		if duration_ticks > Self::MAX_DURATION_TICKS {
			return Err(format!(
				"Material transition must last at most {} ticks",
				Self::MAX_DURATION_TICKS
			));
		}
		Ok(())
	}

	/// Static meshes may receive values while hidden and reveal them later.
	pub fn validate_target(self, entity: &EntityData) -> Result<(), String> {
		if !is_static_mesh(entity) {
			return Err(format!(
				"Material {} requires a static mesh renderer",
				self.name()
			));
		}
		Ok(())
	}
}

pub(crate) fn is_static_mesh(entity: &EntityData) -> bool {
	entity.has_mesh_component()
		&& entity.animation.is_none()
		&& entity.animator.is_none()
		&& entity.terrain_tile.is_none()
		&& entity.water_surface.is_none()
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::scene_data::MaterialOverrideData;

	#[test]
	fn omitted_saturation_keeps_legacy_materials_neutral_and_unchanged() {
		let legacy = serde_json::json!({"base_color_factor": [1.0, 1.0, 1.0, 1.0]});
		let mut material: MaterialOverrideData = serde_json::from_value(legacy.clone()).unwrap();
		assert_eq!(material.effective_saturation(), 1.0);
		assert_eq!(serde_json::to_value(&material).unwrap(), legacy);
		material.saturation = Some(0.0);
		assert_eq!(material.effective_saturation(), 0.0);
		assert_eq!(serde_json::to_value(&material).unwrap()["saturation"], 0.0);
	}

	#[test]
	fn authored_and_runtime_saturation_share_the_same_bounds() {
		let parameter = MaterialFloat::Saturation;
		assert_eq!(serde_json::to_value(parameter).unwrap(), "saturation");
		assert!(serde_json::from_str::<MaterialFloat>(r#""unknown""#).is_err());
		for value in [0.0, 0.5, 1.0] {
			parameter.validate_transition(value, 0).unwrap();
			parameter
				.validate_transition(value, MaterialFloat::MAX_DURATION_TICKS)
				.unwrap();
		}
		assert!(
			parameter
				.validate_transition(1.0, MaterialFloat::MAX_DURATION_TICKS + 1)
				.is_err()
		);
		for value in [-0.01, 1.01, f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
			let material = MaterialOverrideData {
				base_color_factor: [1.0; 4],
				binding: None,
				saturation: Some(value),
				source_graph: None,
				pbr: None,
			};
			assert!(material.validate().is_err());
			assert!(parameter.validate_transition(value, 120).is_err());
		}
	}

	#[test]
	fn surface_scalars_are_limited_to_static_meshes_even_when_hidden() {
		use crate::{
			animation::{
				AnimationComponent, AnimationPlayback, AnimationSettings, AnimationSourceRef,
			},
			asset_catalog::AssetId,
			components::{ComponentId, NO_MESH_PATH},
		};

		let mut entity = EntityData::new(EntityKey::new("shape").unwrap(), "Shape", NO_MESH_PATH)
			.with_renderable(false);
		for parameter in MaterialFloat::ALL {
			assert!(parameter.validate_target(&entity).is_err());
		}
		entity.model_path = "shape.glb".into();
		for parameter in MaterialFloat::ALL {
			parameter.validate_target(&entity).unwrap();
		}
		entity.animation = Some(AnimationComponent {
			id: ComponentId::new("animation").unwrap(),
			enabled: true,
			settings: AnimationSettings {
				source: AnimationSourceRef {
					asset_id: AssetId::generate(),
					expected_sha256: "0".repeat(64),
					scene_index: 0,
					mesh_node: 0,
					skin_index: 0,
					character: None,
				},
				playback: AnimationPlayback::SingleClip {
					clip_index: 0,
					looping: true,
				},
				speed_numerator: 1,
				speed_denominator: 1,
				environment_time: false,
			},
		});
		for parameter in MaterialFloat::ALL {
			assert!(parameter.validate_target(&entity).is_err());
		}
		entity.material = Some(MaterialOverrideData {
			base_color_factor: [1.0; 4],
			binding: None,
			saturation: Some(1.0),
			source_graph: None,
			pbr: None,
		});
		assert!(
			entity
				.validate_components()
				.unwrap_err()
				.contains("saturation")
		);
	}
}
