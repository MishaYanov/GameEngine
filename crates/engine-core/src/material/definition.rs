//! Reusable project materials and their per-mesh overrides. The catalog owns
//! asset identity and the caller resolves references before preparing a surface.

use super::{MaterialFloat, effect::CompiledEffect};
use crate::{asset_catalog::AssetId, input::valid_game_action_id};
use serde::{Deserialize, Deserializer, Serialize, de};
use std::{collections::BTreeMap, mem::discriminant};

pub const SUFFIX: &str = ".material.json";
pub const MAX_BYTES: usize = 64 * 1024;
pub const MAX_PARAMETERS: usize = 64;
pub const MAX_SATURATION_SPHERES: usize = 8;
pub const REFLECTION_PROBE: &str = "reflection_probe";
pub const PLANAR_REFLECTION: &str = "planar_reflection";
pub const SATURATION_MASK: &str = "saturation_mask";
pub const SATURATION_SPHERE: &str = "saturation_sphere";
const SATURATION: &str = MaterialFloat::Saturation.name();
const BASE_COLOR: &str = "base_color";

pub type MaterialParameters = BTreeMap<String, MaterialValue>;
/// Immutable definitions prepared once per catalog identity for a scene.
pub type MaterialLibrary = BTreeMap<AssetId, MaterialDefinition>;

/// Values declare both the exposed type and its default. Standard surface
/// parameters have reserved names, types and ranges.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialDefinition {
	pub schema_version: u32,
	#[serde(deserialize_with = "unique_parameters")]
	pub parameters: MaterialParameters,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub effect: Option<super::effect::MaterialEffect>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub shader_graph: Option<super::shader_graph::ShaderGraph>,
}

impl MaterialDefinition {
	pub fn from_json(source: impl AsRef<[u8]>) -> Result<Self, String> {
		let bytes = source.as_ref();
		if bytes.len() > MAX_BYTES {
			return Err("Material definition exceeds 64 KiB".into());
		}
		if bytes.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'{') {
			return Err("A material definition must be a JSON object".into());
		}
		let definition: Self = serde_json::from_slice(bytes)
			.map_err(|error| format!("Material definition: {error}"))?;
		definition.validate()?;
		Ok(definition)
	}

	pub fn to_json(&self) -> Result<String, String> {
		self.validate()?;
		let source = serde_json::to_string_pretty(self).map_err(|error| error.to_string())?;
		if source.len() > MAX_BYTES {
			return Err("Formatted material definition exceeds 64 KiB".into());
		}
		Ok(source)
	}

	pub fn validate(&self) -> Result<(), String> {
		if self.schema_version != 1 {
			return Err("Unsupported material definition schema version".into());
		}
		validate_parameters(&self.parameters)?;
		self.compile_effect(&self.parameters)?;
		Ok(())
	}

	pub fn compile_effect(
		&self,
		parameters: &MaterialParameters,
	) -> Result<Option<CompiledEffect>, String> {
		match (&self.effect, &self.shader_graph) {
			(None, None) => Ok(None),
			(Some(effect), None) => effect.compile(parameters).map(Some),
			(None, Some(graph)) => graph.compile(parameters).map(Some),
			(Some(_), Some(_)) => Err("Choose one material source, effect or shader_graph".into()),
		}
	}

	/// Apply only declared and type-compatible overrides. Neither the definition
	/// nor the binding is mutated. Unexposed built-ins retain their neutral values.
	pub fn resolve(&self, binding: &MaterialBinding) -> Result<MaterialParameters, String> {
		self.resolve_surface(binding).map(|(parameters, _)| parameters)
	}

	/// Resolve and compile once during scene preparation. Render frames reuse the result.
	pub fn resolve_surface(
		&self,
		binding: &MaterialBinding,
	) -> Result<(MaterialParameters, Option<CompiledEffect>), String> {
		self.validate_binding(binding)?;
		validate_parameters(&self.parameters)?;
		let mut program = self.compile_effect(&self.parameters)?;
		let mut result = self.parameters.clone();
		for (id, value) in &binding.overrides {
			if let Some(target) = result.get_mut(id) {
				target.clone_from(value);
			}
		}
		if program.is_some() && !binding.overrides.is_empty() {
			program = self.compile_effect(&result)?;
		}
		for (id, value) in neutral_surface() {
			if !result.contains_key(id) {
				result.insert(id.into(), value);
			}
		}
		Ok((result, program))
	}

	/// The session checks immutable definitions on installation. Recheck only
	/// the binding here so a scalar write never compiles a material graph.
	pub(crate) fn resolve_float(
		&self,
		binding: &MaterialBinding,
		parameter: MaterialFloat,
		local_saturation: Option<f32>,
	) -> Result<f32, String> {
		self.validate_binding(binding)?;
		if parameter == MaterialFloat::Saturation
			&& let Some(local) = local_saturation
		{
			return Ok(local);
		}
		let id = parameter.name();
		let value = binding.overrides.get(id).or_else(|| self.parameters.get(id));
		Ok(match value {
			Some(MaterialValue::Float(value)) => *value,
			_ => parameter.default_value(),
		})
	}

	fn validate_binding(&self, binding: &MaterialBinding) -> Result<(), String> {
		if self.schema_version != 1 {
			return Err("Unsupported material definition schema version".into());
		}
		binding.validate()?;
		for (id, value) in &binding.overrides {
			let target = self
				.parameters
				.get(id)
				.ok_or_else(|| format!("Material parameter {id:?} is not declared"))?;
			if discriminant(target) != discriminant(value) {
				return Err(format!("Material override {id:?} has the wrong type"));
			}
		}
		Ok(())
	}

	pub fn texture_dependencies(&self) -> Vec<AssetId> {
		texture_dependencies(&self.parameters)
	}
}

