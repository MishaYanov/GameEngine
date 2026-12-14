//! Project recipes are editable snapshots. Scene ownership and publication state
//! stay in the local manifest and never cross the blueprint transfer boundary.
pub(crate) use super::super::game_builder::blueprints::load_layout;
use super::super::{
	game_builder::{store, string},
	EditorWorkspace,
};
use runtime::{
	asset_catalog::AssetId,
	editor::world_builder::{AssetBucket, WorldRecipe},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
	collections::{BTreeMap, BTreeSet},
	path::Path,
};

#[path = "dependencies.rs"]
mod dependencies;
#[cfg(test)]
#[path = "library_tests.rs"]
mod tests;
use dependencies::{Dependency, References};

const WORLDS: &str = "worlds";
const BUCKETS: &str = "buckets";
const VERSION: u32 = 1;
const INDEX_LIMIT: usize = 32 * 1024 * 1024;
const LAYOUT_LIMIT: usize = 16;
const LAYOUT_BYTES: usize = 8 * 1024 * 1024;

fn check_layout_budget(count: usize, bytes: usize) -> Result<(), String> {
	if count > LAYOUT_LIMIT || bytes > LAYOUT_BYTES {
		return Err(
			"Use at most 16 distinct static layouts totaling at most 8 MiB per world.".into(),
		);
	}
	Ok(())
}

