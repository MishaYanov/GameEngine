//! Ownership is separate from content. The scene stores only a digest, so Undo
//! restores the previous drawing, pins and ownership together with its objects.
use super::*;
use bridge::terrain_asset::{self, PreparedTerrainTile};
use generator::{GenerationInput, GenerationPlan, PlacedTile};
use runtime::scene_data::{ColliderData, EntityData};

#[path = "changes.rs"]
mod changes;
#[path = "trail_material.rs"]
mod trail_material;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Record {
	pub recipe: WorldRecipe,
	terrain_id: AssetId,
	groups: BTreeMap<String, Group>,
	protected: std::collections::BTreeSet<String>,
	#[serde(default)]
	navigation: Option<String>,
	#[serde(default)]
	navigation_source: Option<String>,
	sculpt: BTreeMap<String, Vec<(usize, f32)>>,
}
#[derive(Serialize, Deserialize, PartialEq, Clone)]
struct Group {
	scene: String,
	layer: String,
	// Whole hierarchy fingerprint, including parenting, components and transforms.
	members: BTreeMap<String, String>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	tile: Option<AssetId>,
}
struct BatchItem {
	group: Group,
	entities: Vec<EntityData>,
}
type TileSources = HashMap<
	AssetId,
	(
		runtime::asset_catalog::PersistentAsset,
		runtime::terrain::TerrainTile,
	),
>;
type Stamps = BTreeMap<String, BatchItem>;

pub(super) fn load_record(root: &Path, scene: &SceneData) -> Result<Option<Record>, String> {
	let Some(id) = &scene.organization.world_revision else {
		return Ok(None);
	};
	let text = store::read(root, REVISIONS, id).map_err(|e| {
		format!("Missing World Builder revision {id}. Restore the project authoring folder before regenerating. {e}")
	})?;
	if &store::hash(&text) != id {
		return Err("World ownership file was modified. Restore the saved revision.".into());
	}
	let record: Record = serde_json::from_str(&text).map_err(|e| e.to_string())?;
	record.recipe.validate()?;
	Ok(Some(record))
}

fn cancelled(stop: &AtomicBool) -> Result<(), String> {
	if stop.load(Ordering::Acquire) {
		Err("Preview cancelled".into())
	} else {
		Ok(())
	}
}
fn footprint(input: &mut GenerationInput, e: &EntityData, world: glam::Mat4) {
	if !e.active || e.terrain_tile.is_some() {
		return;
	}
	let mut pos = world.w_axis.truncate();
	if e.character_controller.is_some() {
		input.spawns.push([pos.x, pos.z]);
		return;
	}
	// add_floor already evaluated physical support. A trigger-only volume cannot
	// serve as a second floor or reserve the entire area below it.
	if let Some(collider) = &e.collider {
		let rule = collider.interaction();
		if !e.collision_enabled || rule.sensor || rule.mask == 0 || rule.layers == 0 {
			if !e.has_mesh_component() {
				return;
			}
			input
				.exclusions
				.push([pos.x - 0.5, pos.z - 0.5, pos.x + 0.5, pos.z + 0.5]);
			return;
		}
	}
	let mut size = glam::Vec3::splat(0.5);
	if let Some(
		ColliderData::Box {
			half_extents,
			offset,
			..
		}
		| ColliderData::OrientedBox {
			half_extents,
			offset,
			..
		},
	) = &e.collider
	{
		pos = world.transform_point3((*offset).into());
		size = world.x_axis.truncate().abs() * half_extents[0]
			+ world.y_axis.truncate().abs() * half_extents[1]
			+ world.z_axis.truncate().abs() * half_extents[2];
	} else if !e.has_mesh_component() && e.collider.is_none() {
		return;
	}
	input.exclusions.push([
		pos.x - size.x,
		pos.z - size.z,
		pos.x + size.x,
		pos.z + size.z,
	]);
}