impl Default for MaterialDefinition {
	fn default() -> Self {
		Self {
			schema_version: 1,
			effect: None,
			shader_graph: None,
			parameters: neutral_surface()
				.into_iter()
				.map(|(id, value)| (id.into(), value))
				.collect(),
		}
	}
}

/// A reference plus sparse local overrides. Omission inherits the definition.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialBinding {
	pub asset_id: AssetId,
	#[serde(
		default,
		skip_serializing_if = "BTreeMap::is_empty",
		deserialize_with = "unique_parameters"
	)]
	pub overrides: MaterialParameters,
}

impl MaterialBinding {
	/// Checks intrinsic constraints. Resolve against the catalog definition to
	/// check that every override is declared with the correct type.
	pub fn validate(&self) -> Result<(), String> {
		validate_parameters(&self.overrides)
	}

	pub fn texture_dependencies(&self) -> Vec<AssetId> {
		texture_dependencies(&self.overrides)
	}

	/// Charge owned IDs and map storage to the editor's retained history budget.
	pub(crate) fn retained_bytes(&self) -> usize {
		let mut bytes = self.asset_id.as_str().len();
		for (key, value) in &self.overrides {
			// Use the same per-entry BTreeMap allowance as the Material Graph.
			bytes = bytes.saturating_add(128).saturating_add(key.capacity());
			if let MaterialValue::Texture(texture) = value {
				bytes = bytes.saturating_add(texture.as_str().len());
			}
		}
		bytes
	}
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
	tag = "type",
	content = "value",
	rename_all = "snake_case",
	deny_unknown_fields
)]
pub enum MaterialValue {
	Float(f32),
	Integer(i32),
	Boolean(bool),
	Color([f32; 4]),
	Vector2([f32; 2]),
	Vector3([f32; 3]),
	Vector4([f32; 4]),
	Texture(AssetId),
}

