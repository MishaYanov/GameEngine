//! Direct, opt-in upgrades of existing integer and typed checkpoint keys.
use super::{Settings, progress::valid_id, variables::Values};
use serde::{
	Deserialize, Deserializer,
	de::{Error, MapAccess, Visitor},
};
use std::{
	collections::{BTreeMap, HashSet},
	fmt,
	marker::PhantomData,
};

type Renames = BTreeMap<String, String>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Migration {
	from_version: u32,
	#[serde(default)]
	rename_values: Renames,
	#[serde(default)]
	rename_variables: Renames,
}

pub(super) fn validate(settings: &Settings) -> Result<(), String> {
	if settings.save_migrations.len() > 16 {
		return Err("Expected up to 16 gameplay save migrations".into());
	}
	let mut versions = HashSet::new();
	for migration in &settings.save_migrations {
		let from = migration.from_version;
		if from == 0 || from >= settings.save_version.unwrap_or_default() || !versions.insert(from)
		{
			return Err("Each save migration requires a unique, positive, earlier version".into());
		}
		let values = &migration.rename_values;
		let variables = &migration.rename_variables;
		if values.len() > 128 || variables.len() > 32 || values.is_empty() && variables.is_empty() {
			return Err("Expected at least one rename, up to 128 values and 32 variables".into());
		}
		let mut destinations = HashSet::new();
		for (old, new) in values.iter().chain(variables) {
			if !valid_id(old)
				|| !valid_id(new)
				|| values.contains_key(old) && variables.contains_key(old)
				|| values.contains_key(new)
				|| variables.contains_key(new)
				|| !destinations.insert(new)
				|| settings.runtime.contains(new)
			{
				return Err(format!(
					"Invalid or ambiguous save rename {old:?} to {new:?}"
				));
			}
		}
		if values
			.values()
			.any(|key| settings.variables.contains_key(key))
			|| variables
				.values()
				.any(|key| !settings.variables.get(key).is_some_and(|d| d.persistent))
		{
			return Err(
				"Save renames must target persistent keys in the original namespace".into(),
			);
		}
	}
	Ok(())
}

pub(super) fn upgrade(
	settings: &Settings,
	from: u32,
	values: &mut BTreeMap<String, i32>,
	variables: &mut Values,
) -> Result<(), String> {
	let migration = settings
		.save_migrations
		.iter()
		.find(|m| m.from_version == from)
		.ok_or("Incompatible gameplay save version")?;
	for (old, new) in migration
		.rename_values
		.iter()
		.chain(&migration.rename_variables)
	{
		if (values.contains_key(old) || variables.contains_key(old))
			&& (values.contains_key(new) || variables.contains_key(new))
		{
			return Err(format!(
				"Save migration would overwrite existing key {new:?}"
			));
		}
	}
	for (old, new) in &migration.rename_values {
		if variables.contains_key(old) {
			return Err(format!("Expected an integer save key {old:?}"));
		}
		if let Some(value) = values.remove(old) {
			values.insert(new.clone(), value);
		}
	}
	for (old, new) in &migration.rename_variables {
		if values.contains_key(old) {
			return Err(format!("Expected a typed save key {old:?}"));
		}
		if let Some(value) = variables.remove(old) {
			variables.insert(new.clone(), value);
		}
	}
	Ok(())
}

// Detect repeated keys before serde can silently keep just the last value.
struct UniqueMap<T>(PhantomData<T>);

impl<'de, T: Deserialize<'de>> Visitor<'de> for UniqueMap<T> {
	type Value = BTreeMap<String, T>;

	fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str("a map of distinct checkpoint keys")
	}

	fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
		let mut result = BTreeMap::new();
		while let Some((key, value)) = map.next_entry()? {
			if result.insert(key, value).is_some() {
				return Err(M::Error::custom("Duplicate gameplay save key"));
			}
		}
		Ok(result)
	}
}

pub(super) fn unique_map<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
	deserializer: D,
) -> Result<BTreeMap<String, T>, D::Error> {
	deserializer.deserialize_map(UniqueMap(PhantomData))
}
