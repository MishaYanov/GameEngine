//! Resolve bucket entries once, then stamp static groups with portable candidate keys.
use super::*;
use generator::{BucketEntry, GenerationInput, Placement};
use glam::{Mat4, Quat, Vec3};
use runtime::{
	asset_catalog::{AssetKind, PersistentAsset},
	assets::project_assets::load_prefab_source,
	components::{ComponentId, TerrainTileComponent, TerrainTileSettings, NO_MESH_PATH},
	editor::game_builder::BUILDER_CUBE_PATH,
	scene_data::{ColliderData, EntityData, FoliageInstance, TransformData},
};

pub(super) struct Templates(HashMap<(String, String), Vec<EntityData>>);
pub fn key(id: &str, part: usize) -> Result<EntityKey, String> {
	EntityKey::new(format!("wb-{}-{part}", &store::hash(id)[..28]))
}
fn model(asset: &PersistentAsset, mesh: Option<&str>, name: &str) -> Result<EntityData, String> {
	let slot = asset
		.meshes
		.iter()
		.find(|m| {
			mesh.map_or(m.index == 0, |s| {
				m.identity.as_ref().is_some_and(|i| i.id.as_str() == s)
			})
		})
		.ok_or_else(|| format!("Reconnect the missing mesh for {}", asset.path))?;
	Ok(EntityData::new(key(name, 0)?, name, &asset.path)
		.with_asset_id(Some(asset.id.clone()))
		.with_mesh_index(Some(slot.index))
		.with_mesh_id(slot.identity.as_ref().map(|i| i.id.clone())))
}
fn collider(size: [f32; 3], offset: [f32; 3]) -> ColliderData {
	ColliderData::OrientedBox {
		half_extents: size.map(|s| s * 0.5),
		offset,
		interaction: Default::default(),
	}
}
fn single(
	asset: &PersistentAsset,
	entry: &BucketEntry,
	kind: &str,
) -> Result<Vec<EntityData>, String> {
	let mut e = model(asset, entry.mesh.as_deref(), &entry.id)?;
	let mut children = vec![];
	let name = entry.asset.strip_prefix("starter:").unwrap_or("");
	e.collider = match kind {
		"walls" if entry.role == "gate" || name == "gate" => {
			if name == "gate" && ((entry.length - 3.).abs() > 0.001 || entry.role != "gate") {
				return Err("Use the Gate role and a 3 m opening for the starter gate".into());
			}
			for side in [-1., 1.] {
				let mut pillar = EntityData::new(
					key(&entry.id, children.len() + 1)?,
					"Gate post",
					NO_MESH_PATH,
				)
				.with_renderable(false)
				.with_parent(Some(e.key.clone()));
				pillar.transform.position = [side * (entry.length * 0.5 - 0.14).max(0.), 0., 0.];
				pillar.collider = Some(collider([0.3, 2.92, 0.39], [0., 1.46, 0.]));
				children.push(pillar);
			}
			Some(collider([entry.length, 0.29, 0.39], [0., 2.65, 0.]))
		}
		"walls" => {
			// Starter body meshes are two metres long. Scale collision and visuals together.
			if matches!(name, "wall" | "fence") {
				e.transform.scale[0] = entry.length / 2.;
			}
			let (w, h, d) = match name {
				"post" => (0.5, 2.2, 0.5),
				"fence" => (2., 1.24, 0.17),
				"wall" => (2., 2., 0.39),
				_ => (entry.length, 2., 0.39),
			};
			Some(collider([w, h, d], [0., h * 0.5, 0.]))
		}
		"trees" => Some(collider([0.34, 2.75, 0.34], [0., 1.375, 0.])),
		"rocks" | "mountains" => {
			let r = entry.radius.max(0.1);
			Some(collider([r * 1.5, r, r * 1.3], [0., r * 0.45, 0.]))
		}
		_ if name == "crate" => Some(collider([1.; 3], [0., 0.5, 0.])),
		_ => None,
	};
	let mut result = vec![e];
	result.extend(children);
	Ok(result)
}

fn building(
	entry: &BucketEntry,
	size: [f32; 2],
	assets: &mut WorldAssets,
) -> Result<Vec<EntityData>, String> {
	let workshop = entry.asset == "starter:workshop";
	let (model_bytes, solids) = starter::house(size, workshop, entry.floors)?;
	let asset = assets.model(model_bytes, false)?;
	let mut root = model(&asset, None, &entry.id)?;
	let mut children = Vec::with_capacity(solids.len());
	for (i, (name, center, dimensions)) in solids.into_iter().enumerate() {
		let collision = collider(dimensions.to_array(), center.to_array());
		if i == 0 {
			root.collider = Some(collision);
		} else {
			children.push(
				EntityData::new(key(&entry.id, i)?, name, NO_MESH_PATH)
					.with_renderable(false)
					.with_parent(Some(root.key.clone()))
					.with_collider(Some(collision)),
			);
		}
	}
	if entry.floors == 2 {
		let (transform, dimensions) = starter::stair_ramp(size, workshop);
		children.push(
			EntityData::new(key(&entry.id, children.len() + 1)?, "Stairs", NO_MESH_PATH)
				.with_renderable(false)
				.with_parent(Some(root.key.clone()))
				.with_transform(TransformData::from_matrix(transform)?)
				.with_collider(Some(collider(dimensions, [0., -0.075, 0.]))),
		);
	}
	children.insert(0, root);
	Ok(children)
}