impl MaterialValue {
	fn validate(&self, id: &str) -> Result<(), String> {
		if !valid_game_action_id(id) {
			return Err(format!("Invalid material parameter ID {id:?}"));
		}
		if let Some(parameter) = MaterialFloat::ALL
			.into_iter()
			.find(|float| float.name() == id)
		{
			return match self {
				Self::Float(value) => parameter.validate(*value),
				_ => Err(format!("Material {id} must be a float")),
			};
		}
		match (id, self) {
			(PLANAR_REFLECTION, Self::Float(value)) if (0.0..=1.0).contains(value) => return Ok(()),
			(PLANAR_REFLECTION, _) => return Err("planar_reflection requires a float within 0..=1".into()),
			(REFLECTION_PROBE, Self::Vector4([x, y, z, weight]))
				if [x, y, z].into_iter().all(|e| *e > 0.0 && *e <= 100_000.0)
					&& (0.0..=1.0).contains(weight) => return Ok(()),
			(REFLECTION_PROBE, _) => return Err(
				"reflection_probe requires three positive world half-extents up to 100000 and weight in 0..=1".into(),
			),
			(SATURATION_MASK, Self::Float(value)) if (0.0..=1.0).contains(value) => return Ok(()),
			(SATURATION_MASK, _) => return Err("saturation_mask requires a float within 0..=1".into()),
			(SATURATION_SPHERE, Self::Vector3([radius, feather, weight]))
				if *radius > 0.0 && *radius <= 100_000.0 && (0.0..=*radius).contains(feather)
					&& (0.0..=1.0).contains(weight) => return Ok(()),
			(SATURATION_SPHERE, _) => return Err(
				"saturation_sphere requires [radius in (0, 100000], inward feather within radius, weight in 0..=1]".into(),
			),
			(BASE_COLOR, Self::Color(_)) => {}
			(BASE_COLOR, _) => return Err("Material base_color must be a color".into()),
			_ => {}
		}
		let components: &[f32] = match self {
			Self::Integer(_) | Self::Boolean(_) | Self::Texture(_) => return Ok(()),
			Self::Color(color) => {
				if color.iter().all(|channel| (0.0..=1.0).contains(channel)) {
					return Ok(());
				}
				return Err(format!(
					"Material color {id:?} requires channels within 0..=1"
				));
			}
			Self::Float(value) => std::slice::from_ref(value),
			Self::Vector2(vector) => vector,
			Self::Vector3(vector) => vector,
			Self::Vector4(vector) => vector,
		};
		if !components.iter().all(|component| component.is_finite()) {
			return Err(format!("Material parameter {id:?} must be finite"));
		}
		Ok(())
	}
}

/// Combine validated resolved values with local mesh settings without changing
/// the authored graph color. A live Play override may then replace saturation.
pub fn apply_surface(
	parameters: &MaterialParameters,
	mut tint: [f32; 4],
	local_saturation: Option<f32>,
) -> ([f32; 4], f32) {
	if let Some(MaterialValue::Color(color)) = parameters.get(BASE_COLOR) {
		for (channel, factor) in tint.iter_mut().zip(color) {
			*channel *= factor;
		}
	}
	let saturation =
		local_saturation.unwrap_or_else(|| surface_saturation(parameters.get(SATURATION)));
	(tint, saturation)
}

fn surface_saturation(value: Option<&MaterialValue>) -> f32 {
	match value {
		Some(MaterialValue::Float(value)) => *value,
		_ => MaterialFloat::Saturation.default_value(),
	}
}

fn neutral_surface() -> [(&'static str, MaterialValue); 2] {
	[
		(BASE_COLOR, MaterialValue::Color([1.0; 4])),
		(
			SATURATION,
			MaterialValue::Float(MaterialFloat::Saturation.default_value()),
		),
	]
}

fn validate_parameters(parameters: &MaterialParameters) -> Result<(), String> {
	if parameters.len() > MAX_PARAMETERS {
		return Err(format!(
			"Material supports at most {MAX_PARAMETERS} parameters"
		));
	}
	for (id, value) in parameters {
		value.validate(id)?;
	}
	Ok(())
}

fn texture_dependencies(parameters: &MaterialParameters) -> Vec<AssetId> {
	let mut ids: Vec<_> = parameters
		.values()
		.filter_map(|value| match value {
			MaterialValue::Texture(id) => Some(id.clone()),
			_ => None,
		})
		.collect();
	ids.sort_unstable();
	ids.dedup();
	ids
}

// A duplicate must not silently replace a parameter type or asset dependency.
fn unique_parameters<'de, D: Deserializer<'de>>(
	deserializer: D,
) -> Result<MaterialParameters, D::Error> {
	struct UniqueParameters;
	impl<'de> de::Visitor<'de> for UniqueParameters {
		type Value = MaterialParameters;

		fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
			formatter.write_str("a bounded map of unique material parameter IDs")
		}

		fn visit_map<M: de::MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
			let mut parameters = MaterialParameters::new();
			while let Some(id) = map.next_key::<String>()? {
				if parameters.len() == MAX_PARAMETERS {
					return Err(de::Error::custom("Material parameter count exceeded"));
				}
				if parameters.contains_key(&id) {
					return Err(de::Error::custom(format!(
						"Duplicate material parameter {id:?}"
					)));
				}
				parameters.insert(id, map.next_value()?);
			}
			Ok(parameters)
		}
	}
	deserializer.deserialize_map(UniqueParameters)
}

