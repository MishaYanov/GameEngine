//! Search a snapshot of the live world. A World Builder navigation bake may
//! be absent, stale after a hand edit, or made for a different character.
use super::{Budget, EditorSession, VisibilityProbe};
use glam::{IVec2, Vec2, Vec3, Vec3Swizzles};
use runtime::collision::{CollisionWorld, InteractionMatrix};
use std::{
	cmp::Reverse,
	collections::{BinaryHeap, HashMap},
};

// Search only a bounded neighbourhood of the player. Short steps let the
// controller probe terrain and turns without assuming one floor per column.
const STEP: f32 = 0.4;
const MAX_EXPANSIONS: usize = 8_192;
const NEIGHBOURS: [IVec2; 8] = [
	IVec2::NEG_Y,
	IVec2::X,
	IVec2::Y,
	IVec2::NEG_X,
	IVec2::new(1, -1),
	IVec2::ONE,
	IVec2::new(-1, 1),
	IVec2::NEG_ONE,
];

struct Node {
	position: Vec3,
	grid: IVec2,
	cost: u32,
	parent: Option<usize>,
}

fn node_height(y: f32) -> i32 {
	(y * 5.).round() as i32
}

impl Node {
	fn cell(&self) -> (IVec2, i32) {
		(self.grid, node_height(self.position.y))
	}
}

// Keep the corners. Following every intermediate point would make diagonal
// movement stutter when the camera is not aligned to the world axes.
fn corners(nodes: &[Node], mut index: usize) -> Vec<Vec2> {
	let mut reversed = Vec::new();
	let mut direction = IVec2::ZERO;
	while let Some(parent) = nodes[index].parent {
		let leg = nodes[index].grid - nodes[parent].grid;
		if direction != leg {
			reversed.push(nodes[index].position.xz());
			direction = leg;
		}
		index = parent;
	}
	reversed.reverse();
	reversed
}

pub(super) fn plan(
	sim: &EditorSession,
	roles: &[&str],
	range: f32,
	visible: Option<VisibilityProbe>,
	budget: &mut Budget,
) -> Result<Vec<Vec2>, String> {
	let world = sim.render_world().ok_or("No playable world.")?;
	let player = world
		.data()
		.local_player()
		.ok_or("No player in this scene.")?;
	let matrix = InteractionMatrix::compile(sim.project().physics_layers.as_ref())?;
	let collisions = CollisionWorld::with_matrix(world, matrix)?;
	let targets = roles
		.iter()
		.map(|role| {
			let key = world
				.binding_key(role)
				.ok_or_else(|| format!("Bind {role} in the scene."))?;
			let index = world
				.entity_index(key)
				.ok_or_else(|| format!("Missing {role}."))?;
			Ok((key, world.world_matrices()[index].w_axis.truncate()))
		})
		.collect::<Result<Vec<_>, String>>()?;
	let start = Node {
		position: player.transform.position.into(),
		grid: IVec2::ZERO,
		cost: 0,
		parent: None,
	};
	let mut best = HashMap::from([(start.cell(), 0)]);
	let mut nodes = vec![start];
	let mut queue = BinaryHeap::from([Reverse((0, 0))]);
	let mut expanded = 0;
	while let Some(Reverse((_, index))) = queue.pop() {
		budget.check()?;
		let node = &nodes[index];
		if best.get(&node.cell()) != Some(&index) {
			continue;
		}
		// A successful play action still decides the result. Reaching a point
		// on the other side of a wall never counts as reaching the objective.
		if targets.iter().any(|(key, target)| match visible {
			Some(probe) => {
				probe(world, &collisions, &player.key, key, node.position, range).is_some()
			}
			None => {
				node.position.xz().distance(target.xz()) <= range
					&& (node.position.y - target.y).abs() <= 1.5
			}
		}) {
			return Ok(corners(&nodes, index));
		}
		expanded += 1;
		if expanded > MAX_EXPANSIONS {
			return Err(
				"Walking search limit reached. Check clearances or verify this route with Replay."
					.into(),
			);
		}
		let (position, grid, cost) = (node.position, node.grid, node.cost);
		for delta in NEIGHBOURS {
			let next_grid = grid + delta;
			let next_cost = cost + if delta.x == 0 || delta.y == 0 { 10 } else { 14 };
			// Avoid repeated casts to a cell already reached on the same level.
			if best
				.get(&(next_grid, node_height(position.y)))
				.is_some_and(|&i| nodes[i].cost <= next_cost)
			{
				continue;
			}
			let Some(landing) = collisions.probe_character_step(
				world,
				&player.key,
				position.into(),
				(delta.as_vec2() * STEP).into(),
				&mut budget.candidates,
			)?
			else {
				continue;
			};
			let next = Node {
				position: landing.into(),
				grid: next_grid,
				cost: next_cost,
				parent: Some(index),
			};
			let cell = next.cell();
			if best.get(&cell).is_some_and(|&i| nodes[i].cost <= next_cost) {
				continue;
			}
			// Prefer the nearest reachable goal, even if another is enclosed.
			let distance = targets
				.iter()
				.map(|(_, p)| p.xz().distance(next.position.xz()))
				.fold(f32::INFINITY, f32::min);
			let remaining = (distance - range).max(0.);
			let score = next_cost.saturating_add((remaining * 10. / STEP) as u32);
			queue.push(Reverse((score, nodes.len())));
			best.insert(cell, nodes.len());
			nodes.push(next);
		}
	}
	Err("No supported walking path with a clear line of sight. Check the floor, obstacles and height.".into())
}
