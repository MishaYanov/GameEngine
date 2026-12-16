//! Diff by logical placement, keeping child hierarchies and both sides of a move together.
use super::*;
use std::collections::BTreeSet;

#[derive(Default, Serialize)]
struct Counts {
	added: usize,
	moved: usize,
	preserved: usize,
	removed: usize,
}
#[derive(Default)]
struct Budget {
	size: usize,
	cells: HashMap<String, usize>,
}
impl Budget {
	fn reserve(&mut self, regions: &BTreeSet<&str>, cost: usize) -> bool {
		if self.size + cost > 2000
			|| self.cells.len()
				+ regions
					.iter()
					.filter(|s| !self.cells.contains_key(**s))
					.count() > 16
			|| regions
				.iter()
				.any(|s| self.cells.get(*s).copied().unwrap_or(0) >= 500)
		{
			return false;
		}
		for region in regions {
			*self.cells.entry((*region).to_owned()).or_default() += 1;
		}
		self.size += cost;
		true
	}
}

pub(super) fn review(
	snapshot: Snapshot,
	mut record: Record,
	stamps: Stamps,
	mut assets: WorldAssets,
	mut plan: GenerationPlan,
	mut tiles: TileSources,
	hash: String,
) -> Result<Prepared, String> {
	let mut changes = Vec::new();
	let mut totals = Counts {
		preserved: record.protected.len(),
		..Default::default()
	};
	let mut layers = BTreeMap::<String, Counts>::new();
	let mut removals = HashMap::<String, HashSet<String>>::new();
	let mut additions = HashMap::<String, Vec<EntityData>>::new();
	let mut batches = vec![Budget::default()];
	let ids = record
		.groups
		.keys()
		.chain(stamps.keys())
		.cloned()
		.collect::<BTreeSet<_>>();
	// Terrain always changes as one connected mosaic. Then remove retired groups before adding new ones.
	let mut ids: Vec<_> = ids.into_iter().collect();
	ids.sort_by_key(|id| (!id.starts_with("terrain/"), stamps.contains_key(id)));
	let world = snapshot.documents[0].0.as_str();
	let mut physics_changed = false;
	for id in ids {
		let previous = record.groups.get(&id);
		let next = stamps.get(&id);
		let target = next.map(|i| &i.group);
		let layer = &target.or(previous).unwrap().layer;
		let counts = layers.entry(layer.clone()).or_default();
		if previous == target {
			totals.preserved += 1;
			counts.preserved += 1;
			continue;
		}
		match (previous, target) {
			(None, Some(_)) => {
				counts.added += 1;
				totals.added += 1;
			}
			(Some(_), None) => {
				counts.removed += 1;
				totals.removed += 1;
			}
			_ => {
				counts.moved += 1;
				totals.moved += 1;
			}
		}
		let regions = previous
			.into_iter()
			.chain(target)
			.filter(|g| g.tile.is_none() && !id.starts_with("trail/"))
			.map(|g| g.scene.as_str())
			.collect::<BTreeSet<_>>();
		let cost = previous
			.into_iter()
			.chain(target)
			.map(|g| g.members.len())
			.max()
			.unwrap_or(1);
		if !batches.last_mut().unwrap().reserve(&regions, cost) {
			let mut new = Budget::default();
			if id.starts_with("terrain/") || !new.reserve(&regions, cost) {
				return Err("Reduce the terrain or static group to fit one atomic edit".into());
			}
			batches.push(new);
		}
		if batches.len() > 1 {
			continue;
		}
		if let Some(old) = record.groups.remove(&id) {
			removals
				.entry(old.scene)
				.or_default()
				.extend(old.members.into_keys());
		}
		if let Some(item) = next {
			additions
				.entry(item.group.scene.clone())
				.or_default()
				.extend(item.entities.iter().cloned());
			if snapshot
				.recipe
				.pins
				.iter()
				.any(|pin| pin.detached && pin.id == id)
			{
				record.protected.insert(id);
			} else {
				record.groups.insert(id, item.group.clone());
			}
		}
	}
	if batches.len() > 1 {
		plan.warnings.push(format!(
			"Reviewing batch 1 of {}. Apply, then preview the remaining changes.",
			batches.len()
		));
	}
	if record.recipe.id != snapshot.recipe.id {
		plan.warnings.push(format!(
			"This replaces managed objects from {}. Manual edits stay protected.",
			record.recipe.name
		));
	}
	record.recipe = snapshot.recipe.clone();
	let mut visible = vec![];
	let mut scene_index = 0;
	for (id, doc) in &snapshot.documents {
		let remove = removals.remove(id.as_str()).unwrap_or_default();
		let add = additions.remove(id.as_str()).unwrap_or_default();
		let changed = !remove.is_empty() || !add.is_empty();
		let mut candidate = (**doc).clone();
		let is_physics = |e: &EntityData| e.terrain_tile.is_some() || e.collider.is_some();
		candidate.entities.retain(|e| {
			if !remove.contains(e.key.as_str()) {
				return true;
			}
			physics_changed |= is_physics(e);
			false
		});
		physics_changed |= add.iter().any(is_physics);
		candidate
			.organization
			.root_membership
			.retain(|k, _| !remove.contains(k.as_str()));
		candidate.entities.extend(add);
		if id.as_str() != world {
			if changed {
				snapshot
					.regions
					.iter()
					.find(|r| &r.scene == id)
					.ok_or("Missing region")?
					.validate_content(&candidate)?;
			}
		} else {
			scene_index = changes.len();
		}
		visible.extend(candidate.entities.iter().cloned());
		if changed || id.as_str() == world {
			changes.push((id.clone(), candidate));
		}
	}
	if !additions.is_empty() || !removals.is_empty() {
		return Err("A required streaming region is no longer available".into());
	}
	let persistent = &mut changes[scene_index].1;
	// Verify placement, shared edges and combined bytes against the same revision
	// records used for navigation, including pre-existing hand-authored tiles.
	let resolved = terrain_asset::prepare_scene_with(persistent, |id| {
		tiles
			.remove(id)
			.ok_or_else(|| "World preview refers to a missing terrain revision".to_owned())
	})?;
	let terrain = terrain_asset::colliders_from_tiles(&resolved)?;
	let mut merged = persistent.clone();
	merged.entities = visible.clone();
	merged.navigation = None;
	// Physical edits outside the builder (or a previous partial batch) invalidate the old route too.
	let mut sources = BTreeMap::new();
	let matrices = merged.world_matrices_with_activation()?;
	for (e, (matrix, active)) in merged.entities.iter().zip(matrices) {
		if e.character_controller.is_none() && (e.collider.is_some() || e.terrain_tile.is_some()) {
			sources.insert(
				e.key.as_str(),
				digest(&(
					active,
					e.collision_enabled,
					&e.terrain_tile,
					&e.collider,
					matrix.to_cols_array(),
				))?,
			);
		}
	}
	let source = digest(&sources)?;
	if record.navigation_source.as_ref() != Some(&source)
		&& (record.navigation.is_some() || persistent.navigation.is_none())
	{
		physics_changed = true;
	}
	// A manually edited bake can have authored gates or followers. Never silently discard it.
	if !physics_changed && !plan.trails.is_empty() && plan.blocked.is_empty() {
		// Moving a trail alone must still check the reviewed route against obstructions.
		generator::check_navigation(&merged, &mut plan, &terrain)?;
	}
	if physics_changed {
		if let Some(nav) = &persistent.navigation {
			if record.navigation.as_ref() != Some(&digest(nav)?) {
				plan.blocked.push("This would invalidate hand-authored navigation. Clear its bake and review a new route first.".into());
			}
		}
		if plan.blocked.is_empty() {
			let checked = generator::check_navigation(&merged, &mut plan, &terrain)?;
			if batches.len() == 1 {
				record.navigation = checked.as_ref().map(digest).transpose()?;
				record.navigation_source = Some(source);
				persistent.navigation = checked;
			} else {
				record.navigation = None;
				record.navigation_source = None;
				persistent.navigation = None;
			}
		}
	}
	let manifest = serde_json::to_string(&record).map_err(|e| e.to_string())?;
	if manifest.len() > 8 * 1024 * 1024 {
		return Err("The world ownership record exceeds 8 MiB. Reduce its extent.".into());
	}
	persistent.organization.world_revision = Some(store::hash(&manifest));
	for (_, scene) in &changes {
		scene.validate()?;
	}
	assets.catalog().to_json()?;
	let layer_counts: Vec<_> = layers.iter().map(|(id,c)| {
		json!({"id":id,"added":c.added,"moved":c.moved,"removed":c.removed,"preserved":c.preserved})
	}).collect();
	let view = review::visuals(visible, &mut assets, &mut plan.warnings)?;
	let hash = digest(&(
		hash,
		&plan.warnings,
		&plan.blocked,
		&layer_counts,
		batches.len(),
	))?;
	let bytes = assets.entries().map(|e| e.bytes).sum::<u64>();
	let result = json!({"state":"ready","preview_hash":hash,"placements":plan.placements,
        "layers":layer_counts,"added":totals.added,"moved":totals.moved,"removed":totals.removed,"preserved":totals.preserved,
        "skipped":plan.skipped,"tiles":plan.tiles.len(),"warnings":plan.warnings,"blocked":plan.blocked,
        "batches":batches.len(),"has_view":!view.is_empty(),"asset_bytes":bytes,"batch_objects":batches[0].size});
	Ok(Prepared {
		result,
		assets,
		changes,
		manifest,
		recipe: snapshot.recipe,
		view,
	})
}
