//! Bounded MCP edits build a detached recipe. Reusing saved pieces keeps large
//! masks and polylines out of the 4 KiB argument envelope.
use super::{string, AssetBucket, BTreeMap, Drawing, EditorWorkspace, Layer, Pin, WorldRecipe};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Edit {
	Bucket {
		bucket: AssetBucket,
	},
	LibraryBucket {
		id: String,
	},
	Layer {
		layer: Layer,
	},
	Drawing {
		drawing: Drawing,
	},
	Pin {
		pin: Pin,
	},
	Seed {
		value: u32,
	},
	RemoveDrawing {
		id: String,
	},
	Assign {
		drawing: String,
		bucket: String,
		#[serde(default)]
		entry: String,
		segment: Option<String>,
		#[serde(default)]
		border: bool,
	},
	Reroll {
		drawing: String,
		segment: Option<String>,
	},
}

fn upsert<T>(items: &mut Vec<T>, item: T, key: impl Fn(&T) -> &str) {
	if let Some(slot) = items.iter_mut().find(|old| key(old) == key(&item)) {
		*slot = item;
	} else {
		items.push(item);
	}
}

fn drawing_mut<'a>(recipe: &'a mut WorldRecipe, id: &str) -> Result<&'a mut Drawing, String> {
	recipe
		.drawings
		.iter_mut()
		.find(|d| d.id == id)
		.ok_or_else(|| format!("Unknown drawing {id}."))
}

impl Edit {
	pub(super) fn apply(
		self,
		w: &EditorWorkspace,
		recipe: &mut WorldRecipe,
		hashes: &mut BTreeMap<String, String>,
	) -> Result<(), String> {
		match self {
			Self::Bucket { bucket } => upsert(&mut recipe.buckets, bucket, |b| &b.id),
			Self::LibraryBucket { id } => {
				let mut file = w.world_library_action("read_bucket", json!({"id":id}))?;
				hashes.insert(id, string(&file, "hash")?.to_owned());
				let bucket =
					serde_json::from_value(file["bucket"].take()).map_err(|e| e.to_string())?;
				upsert(&mut recipe.buckets, bucket, |b| &b.id);
			}
			Self::Layer { layer } => upsert(&mut recipe.layers, layer, |l| &l.id),
			Self::Drawing { drawing } => upsert(&mut recipe.drawings, drawing, |d| &d.id),
			Self::Pin { pin } => upsert(&mut recipe.pins, pin, |p| &p.id),
			Self::Seed { value } => recipe.seed = value,
			Self::RemoveDrawing { id } => {
				drawing_mut(recipe, &id)?;
				recipe.drawings.retain(|d| d.id != id);
				recipe.pins.retain(|p| p.drawing != id);
			}
			Self::Assign {
				drawing,
				bucket,
				entry,
				segment,
				border,
			} => {
				let shape = drawing_mut(recipe, &drawing)?;
				if border {
					if segment.is_some() || !entry.is_empty() || shape.kind != "area" {
						return Err(
							"Assign an area border bucket or override a single segment.".into()
						);
					}
					shape.border = bucket;
				} else if let Some(id) = segment {
					let point = shape
						.points
						.iter_mut()
						.find(|p| p.id == id)
						.ok_or("Unknown segment.")?;
					point.bucket = bucket;
					point.asset = entry;
				} else {
					shape.bucket = bucket;
					shape.asset = entry;
				}
			}
			Self::Reroll { drawing, segment } => {
				let shape = drawing_mut(recipe, &drawing)?;
				let counter = if let Some(id) = segment {
					&mut shape
						.points
						.iter_mut()
						.find(|p| p.id == id)
						.ok_or("Unknown segment.")?
						.reroll
				} else {
					&mut shape.reroll
				};
				*counter = counter
					.checked_add(1)
					.ok_or("The reroll limit was reached.")?;
			}
		}
		Ok(())
	}
}
