//! A conservative three-way merge of canonical authored documents.

use super::{
	DocumentKind, canonical, entity_order, index_entities, map_keys, pointer_segment, read,
};
use serde_json::{Map, Value};
use std::{
	collections::{BTreeMap, BTreeSet, HashMap, HashSet},
	path::Path,
};

/// Merge three versions by stable entity identity and validate the resulting document.
/// Arrays within an entity are atomic. Source files are only read.
pub fn merge(kind: DocumentKind, base: &Path, left: &Path, right: &Path) -> Result<String, String> {
	let base = read(kind, base)?;
	let left = read(kind, left)?;
	let right = read(kind, right)?;
	let mut fields = Map::new();
	for key in map_keys([&base, &left, &right]) {
		if key == "entities" {
			continue;
		}
		if let Some(value) = merge_value(
			&pointer_segment("", key),
			base.get(key),
			left.get(key),
			right.get(key),
		)? {
			fields.insert(key.to_owned(), value);
		}
	}
	fields.insert(
		"entities".into(),
		Value::Array(merge_entities(&base, &left, &right)?),
	);
	let merged = serde_json::to_string(&fields).map_err(|error| error.to_string())?;
	canonical(kind, &merged).map_err(|error| format!("Merged document failed validation: {error}"))
}

fn merge_entities(
	base: &Map<String, Value>,
	left: &Map<String, Value>,
	right: &Map<String, Value>,
) -> Result<Vec<Value>, String> {
	let original = index_entities(base);
	let first = index_entities(left);
	let second = index_entities(right);
	let keys: BTreeSet<_> = original
		.keys()
		.chain(first.keys())
		.chain(second.keys())
		.copied()
		.collect();
	let mut merged = BTreeMap::new();
	for key in keys {
		let path = pointer_segment("/entities", key);
		if let Some(value) = merge_value(
			&path,
			original.get(key).copied(),
			first.get(key).copied(),
			second.get(key).copied(),
		)? {
			merged.insert(key, value);
		}
	}
	let order = merged_entity_order(base, left, right)?;
	let entities = order
		.into_iter()
		.filter_map(|key| merged.remove(key))
		.collect();
	debug_assert!(merged.is_empty());
	Ok(entities)
}

pub(super) fn merged_entity_order<'a>(
	base: &'a Map<String, Value>,
	left: &'a Map<String, Value>,
	right: &'a Map<String, Value>,
) -> Result<Vec<&'a str>, String> {
	let [base, left, right] = [base, left, right].map(entity_order);
	let base_keys: HashSet<_> = base.iter().copied().collect();
	let left_keys: HashSet<_> = left.iter().copied().collect();
	let right_keys: HashSet<_> = right.iter().copied().collect();
	let surviving_original =
		|key: &&str| base_keys.contains(key) && left_keys.contains(key) && right_keys.contains(key);
	let base_order: Vec<_> = base.iter().copied().filter(surviving_original).collect();
	let left_order: Vec<_> = left.iter().copied().filter(surviving_original).collect();
	let right_order: Vec<_> = right.iter().copied().filter(surviving_original).collect();
	let order = if left_order == right_order || right_order == base_order {
		left_order
	} else if left_order == base_order {
		right_order
	} else {
		return Err("Both branches changed the order of the same entities. Resolve their order before merging.".into());
	};
	let positions = order
		.iter()
		.enumerate()
		.map(|(index, &key)| (key, index + 1))
		.collect::<HashMap<_, _>>();
	let mut inserted = HashMap::new();
	let mut groups = vec![Vec::new(); order.len() + 1];
	let shared_insertion = |key: &&str| {
		!base_keys.contains(key) && left_keys.contains(key) && right_keys.contains(key)
	};
	let left_shared_insertions = left.iter().copied().filter(shared_insertion);
	let right_shared_insertions = right.iter().copied().filter(shared_insertion);
	if left_shared_insertions.ne(right_shared_insertions) {
		return Err("Both branches inserted the same entities in different orders".into());
	}
	for branch in [left, right] {
		let mut gap = 0;
		for key in branch {
			if let Some(position) = positions.get(key) {
				gap = *position;
			} else if !base_keys.contains(key) {
				if let Some(previous) = inserted.insert(key, gap) {
					if previous != gap {
						return Err(format!(
							"Both branches inserted {key:?} at different locations"
						));
					}
				} else {
					groups[gap].push(key);
				}
			}
		}
	}
	let mut entities = Vec::with_capacity(positions.len() + inserted.len());
	for (index, group) in groups.into_iter().enumerate() {
		if let Some(key) = index.checked_sub(1).and_then(|index| order.get(index)) {
			entities.push(*key);
		}
		entities.extend(group);
	}
	Ok(entities)
}

fn merge_value(
	path: &str,
	base: Option<&Value>,
	left: Option<&Value>,
	right: Option<&Value>,
) -> Result<Option<Value>, String> {
	if left == right || right == base {
		return Ok(left.cloned());
	}
	if left == base {
		return Ok(right.cloned());
	}
	let (Some(Value::Object(base)), Some(Value::Object(left)), Some(Value::Object(right))) =
		(base, left, right)
	else {
		return Err(format!("Merge conflict at {path}"));
	};
	let mut values = Map::new();
	for key in map_keys([base, left, right]) {
		let next = pointer_segment(path, key);
		if let Some(value) = merge_value(&next, base.get(key), left.get(key), right.get(key))? {
			values.insert(key.to_string(), value);
		}
	}
	Ok(Some(Value::Object(values)))
}