#[cfg(test)]
mod tests {
	use super::*;

	fn binding() -> MaterialBinding {
		MaterialBinding {
			asset_id: AssetId::generate(),
			overrides: BTreeMap::new(),
		}
	}

	#[test]
	fn reflection_owners_require_bounded_weights_and_nonempty_volumes() {
		let mut material = MaterialDefinition::default();
		for (name, value) in [
			(REFLECTION_PROBE, MaterialValue::Vector4([4., 2., 6., 0.5])),
			(PLANAR_REFLECTION, MaterialValue::Float(0.75)),
		] {
			material.parameters.insert(name.into(), value);
		}
		let saved = material.to_json().unwrap();
		assert_eq!(MaterialDefinition::from_json(saved).unwrap(), material);
		for (name, value) in [
			(REFLECTION_PROBE, MaterialValue::Vector4([0., 2., 6., 0.5])),
			(REFLECTION_PROBE, MaterialValue::Vector4([4., 2., 6., 1.1])),
			(REFLECTION_PROBE, MaterialValue::Float(1.)),
			(PLANAR_REFLECTION, MaterialValue::Float(f32::NAN)),
			(PLANAR_REFLECTION, MaterialValue::Float(-0.5)),
		] {
			let mut invalid = material.clone();
			invalid.parameters.insert(name.into(), value);
			assert!(invalid.validate().unwrap_err().contains(name));
		}
	}

	#[test]
	fn standard_scalar_names_bounds_and_inheritance_match_their_actions() {
		use crate::material::MaterialOverrides;
		for (parameter, neutral, maximum) in [
			(MaterialFloat::Saturation, 1., 1.),
			(MaterialFloat::TextureContribution, 1., 1.),
			(MaterialFloat::NormalStrength, 1., 2.),
			(MaterialFloat::EmissionIntensity, 1., 16.),
			(MaterialFloat::Dissolve, 0., 1.),
			(MaterialFloat::Transparency, 0., 1.),
			(MaterialFloat::Displacement, 0., 2.),
			(MaterialFloat::Reflection, 0., 1.),
		] {
			let id = parameter.name();
			assert_eq!(serde_json::to_value(parameter).unwrap(), id);
			let mut definition = MaterialDefinition::default();
			let mut instance = binding();
			assert_eq!(
				definition.resolve_float(&instance, parameter, None),
				Ok(neutral)
			);
			definition
				.parameters
				.insert(id.into(), MaterialValue::Float(maximum));
			assert_eq!(
				definition.resolve_float(&instance, parameter, None),
				Ok(maximum)
			);
			instance
				.overrides
				.insert(id.into(), MaterialValue::Float(0.0));
			let resolved = definition.resolve(&instance).unwrap();
			assert_eq!(
				MaterialOverrides::from_parameters(&resolved).get(parameter),
				Some(0.)
			);
			assert_eq!(definition.resolve_float(&instance, parameter, None), Ok(0.));
			for invalid in [
				MaterialValue::Boolean(false),
				MaterialValue::Float(f32::NAN),
				MaterialValue::Float(-0.1),
				MaterialValue::Float(maximum + 0.1),
			] {
				definition.parameters.insert(id.into(), invalid.clone());
				assert!(definition.validate().is_err());
				instance.overrides.insert(id.into(), invalid);
				assert!(instance.validate().is_err());
			}
		}
	}