fn layout(root: &Path, id: &str, assets: &mut WorldAssets) -> Result<Vec<EntityData>, String> {
	let draft = library::load_layout(root, id)?;
	let parts = draft.world_layout()?;
	let keys = (0..parts.len())
		.map(|i| key(id, i))
		.collect::<Result<Vec<_>, _>>()?;
	let mut result = Vec::new();
	let mut cube = None;
	for (i, p) in parts.into_iter().enumerate() {
		let mut e = EntityData::new(keys[i].clone(), p.name, p.model_path)
			.with_transform(p.transform)
			.with_parent(p.parent.map(|n| keys[n].clone()))
			.with_mesh_index(p.mesh_index)
			.with_mesh_id(p.mesh_id)
			.with_asset_id(p.asset_id)
			.with_renderable(p.renderable)
			.with_material(p.material)
			.with_collider(p.collider);
		if e.model_path == BUILDER_CUBE_PATH {
			if cube.is_none() {
				cube = Some(assets.model(
					include_bytes!("../../../assets/primitives/cube.glb").to_vec(),
					false,
				)?);
			}
			let block = cube.as_ref().unwrap();
			e.model_path.clone_from(&block.path);
			e.asset_id = Some(block.id.clone());
			e.mesh_id = None;
		}
		e.collision_enabled = p.collision_enabled;
		e.active = p.active;
		result.push(e);
	}
	Ok(result)
}
fn check_group(parts: &[EntityData], assets: &mut WorldAssets) -> Result<(), String> {
	if parts.is_empty() || parts.len() > 4096 {
		return Err("A static group needs 1–4096 objects".into());
	}
	for entity in parts {
		if entity.linked_prefab.is_some()
			|| entity.biome_provenance.is_some()
			|| entity.component_records().len()
				!= usize::from(entity.has_mesh_component()) + usize::from(entity.collider.is_some())
		{
			return Err(format!(
				"{} contains gameplay or specialized components. Use a static Prop.",
				entity.name
			));
		}
		if entity.has_mesh_component() {
			let id = assets
				.catalog()
				.resolve_mesh_reference(&entity.model_reference()?)?
				.ok_or("Register the Prop model with the asset catalog first")?
				.0
				.id
				.clone();
			assets.require(&id)?;
		}
	}
	Ok(())
}
impl Templates {
	pub fn resolve(
		root: &Path,
		recipe: &WorldRecipe,
		assets: &mut WorldAssets,
		input: &mut GenerationInput,
		stop: &AtomicBool,
	) -> Result<Self, String> {
		let mut total = 0;
		let mut items = HashMap::new();
		let mut starters = HashMap::new();
		for b in &recipe.buckets {
			for e in &b.entries {
				if stop.load(Ordering::Acquire) {
					return Err("World preview cancelled".into());
				}
				if matches!(b.kind.as_str(), "ground" | "paths") {
					if !input.textures.contains_key(&e.asset) {
						let texture = match e.asset.strip_prefix("starter:") {
							Some(name) => assets.texture(starter::layer(name)?)?,
							None => assets.layer(&AssetId::new(&e.asset)?)?,
						};
						input.textures.insert(e.asset.clone(), texture.id);
					}
					continue;
				}
				let parts = if let Some(size) = e.building() {
					building(e, size, assets)?
				} else if let Some(id) = e.asset.strip_prefix("layout:") {
					layout(root, id, assets)?
				} else {
					let asset = if let Some(name) = e.asset.strip_prefix("starter:") {
						if !starters.contains_key(name) {
							starters.insert(name, assets.model(starter::mesh(name)?, false)?);
						}
						starters[name].clone()
					} else {
						assets.require(&AssetId::new(&e.asset)?)?
					};
					match asset.kind {
						AssetKind::Model => single(&asset, e, &b.kind)?,
						AssetKind::Prefab => load_prefab_source(root, &asset.path)?
							.prefab
							.expanded_entities()?
							.into_owned(),
						_ => {
							return Err(format!("{} needs a static model, Prop or layout", b.name))
						}
					}
				};
				total += parts.len();
				if total > 16_384 {
					return Err("Bucket templates exceed 16,384 static objects".into());
				}
				check_group(&parts, assets)?;
				items.insert((b.id.clone(), e.id.clone()), parts);
			}
		}
		Ok(Self(items))
	}
	pub fn stamp(&self, p: &Placement, kind: &str, seed: u32) -> Result<Vec<EntityData>, String> {
		let parts = self
			.0
			.get(&(p.bucket.clone(), p.entry.clone()))
			.ok_or("Missing bucket placement template")?;
		let keys = parts
			.iter()
			.enumerate()
			.map(|(i, e)| Ok((e.key.clone(), key(&p.id, i)?)))
			.collect::<Result<HashMap<_, _>, String>>()?;
		let mut orientation = Quat::from_rotation_y(p.yaw.to_radians());
		if kind == "grass" && Vec3::from_array(p.normal).is_normalized() {
			orientation = Quat::from_rotation_arc(Vec3::Y, p.normal.into()) * orientation;
		}
		let matrix = Mat4::from_scale_rotation_translation(
			Vec3::splat(p.scale),
			orientation,
			p.position.into(),
		);
		let mut out = Vec::with_capacity(parts.len());
		for part in parts {
			let mut e = part.clone();
			e.key = keys[&part.key].clone();
			if let Some(parent) = &part.parent {
				e.parent = Some(
					keys.get(parent)
						.ok_or("Prop references a missing parent")?
						.clone(),
				);
			} else {
				e.transform = TransformData::from_matrix(matrix * e.transform.matrix())?;
			}
			if parts.len() == 1
				&& matches!(kind, "grass" | "trees" | "rocks")
				&& e.has_mesh_component()
			{
				e.foliage_instance = Some(FoliageInstance { seed });
			}
			out.push(e);
		}
		Ok(out)
	}
}
pub fn river(id: &str, asset_id: AssetId) -> Result<EntityData, String> {
	use runtime::components::{WaterSurfaceComponent, WaterSurfaceSettings};
	let mut e = EntityData::new(key(id, 0)?, "River", NO_MESH_PATH).with_renderable(false);
	e.water_surface = Some(Box::new(WaterSurfaceComponent {
		id: ComponentId::new("water-surface")?,
		enabled: true,
		settings: WaterSurfaceSettings { asset_id },
	}));
	Ok(e)
}
pub fn terrain(id: &str, origin: [f32; 3], asset: AssetId) -> Result<EntityData, String> {
	let mut e = EntityData::new(key(id, 0)?, "World terrain", NO_MESH_PATH).with_renderable(false);
	e.transform.position = origin;
	e.terrain_tile = Some(Box::new(TerrainTileComponent {
		id: ComponentId::new("terrain-tile")?,
		enabled: true,
		settings: TerrainTileSettings {
			asset_id: asset,
			max_walkable_slope_degrees: 45.,
			interaction: Default::default(),
		},
	}));
	Ok(e)
}
pub fn trail(
	id: &str,
	asset: &PersistentAsset,
	section: Option<&generator::RoadSection>,
	assets: &mut WorldAssets,
) -> Result<Vec<EntityData>, String> {
	let mut e = model(asset, None, "World trail")?;
	e.key = key(id, 0)?;
	let mut parts = vec![e];
	let Some(section) = section else {
		return Ok(parts);
	};
	let mesh = assets.model(starter::road(section)?, false)?;
	let mut road = model(
		&mesh,
		None,
		if section.bridge {
			"Bridge deck"
		} else {
			"Sidewalks"
		},
	)?;
	road.key = key(id, 1)?;
	road.parent = Some(parts[0].key.clone());
	if !section.sidewalks.is_empty() {
		// Use exactly the same joined top faces as the mesh, including bends.
		road.collider = Some(section.sidewalk_collider()?);
		parts.push(road);
		return Ok(parts);
	}
	road.transform = TransformData::from_matrix(Mat4::from_rotation_translation(
		Quat::from_rotation_y(section.yaw),
		section.center.into(),
	))?;
	if section.bridge {
		road.collider = Some(collider(
			[section.length, 0.22, section.width + 0.44],
			[0., -0.11, 0.],
		));
	}
	parts.push(road);
	for side in [-1., 1.] {
		let (name, height, depth, y) = if section.bridge {
			("Bridge rail", 1.05, 0.20, 0.525)
		} else {
			("Sidewalk", 0.33, 1.2, -0.165)
		};
		let z = side * (section.width + depth) * 0.5;
		parts.push(
			EntityData::new(key(id, parts.len())?, name, NO_MESH_PATH)
				.with_renderable(false)
				.with_parent(Some(parts[1].key.clone()))
				.with_collider(Some(collider([section.length, height, depth], [0., y, z]))),
		);
	}
	Ok(parts)
}
