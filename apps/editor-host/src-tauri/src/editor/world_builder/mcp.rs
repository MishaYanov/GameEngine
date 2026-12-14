//! The external client may read saved recipes and enqueue one review. It has
//! a separate preview slot from the editor and cannot publish or choose paths.
use super::{
	super::{
		game_builder::{string, GrantCheck},
		EditorWorkspace,
	},
	library,
};
use runtime::editor::world_builder::{forest, AssetBucket, Drawing, Layer, Pin, WorldRecipe};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[path = "operations.rs"]
mod operations;
use operations::Edit;

const PAGE: usize = 24;

pub(crate) fn descriptor(name: &str) -> Value {
	let (description, fields, required): (&str, &[&str], &[&str]) = match name {
		"world.inspect" => (
			"List worlds and authoring status, or inspect an applied or saved world including its layers and settings.",
			&["world_id", "current", "offset"], &[]
		),
		"world.buckets.list" => (
			"List reusable buckets or snapshots inside a selected world.",
			&["world_id", "current", "offset"], &[]
		),
		"world.buckets.read" => (
			"Read weighted asset choices and placement rules for a library bucket or a world snapshot.",
			&["world_id", "current", "id"], &["id"]
		),
		"world.drawings.list" => (
			"List shapes and assignments. Supply world_id or current=true.",
			&["world_id", "current", "offset"], &[]
		),
		"world.drawings.read" => (
			"Read settings and one page of points. Ring 0 is the exterior. Higher numbers are holes.",
			&["world_id", "current", "id", "offset", "ring"], &["id"]
		),
		"world.preview" => (
			"Preview changes using a saved world_id, current=true, starter 'forest', 'village' or 'crossroads', or a small schema-1 recipe. Structures accept starter:cottage and starter:workshop with floors 1 or 2 (two floors need 6 x 8 m). Paths accept road street, bridge and river (terrain, height = depth, flow = metres per second). Set area transition in metres for soft biome edges. Poll world.preview.status with job_id.",
			&["world_id", "current", "expected_hash", "starter", "recipe", "edits", "citations"], &[]
		),
		"world.preview.status" => (
			"Poll a World Builder preview. When ready, page through placements and warnings, then use its preview_hash.",
			&["job_id", "offset"], &["job_id"]
		),
		"world.propose" => (
			"Send this exact completed preview for user approval in the editor.",
			&["job_id", "preview_hash", "summary"], &["job_id", "preview_hash", "summary"]
		),
		_ => unreachable!("private MCP allowlist must have a World Builder descriptor"),
	};
	let mut properties = json!({});
	for &key in fields {
		properties[key] = match key {
			"offset" | "ring" => json!({"type":"integer","minimum":0}),
			"current" => {
				json!({"type":"boolean","description":"Use the active scene's applied world snapshot instead of a saved world_id."})
			}
			"starter" => json!({"type":"string","enum":["forest","village","crossroads"]}),
			"recipe" => {
				json!({"type":"object","description":"WorldRecipe with schema_version=1, id, name, bounds [minX,minZ,maxX,maxZ], grid in metres, optional terrain, tile_size, erosion, seed, buckets, layers, drawings and pins."})
			}
			"edits" => {
				json!({"type":"array","maxItems":32,"items":{"type":"object","required":["op"],"properties":{"op":{"enum":["bucket","library_bucket","layer","drawing","assign","reroll","pin","seed","remove_drawing"]}}},"description":"Apply in order. Use {op:'bucket',bucket:{id,name,kind,entries:[{id,asset,weight}]}} or {op:'library_bucket',id}. Upsert layer, drawing or pin using its matching field. Drawing points use {id,x,z}. Assign with {op:'assign',drawing,bucket,entry?,segment?,border?}. Reroll with {op:'reroll',drawing,segment?}. Seed uses value. Remove_drawing uses id."})
			}
			"citations" => {
				json!({"type":"array","maxItems":8,"items":{"type":"object","required":["id","hash","line"],"additionalProperties":false,"properties":{"id":{"type":"string"},"hash":{"type":"string"},"line":{"type":"integer","minimum":1}}},"description":"Evidence from an approved design.search hit. Pass the document id, hash and line."})
			}
			_ => json!({"type":"string"}),
		}
	}
	json!({"name":name,"description":description,"inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false},
		"annotations":{"readOnlyHint":name!="world.propose","openWorldHint":false,"destructiveHint":false}})
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Citation {
	id: String,
	hash: String,
	line: usize,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Preview {
	world_id: Option<String>,
	#[serde(default)]
	current: bool,
	expected_hash: Option<String>,
	starter: Option<String>,
	recipe: Option<WorldRecipe>,
	#[serde(default)]
	edits: Vec<Edit>,
	#[serde(default)]
	citations: Vec<Citation>,
}
#[derive(Clone, Deserialize, Serialize)]
struct Sources {
	world_hash: Option<String>,
	buckets: BTreeMap<String, String>,
	citations: Vec<Citation>,
}

impl Sources {
	fn verify(&self, w: &EditorWorkspace, id: &str) -> Result<(), String> {
		if w.world_recipe_hash(id)? != self.world_hash {
			return Err("The world recipe changed. Preview it again.".into());
		}
		for (id, hash) in &self.buckets {
			let bucket = w.world_library_action("read_bucket", json!({"id":id}))?;
			if bucket["hash"] != hash.as_str() {
				return Err("A shared bucket changed. Preview it again.".into());
			}
		}
		for cite in &self.citations {
			w.validate_design_citation(&cite.id, &cite.hash, cite.line)?;
		}
		Ok(())
	}
}

pub(crate) struct AgentPreview {
	job_id: String,
	revision: u64,
	recipe: WorldRecipe,
	sources: Sources,
	valid: GrantCheck,
}

fn paged(mut items: Vec<Value>, offset: usize, key: &str) -> Value {
	let total = items.len();
	let mut result = json!({"total":total});
	result[key] = Value::Array(items.drain(..).skip(offset).take(PAGE).collect());
	result
}

pub(in crate::editor) fn applied(
	w: &EditorWorkspace,
) -> Result<Option<(WorldRecipe, String)>, String> {
	let scene = w.backend.session().authored_document();
	let Some(hash) = &scene.organization.world_revision else {
		return Ok(None);
	};
	let record = super::plan::load_record(&w.asset_root, &scene)?;
	Ok(record.map(|r| (r.recipe, hash.clone())))
}

fn inspect(w: &EditorWorkspace, name: &str, args: &Value, offset: usize) -> Result<Value, String> {
	let current = match args.get("current") {
		None => false,
		Some(v) => v.as_bool().ok_or("Pass a boolean for current.")?,
	};
	let mut file = if current {
		if args.get("world_id").is_some() {
			return Err("Choose current or a saved world_id.".into());
		}
		let (recipe, hash) = applied(w)?.ok_or("This scene does not have an applied world.")?;
		json!({"recipe":recipe,"hash":hash})
	} else if args.get("world_id").is_some() {
		w.world_library_action("read_world", json!({"id":string(args,"world_id")?}))?
	} else {
		return match name {
			"world.inspect" => {
				let mut result = paged(library::world_summaries(&w.asset_root)?, offset, "worlds");
				result["scene"] = json!(w.backend.session().active_scene_id());
				result["revision"] = json!(w.backend.session().revision());
				result["allow_proposals"] = json!(w.proposals_enabled());
				result["current"] = json!(
					applied(w)?.map(|(r, hash)| json!({"id":r.id,"name":r.name,"hash":hash}))
				);
				Ok(result)
			}
			"world.buckets.list" => Ok(paged(
				library::bucket_summaries(&w.asset_root)?,
				offset,
				"buckets",
			)),
			"world.buckets.read" => {
				w.world_library_action("read_bucket", json!({"id":string(args,"id")?}))
			}
			_ => Err("Supply a saved world ID or current=true.".into()),
		};
	};
	let mut recipe = file["recipe"].take();
	let mut result = match name {
		"world.inspect" => {
			let mut info = json!({
				"id":recipe["id"], "name":recipe["name"], "seed":recipe["seed"],
				"bounds":recipe["bounds"], "grid":recipe["grid"], "terrain":recipe["terrain"],
				"tile_size":recipe["tile_size"], "erosion":recipe["erosion"],
			});
			for key in ["layers", "pins"] {
				page_field(&mut recipe, &mut info, key, offset);
			}
			page_field(&mut file, &mut info, "missing", offset);
			info
		}
		"world.buckets.list" => {
			let items = recipe["buckets"].as_array().into_iter().flatten().map(|b| json!({
				"id":b["id"], "name":b["name"], "kind":b["kind"], "count":b["entries"].as_array().map(Vec::len)
			})).collect();
			paged(items, offset, "buckets")
		}
		"world.buckets.read" => {
			let bucket = string(args, "id")?;
			let value = recipe["buckets"]
				.as_array()
				.into_iter()
				.flatten()
				.find(|b| b["id"] == bucket)
				.ok_or("Unknown bucket in this world.")?;
			json!({"bucket":value})
		}
		"world.drawings.list" => {
			let items = recipe["drawings"]
				.as_array()
				.into_iter()
				.flatten()
				.map(|d| {
					json!({
						"id":d["id"], "layer":d["layer"], "kind":d["kind"],
						"bucket":d["bucket"], "border":d["border"], "asset":d["asset"]
					})
				})
				.collect();
			paged(items, offset, "drawings")
		}
		"world.drawings.read" => {
			let id = string(args, "id")?;
			let ring = number(args, "ring")?;
			let mut drawing = recipe["drawings"]
				.as_array_mut()
				.into_iter()
				.flatten()
				.find(|d| d["id"] == id)
				.ok_or("Unknown drawing in this world.")?
				.take();
			let mut holes = drawing["holes"].take();
			let mut info = json!({"ring":ring,"holes":holes.as_array().map(Vec::len)});
			if ring > 0 {
				drawing["points"] = holes
					.get_mut(ring - 1)
					.ok_or("Unknown drawing ring.")?
					.take();
			}
			page_field(&mut drawing, &mut info, "points", offset);
			if let Some(d) = drawing.as_object_mut() {
				d.remove("points");
				d.remove("holes");
			}
			info["drawing"] = drawing;
			info
		}
		_ => return Err("Unknown World Builder operation.".into()),
	};
	result["world_hash"] = file["hash"].take();
	Ok(result)
}

fn page_field(source: &mut Value, result: &mut Value, key: &str, offset: usize) {
	if let Some(items) = source.get_mut(key).and_then(Value::as_array_mut) {
		result[format!("{key}_total")] = json!(items.len());
		result[key] = Value::Array(items.drain(..).skip(offset).take(PAGE).collect());
	}
}
fn number(args: &Value, key: &str) -> Result<usize, String> {
	match args.get(key) {
		None => Ok(0),
		Some(v) => v
			.as_u64()
			.and_then(|n| usize::try_from(n).ok())
			.ok_or_else(|| format!("Invalid {key}.")),
	}
}

fn start(w: &EditorWorkspace, args: Value, grant: GrantCheck) -> Result<Value, String> {
	let request: Preview =
		serde_json::from_value(args).map_err(|e| format!("Invalid world preview. {e}"))?;
	if request.edits.len() > 32 || request.citations.len() > 8 {
		return Err("Use up to 32 edits and 8 design citations per preview.".into());
	}
	let (mut recipe, hash) = match (
		request.world_id,
		request.starter,
		request.recipe,
		request.current,
	) {
		(None, None, None, true) => {
			let (recipe, hash) = applied(w)?.ok_or("This scene does not have an applied world.")?;
			(recipe, Some(hash))
		}
		(Some(id), None, None, false) => {
			let mut file = w.world_library_action("read_world", json!({"id":id}))?;
			let recipe =
				serde_json::from_value(file["recipe"].take()).map_err(|e| e.to_string())?;
			(recipe, Some(string(&file, "hash")?.to_owned()))
		}
		(None, Some(starter), None, false) if matches!(starter.as_str(), "forest" | "village" | "crossroads") => {
			let recipe = if starter == "crossroads" {
				super::crossroads()
			} else if starter == "village" {
				runtime::editor::world_builder::village()
			} else {
				forest()
			};
			let hash = w.world_recipe_hash(&recipe.id)?;
			(recipe, hash)
		}
		(None, None, Some(recipe), false) => {
			let hash = w.world_recipe_hash(&recipe.id)?;
			(recipe, hash)
		}
		_ => return Err(
			"Supply a saved world_id, current=true, starter 'forest', 'village' or 'crossroads', or a recipe."
				.into(),
		),
	};
	if request.expected_hash.is_some() && request.expected_hash != hash {
		return Err("The saved world changed. Inspect it again.".into());
	}
	let mut sources = Sources {
		world_hash: if request.current {
			w.world_recipe_hash(&recipe.id)?
		} else {
			hash
		},
		buckets: BTreeMap::new(),
		citations: request.citations,
	};
	for edit in request.edits {
		edit.apply(w, &mut recipe, &mut sources.buckets)?;
	}
	recipe.validate()?;
	sources.verify(w, &recipe.id)?;
	let revision = w.backend.session().revision();
	let launch = w.start_agent_world_preview(recipe.clone())?;
	let job_id = string(&launch, "job_id")?.to_owned();
	w.proposals()?.world_preview = Some(std::sync::Arc::new(AgentPreview {
		job_id,
		revision,
		recipe,
		sources,
		valid: grant,
	}));
	Ok(launch)
}

pub(crate) fn dispatch(
	w: &EditorWorkspace,
	name: &str,
	args: Value,
	grant: GrantCheck,
) -> Result<Value, String> {
	let offset = number(&args, "offset")?;
	match name {
		"world.preview" => start(w, args, grant),
		"world.preview.status" | "world.propose" => {
			let job_id = string(&args, "job_id")?;
			let agent = w
				.proposals()?
				.world_preview
				.clone()
				.filter(|p| {
					p.job_id == job_id
						&& (p.valid)() && p.revision == w.backend.session().revision()
				})
				.ok_or("This preview expired. Preview again.")?;
			let mut state = w.poll_agent_world_preview(job_id)?;
			if name == "world.preview.status" {
				let mut result = json!({"job_id":job_id});
				for key in [
					"state",
					"error",
					"preview_hash",
					"added",
					"moved",
					"removed",
					"preserved",
					"skipped",
					"batches",
					"tiles",
				] {
					if let Some(v) = state.get(key) {
						result[key] = v.clone();
					}
				}
				for key in ["placements", "warnings", "blocked", "layers"] {
					page_field(&mut state, &mut result, key, offset);
				}
				return Ok(result);
			}
			let hash = string(&args, "preview_hash")?;
			if state["state"] != "ready" || hash.is_empty() || state["preview_hash"] != hash {
				return Err("Poll until ready and submit the completed preview hash.".into());
			}
			agent.sources.verify(w, &agent.recipe.id)?;
			let data = json!({"world":agent.recipe,"sources":agent.sources,"citations":agent.sources.citations});
			w.submit_review(
				string(&args, "summary")?,
				data,
				Some(hash.to_owned()),
				grant,
			)
		}
		_ => inspect(w, name, &args, offset),
	}
}

impl EditorWorkspace {
	pub(crate) fn world_builder_status(&self) -> Result<Value, String> {
		let queue = self.proposals()?;
		let pending = queue
			.pending
			.as_ref()
			.filter(|p| p.value["world"].is_object())
			.map(|p| &p.value);
		Ok(json!({"allow_proposals":queue.allowed,"pending":pending}))
	}
	pub(crate) fn check_world_proposal(
		&self,
		id: &str,
		recipe: &WorldRecipe,
		hash: &str,
	) -> Result<(), String> {
		let queue = self.proposals()?;
		let pending = queue
			.pending
			.as_ref()
			.filter(|p| {
				queue.allowed
					&& p.value["id"] == id
					&& p.review.as_deref() == Some(hash)
					&& p.value["world"] == json!(recipe)
			})
			.ok_or("This world proposal changed or expired. Request another review.")?;
		let sources: Sources =
			serde_json::from_value(pending.value["sources"].clone()).map_err(|e| e.to_string())?;
		drop(queue);
		sources.verify(self, &recipe.id)
	}
	pub(crate) fn consume_world_proposal(&self, id: &str) {
		if let Ok(mut queue) = self.proposals() {
			if queue
				.pending
				.as_ref()
				.is_some_and(|p| p.value["id"] == id && p.value["world"].is_object())
			{
				queue.pending = None;
			}
		}
	}
}
