//! Rebuild collision-derived navigation using the actual merged scene, never
//! accepting an older bake as proof that a changed trail still works.
use super::{
	GenerationPlan,
	support::{box_top, walkable_box},
};
use crate::{
	EntityKey, SceneData,
	collider::{ColliderData, StaticTriMeshData},
	editor::trail::read_trail_recipe,
	npc_navigation::{self, NavigationAgent, NavigationBake, SceneNavigation},
	world::PreparedTerrainColliders,
};
use std::collections::HashSet;

fn bake(
	scene: &SceneData,
	terrain: &PreparedTerrainColliders,
	plan: &GenerationPlan,
) -> Result<SceneNavigation, String> {
	let mut copy = scene.clone();
	copy.navigation = None;
	let mut floors = Vec::new();
	let matrices = scene.world_matrices_with_activation()?;
	// Joined pavement is 10 cm above a checked, continuous floor. Its narrow
	// triangles can split the underlying navigation cells into slivers. Use
	// that floor for walking, retaining physical pavement in the actual scene.
	let pavements = plan
		.trails
		.iter()
		.filter_map(|t| t.section.as_ref())
		.filter(|s| !s.sidewalks.is_empty())
		.map(|s| s.sidewalk_collider())
		.collect::<Result<Vec<_>, _>>()?;
	for (e, (world, active)) in copy.entities.iter_mut().zip(matrices) {
		if !active || !e.collision_enabled || e.character_controller.is_some() {
			continue;
		}
		let Some(collider) = terrain.collider_for_entity(e) else {
			continue;
		};
		let rule = collider.interaction();
		if rule.sensor || rule.layers == 0 || rule.mask == 0 {
			continue;
		}
		match collider {
			ColliderData::Heightfield(_) => floors.push(e.key.clone()),
			ColliderData::StaticTriMesh(_)
				if world == glam::Mat4::IDENTITY && pavements.contains(collider) =>
			{
				e.collider = None;
			}
			ColliderData::StaticTriMesh(_) => floors.push(e.key.clone()),
			ColliderData::Box {
				half_extents,
				offset,
				..
			}
			| ColliderData::OrientedBox {
				half_extents,
				offset,
				..
			} => {
				let (half, centre) = (*half_extents, *offset);
				if walkable_box(half, world) && e.foliage_instance.is_none() {
					// The navigation extractor expects an axis-aligned box.
					// Preserve a rotated top face as two planar triangles.
					let axis = world.x_axis.truncate().normalize_or_zero().abs();
					let up = world.y_axis.truncate().normalize_or_zero().abs();
					if axis.x.min(axis.z) > 1e-6 || up.x.max(up.z) > 1e-6 {
						let mut mesh = StaticTriMeshData::new(
							box_top(half, centre, world).into(),
							vec![0, 1, 2, 0, 2, 3],
						)?;
						mesh.interaction = rule;
						e.collider = Some(ColliderData::StaticTriMesh(Box::new(mesh)));
					}
					floors.push(e.key.clone());
				} else if matches!(collider, ColliderData::OrientedBox { .. }) {
					// Include the conservative rotated footprint rather than
					// silently ignoring off-axis obstacles at path crossings.
					e.collider = Some(ColliderData::Box {
						half_extents: half,
						offset: centre,
						interaction: rule,
					});
				}
			}
			_ => {}
		}
	}
	let mut cells =
		npc_navigation::collision_floor_cells_with_terrain(&copy, &floors, 3., None, terrain)?;
	for cell in &mut cells {
		cell.id = EntityKey::new(format!("world/{}", cell.id.as_str()))?;
	}
	SceneNavigation::new(NavigationBake {
		schema_version: npc_navigation::NAVIGATION_SCHEMA_VERSION,
		cells,
		gates: vec![],
		followers: vec![],
	})
}

/// Check every authored leg using a standing character, including gates and
/// collision geometry belonging to neighbouring streaming cells.
pub fn check_navigation(
	scene: &SceneData,
	plan: &mut GenerationPlan,
	terrain: &PreparedTerrainColliders,
) -> Result<Option<SceneNavigation>, String> {
	let nav = match bake(scene, terrain, plan) {
		Ok(nav) => nav,
		Err(message) => {
			if !plan.trails.is_empty() && message.contains("No selected floor has open space") {
				plan.blocked
					.push(format!("No walkable trail surface. {message}"));
			} else {
				plan.warnings
					.push(format!("Navigation needs manual review. {message}"));
			}
			return Ok(None);
		}
	};
	let agent = NavigationAgent {
		radius: 0.3,
		height: 1.8,
		max_step: 0.35,
		max_snap_distance: 0.6,
	};
	let closed = HashSet::new();
	let mut checks = 0;
	for trail in &plan.trails {
		let draft = read_trail_recipe(&trail.glb)?;
		for (i, pair) in draft.points.windows(2).enumerate() {
			checks += 1;
			if checks > 1024 {
				return Err("Review at most 1,024 trail legs in one navigation check".into());
			}
			if nav
				.mesh()
				.find_path(pair[0], pair[1], agent, &closed)?
				.is_none()
			{
				plan.blocked.push(format!(
					"{} has no walkable route along section {}. Review gates, slopes and clearance.",
					trail.drawing,
					i + 1
				));
				break;
			}
		}
	}
	Ok(Some(nav))
}