	#[test]
	fn scalar_lookup_matches_full_resolution_even_when_other_overrides_are_invalid() {
		let mut definition = MaterialDefinition::default();
		let mut binding = binding();
		let check = |definition: &MaterialDefinition, binding: &MaterialBinding| {
			for local in [None, Some(0.7)] {
				assert_eq!(
					definition.resolve_float(binding, MaterialFloat::Saturation, local),
					definition
						.resolve(binding)
						.map(|values| apply_surface(&values, [1.0; 4], local).1),
				);
			}
		};
		definition.parameters.clear();
		check(&definition, &binding);
		definition
			.parameters
			.insert(SATURATION.into(), MaterialValue::Float(0.6));
		check(&definition, &binding);
		binding
			.overrides
			.insert(SATURATION.into(), MaterialValue::Float(0.4));
		check(&definition, &binding);
		binding
			.overrides
			.insert("other".into(), MaterialValue::Integer(1));
		check(&definition, &binding);
		definition
			.parameters
			.insert("other".into(), MaterialValue::Boolean(true));
		check(&definition, &binding);
		definition.schema_version = 2;
		check(&definition, &binding);
	}

	#[test]
	fn resolved_values_keep_shared_defaults_and_local_tint_independent() {
		let mut definition = MaterialDefinition::default();
		definition.parameters.insert(
			BASE_COLOR.into(),
			MaterialValue::Color([0.5, 1.0, 0.25, 1.0]),
		);
		definition
			.parameters
			.insert(SATURATION.into(), MaterialValue::Float(0.25));
		let first = binding();
		let mut second = first.clone();
		second
			.overrides
			.insert(SATURATION.into(), MaterialValue::Float(0.0));
		let resolved = definition.resolve(&second).unwrap();
		let tint = [0.5, 0.5, 1.0, 0.75];
		assert_eq!(
			apply_surface(&resolved, tint, None),
			([0.25, 0.5, 0.25, 0.75], 0.0)
		);
		assert_eq!(apply_surface(&resolved, tint, Some(1.0)).1, 1.0);
		assert_eq!(
			apply_surface(&definition.resolve(&first).unwrap(), tint, None).1,
			0.25
		);
		assert_eq!(definition.resolve(&first).unwrap(), definition.parameters);
		definition.parameters.clear();
		assert_eq!(
			apply_surface(&definition.resolve(&first).unwrap(), tint, None),
			(tint, 1.0)
		);
		assert!(definition.resolve(&second).is_err());
	}

	#[test]
	fn every_type_roundtrips_and_texture_dependencies_are_stable() {
		let mut textures = [AssetId::generate(), AssetId::generate()];
		textures.sort_unstable();
		let mut definition = MaterialDefinition::default();
		for (id, value) in [
			("frame", MaterialValue::Integer(-3)),
			("enabled", MaterialValue::Boolean(true)),
			("uv", MaterialValue::Vector2([-1.0, 1.0])),
			("axis", MaterialValue::Vector3([0.0, 1.0, 0.0])),
			("bounds", MaterialValue::Vector4([-2.0, -1.0, 1.0, 2.0])),
			("a", MaterialValue::Texture(textures[1].clone())),
			("b", MaterialValue::Texture(textures[0].clone())),
			("c", MaterialValue::Texture(textures[1].clone())),
		] {
			definition.parameters.insert(id.into(), value);
		}
		let serialized = definition.to_json().unwrap();
		let parsed = MaterialDefinition::from_json(serialized.as_bytes()).unwrap();
		assert_eq!(parsed, definition);
		assert_eq!(parsed.to_json().unwrap(), serialized);
		assert_eq!(parsed.texture_dependencies(), textures);
		let mut instance = binding();
		let replacement = AssetId::generate();
		instance
			.overrides
			.insert("a".into(), MaterialValue::Texture(replacement.clone()));
		assert_eq!(instance.texture_dependencies(), [replacement.clone()]);
		assert_eq!(
			parsed.resolve(&instance).unwrap()["a"],
			MaterialValue::Texture(replacement)
		);
		assert_eq!(
			serde_json::from_str::<MaterialBinding>(&serde_json::to_string(&instance).unwrap())
				.unwrap(),
			instance
		);
		instance
			.overrides
			.insert("frame".into(), MaterialValue::Float(2.0));
		assert!(parsed.resolve(&instance).is_err());
	}

