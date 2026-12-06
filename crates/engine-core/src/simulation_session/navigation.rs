use crate::{
	EntityKey,
	npc_navigation::{NavigationAgent, NavigationDebug, NavigationPath, SceneNavigation},
	world::RuntimeWorld,
};
use std::collections::HashSet;

mod follow;
pub(super) use follow::{NavigationFollowerStep, NavigationFollowers};

pub(super) fn find_path(
	world: &RuntimeWorld,
	start: [f32; 3],
	destination: [f32; 3],
	agent: NavigationAgent,
) -> Result<Option<NavigationPath>, String> {
	let (navigation, closed) = scene_navigation(world)?;
	navigation
		.mesh()
		.find_path(start, destination, agent, &closed)
}

pub(super) fn debug(
	world: &RuntimeWorld,
	agent: NavigationAgent,
) -> Result<NavigationDebug, String> {
	let (navigation, closed) = scene_navigation(world)?;
	navigation.mesh().debug_geometry(agent, &closed)
}

fn scene_navigation(
	world: &RuntimeWorld,
) -> Result<(&SceneNavigation, HashSet<EntityKey>), String> {
	let scene = world.data();
	let navigation = scene
		.navigation
		.as_ref()
		.ok_or("The active scene has no baked navigation")?;
	Ok((navigation, closed_gates(world, navigation)))
}

fn closed_gates(world: &RuntimeWorld, navigation: &SceneNavigation) -> HashSet<EntityKey> {
	navigation
		.source()
		.gates
		.iter()
		.filter_map(|gate| {
			let entity = world
				.entity_index(&gate.entity)
				.map(|index| &world.data().entities[index]);
			gate.blocks(entity, entity.is_some_and(|object| object.active))
				.then(|| gate.entity.clone())
		})
		.collect()
}
