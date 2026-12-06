//! Semantic project review for authored scenes and prefabs.

use engine_core::{
	editor::PrefabData,
	scene_data::{MAX_SCENE_BYTES, SceneData},
};
use serde_json::{Map, Value, json};
use std::{
	collections::{BTreeMap, BTreeSet},
	fs::File,
	io::Read,
	path::Path,
};

#[derive(Clone, Copy)]
pub enum DocumentKind {
	Scene,
	Prefab,
}

mod merge;
pub use merge::merge;

/// Compare validated documents and return a deterministic summary keyed by entity ID.
/// Returns no object payloads. A changed property is identified by its JSON path.
pub fn compare(kind: DocumentKind, old: &Path, new: &Path) -> Result<Value, String> {
	let first = read(kind, old)?;
	let second = read(kind, new)?;
	let before = index_entities(&first);
	let after = index_entities(&second);
	let mut changes = Vec::new();
	for key in before
		.keys()
		.chain(after.keys())
		.copied()
		.collect::<BTreeSet<_>>()
	{
		match (before.get(key), after.get(key)) {
			(None, Some(_)) => changes.push(json!({"entity": key, "change": "added"})),
			(Some(_), None) => changes.push(json!({"entity": key, "change": "removed"})),
			(Some(old), Some(new)) if old != new => {
				let mut fields = Vec::new();
				changed_paths("", Some(old), Some(new), &mut fields);
				changes.push(json!({"entity": key, "change": "modified", "fields": fields}));
			}
			_ => {}
		}
	}
	let before_order = entity_order(&first);
	let after_order = entity_order(&second);
	let reordered = before_order
		.into_iter()
		.filter(|key| after.contains_key(key))
		.ne(after_order
			.into_iter()
			.filter(|key| before.contains_key(key)));
	let mut properties = Vec::new();
	for key in map_keys([&first, &second])
		.into_iter()
		.filter(|key| *key != "entities")
	{
		changed_paths(
			&pointer_segment("", key),
			first.get(key),
			second.get(key),
			&mut properties,
		);
	}
	Ok(json!({
		"changed": !changes.is_empty() || reordered || !properties.is_empty(),
		"entity_order_changed": reordered,
		"entities": changes,
		"document_fields": properties,
	}))
}

/// Report overlapping edits without changing any file. Arrays within an entity
/// are compared as one field. Independent edits may still need link validation.
pub fn conflicts(
	kind: DocumentKind,
	base: &Path,
	left: &Path,
	right: &Path,
) -> Result<Value, String> {
	let base = read(kind, base)?;
	let left = read(kind, left)?;
	let right = read(kind, right)?;
	let before = index_entities(&base);
	let first = index_entities(&left);
	let second = index_entities(&right);
	let entities: BTreeSet<_> = before
		.keys()
		.chain(first.keys())
		.chain(second.keys())
		.copied()
		.collect();
	let mut entity_conflicts = Vec::new();
	for key in entities {
		let mut fields = Vec::new();
		conflict_paths(
			"",
			before.get(key).copied(),
			first.get(key).copied(),
			second.get(key).copied(),
			&mut fields,
		);
		if !fields.is_empty() {
			entity_conflicts.push(json!({"entity": key, "fields": fields}));
		}
	}
	let order_conflict = merge::merged_entity_order(&base, &left, &right).is_err();
	let mut properties = Vec::new();
	for key in map_keys([&base, &left, &right])
		.into_iter()
		.filter(|key| *key != "entities")
	{
		conflict_paths(
			&pointer_segment("", key),
			base.get(key),
			left.get(key),
			right.get(key),
			&mut properties,
		);
	}
	Ok(json!({
		"conflicted": !entity_conflicts.is_empty() || order_conflict || !properties.is_empty(),
		"entity_order_conflict": order_conflict,
		"entities": entity_conflicts,
		"document_fields": properties,
	}))
}

fn read(kind: DocumentKind, path: &Path) -> Result<Map<String, Value>, String> {
	let canonical = (|| {
		let maximum = match kind {
			DocumentKind::Scene => MAX_SCENE_BYTES,
			DocumentKind::Prefab => PrefabData::MAX_JSON_BYTES,
		};
		let metadata = std::fs::metadata(path).map_err(|error| error.to_string())?;
		if !metadata.is_file() || metadata.len() > maximum as u64 {
			return Err("Expected a regular JSON file within the authored size limit".into());
		}
		let mut source = String::new();
		File::open(path)
			.and_then(|file| file.take(maximum as u64 + 1).read_to_string(&mut source))
			.map_err(|error| error.to_string())?;
		canonical(kind, &source)
	})()
	.map_err(|error| format!("{}: {error}", path.display()))?;
	serde_json::from_str(&canonical).map_err(|error| error.to_string())
}

fn canonical(kind: DocumentKind, source: &str) -> Result<String, String> {
	match kind {
		DocumentKind::Scene => SceneData::from_json(source)?.to_json(),
		DocumentKind::Prefab => PrefabData::from_json(source)?.to_json(),
	}
}

fn entities(document: &Map<String, Value>) -> impl Iterator<Item = (&str, &Value)> {
	document
		.get("entities")
		.and_then(Value::as_array)
		.into_iter()
		.flatten()
		.filter_map(|entity| Some((entity.get("key")?.as_str()?, entity)))
}

fn index_entities(document: &Map<String, Value>) -> BTreeMap<&str, &Value> {
	entities(document).collect()
}

fn entity_order(document: &Map<String, Value>) -> Vec<&str> {
	entities(document).map(|(key, _)| key).collect()
}

fn map_keys<'a>(maps: impl IntoIterator<Item = &'a Map<String, Value>>) -> BTreeSet<&'a str> {
	maps.into_iter()
		.flat_map(Map::keys)
		.map(String::as_str)
		.collect()
}

fn pointer_segment(prefix: &str, name: &str) -> String {
	format!("{prefix}/{}", name.replace('~', "~0").replace('/', "~1"))
}

fn changed_paths(path: &str, old: Option<&Value>, new: Option<&Value>, changes: &mut Vec<String>) {
	if old == new {
		return;
	}
	match (old, new) {
		(Some(Value::Object(before)), Some(Value::Object(after))) => {
			for key in map_keys([before, after]) {
				changed_paths(
					&pointer_segment(path, key),
					before.get(key),
					after.get(key),
					changes,
				);
			}
		}
		_ => changes.push(path.to_owned()),
	}
}

fn conflict_paths(
	path: &str,
	base: Option<&Value>,
	left: Option<&Value>,
	right: Option<&Value>,
	conflicts: &mut Vec<String>,
) {
	if left == right || left == base || right == base {
		return;
	}
	match (base, left, right) {
		(Some(Value::Object(before)), Some(Value::Object(first)), Some(Value::Object(second))) => {
			for key in map_keys([before, first, second]) {
				conflict_paths(
					&pointer_segment(path, key),
					before.get(key),
					first.get(key),
					second.get(key),
					conflicts,
				);
			}
		}
		_ => conflicts.push(path.to_owned()),
	}
}