pub(super) fn layout_hashes(
	root: &Path,
	recipe: &WorldRecipe,
) -> Result<BTreeMap<String, String>, String> {
	let ids: BTreeSet<_> = recipe
		.buckets
		.iter()
		.flat_map(|b| &b.entries)
		.filter_map(|entry| entry.asset.strip_prefix("layout:"))
		.collect();
	check_layout_budget(ids.len(), 0)?;
	let mut bytes = 0;
	let mut sources = BTreeMap::new();
	for id in ids {
		let text = store::read(root, "blueprints", id)?;
		bytes += text.len();
		check_layout_budget(sources.len() + 1, bytes)?;
		sources.insert(id.to_owned(), store::hash(&text));
	}
	Ok(sources)
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Blueprint {
	schema_version: u32,
	recipe: WorldRecipe,
	#[serde(default)]
	description: String,
	#[serde(default)]
	tags: Vec<String>,
	#[serde(default)]
	dependencies: Vec<Dependency>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct BucketFile {
	schema_version: u32,
	bucket: AssetBucket,
	#[serde(default)]
	dependencies: Vec<Dependency>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveWorld {
	recipe: WorldRecipe,
	#[serde(default)]
	description: String,
	#[serde(default)]
	tags: Vec<String>,
	expected_hash: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveBucket {
	bucket: AssetBucket,
	expected_hash: Option<String>,
}

fn decode_world(text: &str, id: Option<&str>) -> Result<Blueprint, String> {
	if text.len() as u64 > store::BLUEPRINT_LIMIT {
		return Err("World blueprint exceeds 2 MiB.".into());
	}
	let file: Blueprint =
		serde_json::from_str(text).map_err(|e| format!("Invalid world blueprint. {e}"))?;
	let recipe = &file.recipe;
	if file.schema_version != VERSION
		|| recipe.schema_version != VERSION
		|| !store::valid_id(&recipe.id)
		|| id.is_some_and(|id| recipe.id != id)
	{
		return Err("Unsupported world blueprint version or mismatched ID.".into());
	}
	if recipe.name.trim().is_empty()
		|| file.description.len() > 2048
		|| file.tags.len() > 16
		|| file
			.tags
			.iter()
			.any(|tag| tag.len() > 48 || tag.chars().any(char::is_control))
	{
		return Err(
			"Supply a world name, up to 16 short tags and a description of at most 2 KiB.".into(),
		);
	}
	recipe.validate()?;
	dependencies::validate(&file.dependencies)?;
	Ok(file)
}

fn decode_bucket(text: &str, id: &str) -> Result<BucketFile, String> {
	let file: BucketFile =
		serde_json::from_str(text).map_err(|e| format!("Invalid bucket. {e}"))?;
	if file.schema_version != VERSION
		|| file.bucket.id != id
		|| !store::valid_id(id)
		|| file.bucket.name.trim().is_empty()
	{
		return Err("Invalid bucket name, version or ID.".into());
	}
	file.bucket.validate()?;
	dependencies::validate(&file.dependencies)?;
	Ok(file)
}

impl Blueprint {
	fn resolve(&mut self, root: &Path) -> Result<Vec<String>, String> {
		let mut refs = References::new(root, &self.dependencies)?;
		for bucket in &mut self.recipe.buckets {
			refs.bucket(bucket)?;
		}
		for drawing in &mut self.recipe.drawings {
			if !drawing.surface.is_empty() {
				refs.texture(&mut drawing.surface)?;
			}
		}
		self.recipe.validate()?;
		let (dependencies, missing) = refs.finish();
		self.dependencies = dependencies;
		Ok(missing)
	}

	fn view(&self, root: &Path, hash: String, missing: Vec<String>) -> Value {
		let changed: Vec<_> = self
			.recipe
			.buckets
			.iter()
			.filter_map(|bucket| {
				let text = store::read(root, BUCKETS, &bucket.id).ok()?;
				let stored = decode_bucket(&text, &bucket.id).ok()?;
				(&stored.bucket != bucket).then_some(&bucket.id)
			})
			.collect();
		json!({"recipe":self.recipe, "description":self.description, "tags":self.tags,
			"hash":hash,"missing":missing,"changed_buckets":changed})
	}
}

impl BucketFile {
	fn resolve(&mut self, root: &Path) -> Result<Vec<String>, String> {
		let mut refs = References::new(root, &self.dependencies)?;
		refs.bucket(&mut self.bucket)?;
		self.bucket.validate()?;
		let (dependencies, missing) = refs.finish();
		self.dependencies = dependencies;
		Ok(missing)
	}
}

fn require_complete(missing: &[String]) -> Result<(), String> {
	if missing.is_empty() {
		Ok(())
	} else {
		let shown = &missing[..missing.len().min(8)];
		Err(format!(
			"Reconnect {} missing asset(s) before saving or exporting: {}",
			missing.len(),
			shown.join(", ")
		))
	}
}

fn index(root: &Path, kind: &str) -> Result<Vec<Value>, String> {
	let mut bytes = 0;
	let mut entries = Vec::new();
	for id in store::list(root, kind)? {
		let text = store::read(root, kind, &id)?;
		bytes += text.len();
		if bytes > INDEX_LIMIT {
			return Err("The World Builder library exceeds 32 MiB. Archive unused files.".into());
		}
		let hash = store::hash(&text);
		entries.push(if kind == BUCKETS {
			let bucket = decode_bucket(&text, &id)?.bucket;
			json!({"id":id,"hash":hash,"name":bucket.name,"kind":bucket.kind,"count":bucket.entries.len()})
		} else {
			let world = decode_world(&text, Some(&id))?;
			let [x, z, right, bottom] = world.recipe.bounds;
			let thumbnail = world
				.recipe
				.drawings
				.iter()
				.flat_map(|d| &d.points)
				.take(128)
				.map(|p| {
					[
						((p.x - x) / (right - x)).clamp(0., 1.),
						((p.z - z) / (bottom - z)).clamp(0., 1.),
					]
				})
				.collect::<Vec<_>>();
			json!({"id":id,"hash":hash,"name":world.recipe.name,"description":world.description,
				"tags":world.tags,"thumbnail":thumbnail})
		});
	}
	Ok(entries)
}

impl EditorWorkspace {
	pub(crate) fn world_recipe_hash(&self, id: &str) -> Result<Option<String>, String> {
		if !store::valid_id(id) {
			return Err("Invalid world ID.".into());
		}
		let root = &self.asset_root;
		if store::list(root, WORLDS)?
			.iter()
			.any(|saved| saved.eq_ignore_ascii_case(id))
		{
			let text = store::read(root, WORLDS, id)?;
			Ok(Some(store::hash(&text)))
		} else {
			Ok(None)
		}
	}

	pub(crate) fn world_library_action(&self, action: &str, data: Value) -> Result<Value, String> {
		let root = &self.asset_root;
		match action {
			"library" => {
				Ok(json!({"worlds":index(root, WORLDS)?, "buckets":index(root, BUCKETS)?}))
			}
			"read_world" => {
				let id = string(&data, "id")?;
				let text = store::read(root, WORLDS, id)?;
				let mut world = decode_world(&text, Some(id))?;
				let missing = world.resolve(root)?;
				Ok(world.view(root, store::hash(&text), missing))
			}
			"save_world" => {
				let save: SaveWorld = serde_json::from_value(data).map_err(|e| e.to_string())?;
				let mut world = Blueprint {
					schema_version: VERSION,
					recipe: save.recipe,
					description: save.description,
					tags: save.tags,
					dependencies: Vec::new(),
				};
				world.recipe.validate()?;
				require_complete(&world.resolve(root)?)?;
				let text = serde_json::to_string_pretty(&world).map_err(|e| e.to_string())?;
				let id = &world.recipe.id;
				decode_world(&text, Some(id))?;
				let hash = store::write(root, WORLDS, id, &text, save.expected_hash.as_deref())?;
				Ok(world.view(root, hash, vec![]))
			}
			"read_bucket" => {
				let id = string(&data, "id")?;
				let text = store::read(root, BUCKETS, id)?;
				let mut file = decode_bucket(&text, id)?;
				let missing = file.resolve(root)?;
				Ok(json!({"bucket":file.bucket,"hash":store::hash(&text),"missing":missing}))
			}
			"save_bucket" => {
				let save: SaveBucket = serde_json::from_value(data).map_err(|e| e.to_string())?;
				let mut file = BucketFile {
					schema_version: VERSION,
					bucket: save.bucket,
					dependencies: Vec::new(),
				};
				file.bucket.validate()?;
				require_complete(&file.resolve(root)?)?;
				let text = serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?;
				let id = &file.bucket.id;
				decode_bucket(&text, id)?;
				let hash = store::write(root, BUCKETS, id, &text, save.expected_hash.as_deref())?;
				Ok(json!({"bucket":file.bucket,"hash":hash,"missing":[]}))
			}
			_ => Err("Unknown World Builder action.".into()),
		}
	}

	pub(crate) fn import_world_blueprint(&self, text: &str) -> Result<Value, String> {
		let mut world = decode_world(text, None)?;
		world.recipe.id = AssetId::generate().as_str().to_owned();
		let missing = world.resolve(&self.asset_root)?;
		Ok(world.view(&self.asset_root, String::new(), missing))
	}

	pub(crate) fn world_blueprint_export(
		&self,
		id: &str,
		expected_hash: &str,
	) -> Result<String, String> {
		let text = store::read(&self.asset_root, WORLDS, id)?;
		if store::hash(&text) != expected_hash {
			return Err("The world changed. Reload it before exporting.".into());
		}
		let mut world = decode_world(&text, Some(id))?;
		require_complete(&world.resolve(&self.asset_root)?)?;
		serde_json::to_string_pretty(&world).map_err(|e| e.to_string())
	}
}

/// Resolve links against the active scene first. A saved copy with the same
/// recipe ID must not hide removed drawings or layers. Keep only reference keys
/// and bound the total amount of library data loaded for one report.
pub(crate) struct DesignLinks<'a> {
	root: &'a Path,
	current: Option<String>,
	worlds: BTreeMap<String, BTreeSet<String>>,
	remaining: usize,
}

impl<'a> DesignLinks<'a> {
	pub(crate) fn new(root: &'a Path, scene: &runtime::SceneData) -> Self {
		let mut links = Self {
			root,
			current: None,
			worlds: BTreeMap::new(),
			remaining: INDEX_LIMIT,
		};
		if let Ok(Some(record)) = super::plan::load_record(root, scene) {
			let id = record.recipe.id.clone();
			links.current = Some(id.clone());
			links.worlds.insert(id, Self::keys(record.recipe));
		}
		links
	}

	fn keys(recipe: WorldRecipe) -> BTreeSet<String> {
		let id = recipe.id;
		recipe
			.layers
			.into_iter()
			.map(|item| format!("layer:{id}/{}", item.id))
			.chain(
				recipe
					.drawings
					.into_iter()
					.map(|item| format!("drawing:{id}/{}", item.id)),
			)
			.chain(
				recipe
					.buckets
					.into_iter()
					.map(|item| format!("bucket:{id}/{}", item.id)),
			)
			.collect()
	}

	pub(crate) fn contains(&mut self, category: &str, value: &str) -> bool {
		let Some((id, _)) = value.split_once('/') else {
			if category != "bucket" {
				return false;
			}
			if let Some(id) = &self.current {
				if self.worlds[id].contains(&format!("bucket:{id}/{value}")) {
					return true;
				}
			}
			return store::read(self.root, BUCKETS, value)
				.and_then(|text| decode_bucket(&text, value))
				.is_ok();
		};
		if !self.worlds.contains_key(id) {
			let mut keys = BTreeSet::new();
			if self.remaining > 0 {
				if let Ok(text) = store::read(self.root, WORLDS, id) {
					let fits = text.len() <= self.remaining;
					self.remaining = self.remaining.saturating_sub(text.len());
					if fits {
						if let Ok(file) = decode_world(&text, Some(id)) {
							keys = Self::keys(file.recipe);
						}
					}
				}
			}
			self.worlds.insert(id.to_owned(), keys);
		}
		self.worlds[id].contains(&format!("{category}:{value}"))
	}
}

pub(super) fn world_summaries(root: &Path) -> Result<Vec<Value>, String> {
	let mut items = index(root, WORLDS)?;
	for item in &mut items {
		item.as_object_mut()
			.unwrap()
			.retain(|k, _| matches!(k.as_str(), "id" | "hash" | "name"));
	}
	Ok(items)
}

pub(super) fn bucket_summaries(root: &Path) -> Result<Vec<Value>, String> {
	index(root, BUCKETS)
}