	#[test]
	fn malformed_values_fail_for_both_definitions_and_bindings() {
		for (id, value) in [
			("BadName", MaterialValue::Float(0.0)),
			("", MaterialValue::Float(0.0)),
			(SATURATION, MaterialValue::Float(1.01)),
			(SATURATION, MaterialValue::Integer(1)),
			(BASE_COLOR, MaterialValue::Vector4([1.0; 4])),
			(BASE_COLOR, MaterialValue::Color([1.0, -0.1, 0.0, 0.5])),
			("amount", MaterialValue::Float(f32::NAN)),
			("axis", MaterialValue::Vector3([1.0, f32::INFINITY, 2.0])),
		] {
			let mut definition = MaterialDefinition::default();
			definition.parameters.insert(id.into(), value.clone());
			assert!(definition.to_json().is_err());
			let mut instance = binding();
			instance.overrides.insert(id.into(), value);
			assert!(instance.validate().is_err());
		}
	}

	#[test]
	fn serialized_assets_are_versioned_strict_and_bounded() {
		for source in [
			"[1,{}]",
			r#"{"schema_version":2,"parameters":{}}"#,
			r#"{"schema_version":1,"parameters":{},"extra":1}"#,
			r#"{"schema_version":1,"parameters":{"a":{"type":"float","value":1,"extra":1}}}"#,
			r#"{"schema_version":1,"parameters":{"a":{"type":"vector2","value":[0]}}}"#,
			r#"{"schema_version":1,"parameters":{"a":{"type":"texture","value":"a.png"}}}"#,
			r#"{"schema_version":1,"parameters":{"a":{"type":"float","value":1},"a":{"type":"integer","value":1}}}"#,
		] {
			assert!(MaterialDefinition::from_json(source).is_err(), "{source}");
		}
		let mut definition = MaterialDefinition {
			schema_version: 1,
			effect: None,
			shader_graph: None,
			parameters: (0..MAX_PARAMETERS)
				.map(|i| (format!("p{i}"), MaterialValue::Integer(0)))
				.collect(),
		};
		let mut bytes = definition.to_json().unwrap().into_bytes();
		bytes.resize(MAX_BYTES, b' ');
		assert_eq!(MaterialDefinition::from_json(&bytes).unwrap(), definition);
		bytes.push(b' ');
		assert!(MaterialDefinition::from_json(&bytes).is_err());
		definition
			.parameters
			.insert("overflow".into(), MaterialValue::Integer(0));
		assert!(definition.validate().is_err());
		assert!(MaterialDefinition::from_json(serde_json::to_vec(&definition).unwrap()).is_err());
	}

	#[test]
	fn object_and_region_masks_validate_before_publication() {
		for values in [[1.0, 0.0, 1.0], [3.0, 3.0, 0.5]] {
			MaterialValue::Vector3(values).validate(SATURATION_SPHERE).unwrap();
		}
		for values in [
			[0.0, 0.0, 1.0], [1.0, 2.0, 1.0], [1.0, -1.0, 0.0],
			[f32::INFINITY, 0.0, 1.0], [4.0, 2.0, 1.1],
		] {
			assert!(MaterialValue::Vector3(values).validate(SATURATION_SPHERE).is_err());
		}
		assert!(MaterialValue::Float(0.0).validate(SATURATION_MASK).is_ok());
		assert!(MaterialValue::Float(f32::NAN).validate(SATURATION_MASK).is_err());
		assert!(MaterialValue::Integer(1).validate(SATURATION_MASK).is_err());
	}
}