fn protect(
	snapshot: &Snapshot,
	record: &mut Record,
	input: &mut GenerationInput,
	assets: &mut WorldAssets,
	existing: &[PreparedTerrainTile],
) -> Result<Vec<String>, String> {
	let mut warnings = vec![];
	let mut managed = HashSet::new();
	let detached: HashSet<_> = snapshot
		.recipe
		.pins
		.iter()
		.filter(|p| p.detached)
		.map(|p| p.id.clone())
		.collect();
	let scene_index: HashMap<_, _> = snapshot
		.documents
		.iter()
		.map(|(scene, doc)| (scene.as_str(), doc))
		.collect();
	let lookup: HashMap<_, _> = snapshot
		.documents
		.iter()
		.flat_map(|(scene, doc)| {
			doc.entities
				.iter()
				.map(move |e| ((scene.as_str(), e.key.as_str()), e))
		})
		.collect();
	let membership: HashMap<_, _> = record
		.groups
		.iter()
		.flat_map(|(id, g)| {
			g.members
				.keys()
				.map(move |key| ((g.scene.as_str(), key.as_str()), id))
		})
		.collect();
	let mut externally_used = HashSet::new();
	for (scene, doc) in &snapshot.documents {
		for e in &doc.entities {
			if let Some(parent) = &e.parent {
				if let Some(id) = membership.get(&(scene.as_str(), parent.as_str())) {
					if membership.get(&(scene.as_str(), e.key.as_str())) != Some(id) {
						externally_used.insert((*id).clone());
					}
				}
			}
		}
		for key in doc.bindings.values() {
			if let Some(id) = membership.get(&(scene.as_str(), key.as_str())) {
				externally_used.insert((*id).clone());
			}
		}
	}
	drop(membership);
	for (id, g) in &record.groups {
		let doc = scene_index
			.get(g.scene.as_str())
			.ok_or("A generated region was removed. Restore it before regenerating.")?;
		let mut keep = detached.contains(id) || externally_used.contains(id);
		for (key, hash) in &g.members {
			let Some(entity) = lookup.get(&(g.scene.as_str(), key.as_str())) else {
				keep = true;
				continue;
			};
			if entity.key != objects::key(id, 0)?
				&& !key.starts_with(&format!("wb-{}-", &store::hash(id)[..28]))
			{
				return Err("Invalid World Builder ownership record".into());
			}
			if let Some(base) = &g.tile {
				let current = existing
					.iter()
					.find(|t| t.entity_key == entity.key)
					.ok_or("Restore the managed terrain tile before regenerating")?;
				let mut original = (*entity).clone();
				original
					.terrain_tile
					.as_mut()
					.ok_or("Expected a managed terrain tile")?
					.settings
					.asset_id = base.clone();
				if &digest(&original)? != hash {
					return Err("A managed terrain transform or collision setting was edited. Restore it before replacing terrain.".into());
				}
				let t = &current.tile;
				let mut deltas = vec![0.; t.heights.len()];
				if let Some(saved) = record.sculpt.get(id) {
					for &(i, v) in saved {
						*deltas.get_mut(i).ok_or("Invalid sculpt revision")? = v;
					}
				}
				assets.require(&current.asset.id)?;
				if current.asset.id != *base {
					let a = assets.require(base)?;
					let (_, old) = terrain_asset::read(&snapshot.root, &a)?;
					if old.grid != t.grid
						|| old.columns != t.columns
						|| old.rows != t.rows
						|| old.cell_size != t.cell_size
						|| old.layers != t.layers
						|| old.weights != t.weights
					{
						return Err("Terrain materials or topology were edited manually. Restore them or use a separate scene before regeneration.".into());
					}
					for ((delta, original), height) in deltas
						.iter_mut()
						.zip(old.heights.iter())
						.zip(t.heights.iter())
					{
						*delta += height - original;
					}
				}
				if deltas.iter().any(|v| *v != 0.) {
					let before = &record.recipe;
					let next = &snapshot.recipe;
					if !next.terrain
						|| before.bounds != next.bounds
						|| before.tile_size != next.tile_size
						|| before.grid != next.grid
					{
						return Err(
							"Preserve the terrain dimensions to keep manual sculpt edits".into(),
						);
					}
					record.sculpt.insert(
						id.clone(),
						deltas
							.iter()
							.copied()
							.enumerate()
							.filter(|(_, v)| *v != 0.)
							.collect(),
					);
					input.sculpt_deltas.insert(t.grid, deltas);
				} else {
					record.sculpt.remove(id);
				}
			} else if &digest(entity)? != hash
				|| doc.organization.root_membership.contains_key(&entity.key)
			{
				keep = true
			}
		}
		if keep && g.tile.is_some() {
			return Err("A managed terrain tile was deleted or attached to another object. Restore it before regenerating this terrain.".into());
		}
		if keep {
			record.protected.insert(id.clone());
		} else {
			managed.extend(g.members.keys().map(|k| (g.scene.clone(), k.clone())));
		}
	}
	let prior = record.groups.len();
	record.groups.retain(|id, _| !record.protected.contains(id));
	if record.groups.len() < prior {
		warnings.push(format!(
			"Preserved {} edited, detached or deleted placements",
			prior - record.groups.len()
		));
	}
	for (scene, doc) in &snapshot.documents {
		for (e, world) in doc.entities.iter().zip(doc.world_matrices()?) {
			if !managed.contains(&(scene.as_str().to_owned(), e.key.as_str().to_owned()))
				&& !input.add_floor(e, world)?
			{
				footprint(input, e, world);
			}
		}
	}
	for t in existing {
		if managed.contains(&(input.world.clone(), t.entity_key.as_str().to_owned())) {
			continue;
		}
		let [x, _, z] = t.position;
		let [a, b, c, d] = snapshot.recipe.bounds;
		let tile = &t.tile;
		if snapshot.recipe.terrain
			&& x < c && z < d
			&& x + tile.cell_size[0] * (tile.columns - 1) as f32 > a
			&& z + tile.cell_size[1] * (tile.rows - 1) as f32 > b
		{
			return Err("Generated terrain would overlap manually authored tiles. Disable terrain generation to plant on those tiles.".into());
		}
		assets.require(&t.asset.id)?;
		input.terrain.push(PlacedTile {
			origin: t.position,
			tile: (**tile).clone(),
		});
	}
	Ok(warnings)
}

fn owner(s: &Snapshot, p: [f32; 3]) -> String {
	s.regions
		.iter()
		.find(|r| {
			[0, 2]
				.iter()
				.all(|&i| p[i] >= r.bounds.min[i] && p[i] < r.bounds.max[i])
		})
		.map(|r| r.scene.as_str())
		.unwrap_or_else(|| s.documents[0].0.as_str())
		.into()
}
fn add(
	stamps: &mut Stamps,
	id: String,
	scene: String,
	layer: String,
	entities: Vec<EntityData>,
	tile: Option<AssetId>,
) -> Result<(), String> {
	let members = entities
		.iter()
		.map(|e| Ok((e.key.as_str().to_owned(), digest(e)?)))
		.collect::<Result<BTreeMap<_, _>, String>>()?;
	let group = Group {
		scene,
		layer,
		members,
		tile,
	};
	if stamps.insert(id, BatchItem { group, entities }).is_some() {
		return Err("Duplicate placement identity".into());
	}
	Ok(())
}
pub(super) fn prepare(snapshot: Snapshot, stop: &AtomicBool) -> Result<Prepared, String> {
	cancelled(stop)?;
	snapshot.recipe.validate()?;
	let mut assets = WorldAssets::new(&snapshot.root)?;
	let catalog = digest(assets.catalog())?;
	let (world, scene) = &snapshot.documents[0];
	let mut record = load_record(&snapshot.root, scene)?.unwrap_or_else(|| Record {
		recipe: snapshot.recipe.clone(),
		terrain_id: AssetId::generate(),
		groups: BTreeMap::new(),
		protected: Default::default(),
		sculpt: BTreeMap::new(),
		navigation: None,
		navigation_source: None,
	});
	let mut input = GenerationInput {
		world: world.as_str().into(),
		terrain_id: Some(record.terrain_id.clone()),
		..Default::default()
	};
	let existing =
		terrain_asset::prepare_scene_from_catalog(&snapshot.root, scene, assets.catalog())?;
	let warnings = protect(&snapshot, &mut record, &mut input, &mut assets, &existing)?;
	input.protected_ids.extend(record.protected.iter().cloned());
	let templates = objects::Templates::resolve(
		&snapshot.root,
		&snapshot.recipe,
		&mut assets,
		&mut input,
		stop,
	)?;
	cancelled(stop)?;
	// Detaching a preview-only placement must create the object once. Previously
	// applied objects are already reserved above and stay at their scene transform.
	let mut draft = snapshot.recipe.clone();
	for pin in &mut draft.pins {
		if pin.detached && !record.protected.contains(&pin.id) {
			pin.detached = false;
			pin.fixed = true;
		}
	}
	let mut plan = generator::generate(&draft, &input, stop)?;
	plan.warnings.extend(warnings);
	let mut stamps = Stamps::new();
	let mut tiles: TileSources = existing
		.into_iter()
		.map(|t| (t.asset.id.clone(), (t.asset, (*t.tile).clone())))
		.collect();
	let mut count = 0;
	for t in &plan.tiles {
		let [x, z] = t.tile.grid;
		let id = format!("terrain/{x}/{z}");
		let asset = assets.tile(&t.tile)?;
		let entity = objects::terrain(&id, t.origin, asset.id.clone())?;
		tiles.insert(asset.id.clone(), (asset.clone(), t.tile.clone()));
		add(
			&mut stamps,
			id,
			input.world.clone(),
			"terrain".into(),
			vec![entity],
			Some(asset.id),
		)?;
	}
	let layers: HashMap<_, _> = snapshot
		.recipe
		.drawings
		.iter()
		.map(|d| (d.id.as_str(), d.layer.as_str()))
		.collect();
	if plan.trails.len() > 128 {
		return Err("The world supports at most 128 trails".into());
	}
	for river in &plan.rivers {
		cancelled(stop)?;
		let id = format!("river/{}", river.id);
		if record.protected.contains(&id) {
			continue;
		}
		let asset = assets.river(&river.water)?;
		let entity = objects::river(&id, asset.id)?;
		add(
			&mut stamps,
			id,
			input.world.clone(),
			layers[river.drawing.as_str()].into(),
			vec![entity],
			None,
		)?;
	}
	let mut road_surfaces = HashMap::new();
	for trail in &plan.trails {
		cancelled(stop)?;
		let id = format!("trail/{}", trail.id);
		if record.protected.contains(&id) {
			continue;
		}
		if !road_surfaces.contains_key(&trail.asset) {
			let texture = input
				.textures
				.get(&trail.asset)
				.ok_or("Reconnect the path surface")?;
			road_surfaces.insert(
				trail.asset.clone(),
				trail_material::texture(&snapshot.root, &assets, texture, &trail.asset)?,
			);
		}
		let model = trail_material::bake(&trail.glb, &road_surfaces[&trail.asset])?;
		let asset = assets.model(model, true)?;
		let entities = objects::trail(&id, &asset, trail.section.as_ref(), &mut assets)?;
		add(
			&mut stamps,
			id,
			input.world.clone(),
			layers[trail.drawing.as_str()].into(),
			entities,
			None,
		)?;
	}
	plan.placements
		.retain(|p| !record.protected.contains(&p.id));
	for p in &plan.placements {
		cancelled(stop)?;
		let b = snapshot
			.recipe
			.buckets
			.iter()
			.find(|b| b.id == p.bucket)
			.ok_or("Missing selected bucket")?;
		let entities = templates.stamp(p, &b.kind, snapshot.recipe.seed)?;
		count += entities.len();
		if count > 100_000 {
			return Err(
				"World preview exceeds 100,000 expanded objects. Reduce the drawing area.".into(),
			);
		}
		add(
			&mut stamps,
			p.id.clone(),
			owner(&snapshot, p.position),
			layers[p.drawing.as_str()].into(),
			entities,
			None,
		)?;
	}
	cancelled(stop)?;
	let hash = digest(&(
		&snapshot.scope_digest,
		catalog,
		&plan.placements,
		&plan.warnings,
		&plan.blocked,
	))?;
	changes::review(snapshot, record, stamps, assets, plan, tiles, hash)
}
