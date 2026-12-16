//! Baked, layered navigation for actors that walk and step through authored spaces.
//!
//! A walkable cell declares a continuous rectangular floor and its first solid
//! ceiling. Split a floor along obstacles, different overhead clearance or stair
//! treads before baking. Shared edges become portals, and entity-backed gates
//! can restrict an opening or close it at runtime. Movement remains with the
//! caller's character controller.

use crate::{Bounds3, EntityKey, scene_data::EntityData};
use glam::DVec2;
use serde::{Deserialize, Serialize};
use std::{
	cmp::Ordering,
	collections::{BTreeMap, BinaryHeap, HashSet},
	mem::size_of,
	sync::Arc,
};

mod floor_bake;
mod surface;
pub use floor_bake::{
	collision_floor_cells, collision_floor_cells_with_terrain, floor_cells_from_colliders,
};

pub const NAVIGATION_SCHEMA_VERSION: u32 = 1;
pub const MAX_NAVIGATION_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_NAVIGATION_CELLS: usize = 2_048;
pub const MAX_NAVIGATION_PORTALS: usize = 16_384;
pub const MAX_NAVIGATION_FOLLOWERS: usize = 16;
const MAX_FOLLOWER_GATE_ENTRIES: usize = 256;
const DEFAULT_ARRIVAL_RADIUS: f32 = 0.15;
const MAX_COORDINATE: f32 = 100_000.0;
const MAX_ID_BYTES: usize = 256;
const STATES_PER_CELL: usize = 3;
const UNRESTRICTED: usize = 0;
const MIN_FACE: usize = 1;
const MAX_FACE: usize = 2;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NavigationBake {
	pub schema_version: u32,
	pub cells: Vec<WalkableCell>,
	#[serde(default)]
	pub gates: Vec<NavigationGate>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub followers: Vec<NavigationFollower>,
}

/// Validated navigation stored in a scene. Clones share the source and its baked graph.
#[derive(Clone)]
pub struct SceneNavigation(Arc<SceneNavigationData>);

struct SceneNavigationData {
	source: NavigationBake,
	mesh: NavigationMesh,
	authored_bytes: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WalkableCell {
	pub id: EntityKey,
	/// Horizontal bounds, in XZ order.
	pub min: [f32; 2],
	pub max: [f32; 2],
	pub floor_y: f32,
	pub ceiling_y: f32,
	/// Counterclockwise XZ footprint on one plane. Legacy cells are flat rectangles.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub surface: Option<Vec<[f32; 3]>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NavigationGate {
	pub entity: EntityKey,
	pub cells: [EntityKey; 2],
	/// Optional interval along the shared edge. Use Z on an X seam or X on a Z seam.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub opening: Option<[f32; 2]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NavigationAgent {
	pub radius: f32,
	pub height: f32,
	pub max_step: f32,
	/// Maximum distance from an endpoint to its navigable projection.
	pub max_snap_distance: f32,
}

/// Use an existing Character Controller to move toward a destination object's
/// world origin. Place a marker at floor height for an exact destination.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NavigationFollower {
	pub actor: EntityKey,
	pub destination: EntityKey,
	#[serde(default = "arrival_radius")]
	pub arrival_radius: f32,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub patrol: Option<NavigationPatrol>,
}

impl NavigationFollower {
	pub(crate) fn validate_arrival(radius: f32) -> Result<(), String> {
		if !(0.03..=2.0).contains(&radius) {
			return Err("Navigation arrival radius must be between 0.03 and 2 metres".into());
		}
		Ok(())
	}
}

/// Shuttle between the initial ground position and a live destination.
/// A positive proximity radius pauses the patrol while a player is near.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NavigationPatrol {
	pub wait_seconds: f32,
	pub pause_distance: f32,
}

impl NavigationPatrol {
	pub fn validate(self) -> Result<(), String> {
		if !(0.0..=60.).contains(&self.wait_seconds) || !(0.0..=50.).contains(&self.pause_distance)
		{
			return Err(
				"Use a patrol wait of 0–60 seconds and a proximity distance of 0–50 m".into(),
			);
		}
		Ok(())
	}
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NavigationFollowerStatus {
	#[default]
	Waiting,
	Following,
	Arrived,
	Unreachable,
	MissingDestination,
	Suspended,
}

fn arrival_radius() -> f32 {
	DEFAULT_ARRIVAL_RADIUS
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NavigationPath {
	pub cells: Vec<EntityKey>,
	/// Inset centers and portals, including the projected start and destination.
	pub waypoints: Vec<[f32; 3]>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NavigationDebug {
	pub cells: Vec<NavigationDebugCell>,
	pub portals: Vec<NavigationDebugPortal>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NavigationDebugCell {
	pub id: EntityKey,
	pub corners: Vec<[f32; 3]>,
	pub fits: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NavigationDebugPortal {
	pub cells: [EntityKey; 2],
	/// Shared segment at the higher floor.
	pub edge: [[f32; 3]; 2],
	pub gate: Option<EntityKey>,
	pub state: NavigationPortalState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NavigationPortalState {
	Passable,
	Closed,
	InsufficientClearance,
}

pub struct NavigationMesh {
	cells: Vec<WalkableCell>,
	portals: Vec<Portal>,
	links: Vec<Vec<usize>>,
}

struct Portal {
	cells: [usize; 2],
	along: usize,
	edge: [[f32; 2]; 2],
	interval: [f32; 2],
	gate: Option<EntityKey>,
}

#[derive(Clone, Copy)]
struct Visit {
	state: usize,
	cost: f64,
}

impl NavigationBake {
	pub fn from_json(input: &str) -> Result<Self, String> {
		if input.len() > MAX_NAVIGATION_BYTES {
			return Err("Navigation asset exceeds 2 MiB".into());
		}
		serde_json::from_str(input).map_err(|error| format!("Invalid navigation asset: {error}"))
	}
}

impl SceneNavigation {
	pub fn new(mut source: NavigationBake) -> Result<Self, String> {
		let mesh = NavigationMesh::bake(&source)?;
		let wire_bytes = serde_json::to_vec(&source)
			.map_err(|error| format!("Could not encode navigation: {error}"))?
			.len();
		if wire_bytes > MAX_NAVIGATION_BYTES {
			return Err("Navigation asset exceeds 2 MiB".into());
		}
		source.cells.shrink_to_fit();
		source.gates.shrink_to_fit();
		source.followers.shrink_to_fit();
		// Charge the scene for compact JSON and the pretty writer's field and array indentation.
		let authored_bytes =
			wire_bytes + 256 * (source.cells.len() + source.gates.len() + source.followers.len());
		Ok(Self(Arc::new(SceneNavigationData {
			source,
			mesh,
			authored_bytes,
		})))
	}

	pub fn source(&self) -> &NavigationBake {
		&self.0.source
	}

	pub fn mesh(&self) -> &NavigationMesh {
		&self.0.mesh
	}

	/// Explicit authoring deletion removes incident links. Unrelated edits
	/// keep sharing the bake, including its validated mesh, with history.
	pub(crate) fn remove_object_references(
		&mut self,
		removed: &HashSet<EntityKey>,
	) -> Result<(), String> {
		let keep_follower = |f: &NavigationFollower| {
			!removed.contains(&f.actor) && !removed.contains(&f.destination)
		};
		let keep_gate = |g: &NavigationGate| !removed.contains(&g.entity);
		let source = self.source();
		if source.followers.iter().all(keep_follower) && source.gates.iter().all(keep_gate) {
			return Ok(());
		}
		let mut source = source.clone();
		source.followers.retain(keep_follower);
		source.gates.retain(keep_gate);
		*self = Self::new(source)?;
		Ok(())
	}

	pub(crate) fn authored_bytes(&self) -> usize {
		self.0.authored_bytes
	}

	pub(crate) fn retained_bytes(&self) -> usize {
		let mesh = self.mesh();
		let source = self.source();
		size_of::<SceneNavigationData>()
			+ source.cells.capacity() * size_of::<WalkableCell>()
			+ source.gates.capacity() * size_of::<NavigationGate>()
			+ source.followers.capacity() * size_of::<NavigationFollower>()
			+ mesh.cells.capacity() * size_of::<WalkableCell>()
			+ mesh.portals.capacity() * size_of::<Portal>()
			+ mesh.links.capacity() * size_of::<Vec<usize>>()
			+ mesh
				.links
				.iter()
				.map(|links| links.capacity() * size_of::<usize>())
				.sum::<usize>()
			+ source
				.cells
				.iter()
				.map(|cell| {
					2 * (cell.id.as_str().len()
						+ cell
							.surface
							.as_ref()
							.map_or(0, |points| points.capacity() * size_of::<[f32; 3]>()))
				})
				.sum::<usize>()
			+ source
				.gates
				.iter()
				.map(|gate| {
					gate.cells
						.iter()
						.map(|key| key.as_str().len())
						.sum::<usize>() + 2 * gate.entity.as_str().len()
				})
				.sum::<usize>()
			+ source
				.followers
				.iter()
				.map(|follower| follower.actor.as_str().len() + follower.destination.as_str().len())
				.sum::<usize>()
	}

	pub(crate) fn validate_follower_objects(&self, scene: &crate::SceneData) -> Result<(), String> {
		if self.source().followers.is_empty() {
			return Ok(());
		}
		let entities: std::collections::HashMap<_, _> = scene
			.entities
			.iter()
			.map(|entity| (&entity.key, entity))
			.collect();
		for follower in &self.source().followers {
			let available = entities.get(&follower.actor).is_some_and(|actor| {
				actor.character_controller.as_ref().is_some_and(|motor| {
					motor.enabled
						&& motor.settings.walk_speed > 0.0
						&& crate::character_controller::validate_character_body(
							actor,
							&motor.settings,
						)
						.is_ok()
				}) && follower_body(actor).is_some()
			});
			if !available {
				return Err(format!(
					"Navigation follower {:?} requires a mobile Character Controller and a supported box",
					follower.actor.as_str()
				));
			}
			if !entities.contains_key(&follower.destination) {
				return Err(format!(
					"Navigation destination {:?} needs an object in this scene",
					follower.destination.as_str()
				));
			}
		}
		Ok(())
	}
}

impl std::fmt::Debug for SceneNavigation {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		self.source().fmt(f)
	}
}

impl PartialEq for SceneNavigation {
	fn eq(&self, other: &Self) -> bool {
		Arc::ptr_eq(&self.0, &other.0) || self.source() == other.source()
	}
}

impl Serialize for SceneNavigation {
	fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
		self.source().serialize(serializer)
	}
}

impl<'de> Deserialize<'de> for SceneNavigation {
	fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
		Self::new(NavigationBake::deserialize(deserializer)?).map_err(serde::de::Error::custom)
	}
}

impl NavigationAgent {
	fn validate(self) -> Result<(), String> {
		if !(0.01..=16.0).contains(&self.radius)
			|| !(0.05..=32.0).contains(&self.height)
			|| !(0.0..=8.0).contains(&self.max_step)
			|| !(0.0..=32.0).contains(&self.max_snap_distance)
		{
			return Err(
				"Navigation agent dimensions or snap distance are outside their limits".into(),
			);
		}
		Ok(())
	}
}

impl NavigationGate {
	/// Missing objects and invalid colliders fail closed. An authored gate opens
	/// when gameplay disables its collision or the effective object is inactive.
	pub fn blocks(&self, object: Option<&EntityData>, effectively_active: bool) -> bool {
		object.is_none_or(|entity| {
			entity.key != self.entity
				|| entity
					.collider
					.as_ref()
					.is_none_or(|collider| collider.interaction().sensor)
				|| (effectively_active && entity.collision_enabled)
		})
	}
}

impl Default for NavigationAgent {
	fn default() -> Self {
		Self {
			radius: 0.32,
			height: 1.8,
			max_step: 0.36,
			max_snap_distance: 0.7,
		}
	}
}

impl NavigationPath {
	pub fn debug_segments(&self) -> impl Iterator<Item = [[f32; 3]; 2]> + '_ {
		self.waypoints.windows(2).map(|pair| [pair[0], pair[1]])
	}
}

impl NavigationMesh {
	pub fn bake(source: &NavigationBake) -> Result<Self, String> {
		if source.schema_version != NAVIGATION_SCHEMA_VERSION {
			return Err("Unsupported navigation schema version".into());
		}
		if source.cells.is_empty() || source.cells.len() > MAX_NAVIGATION_CELLS {
			return Err(format!(
				"Navigation requires 1–{MAX_NAVIGATION_CELLS} cells"
			));
		}
		if source.gates.len() > MAX_NAVIGATION_PORTALS {
			return Err("Navigation gate count exceeds the portal budget".into());
		}
		validate_followers(source)?;
		let mut cells = source.cells.clone();
		cells.sort_unstable_by(|left, right| left.id.as_str().cmp(right.id.as_str()));
		let mut by_id = BTreeMap::new();
		for (index, cell) in cells.iter().enumerate() {
			cell.validate()?;
			if by_id.insert(cell.id.as_str(), index).is_some() {
				return Err(format!("Duplicate navigation cell {:?}", cell.id.as_str()));
			}
		}
		let mut gates = index_gates(source, &by_id)?;
		let mut mesh = Self {
			links: vec![Vec::new(); cells.len()],
			cells,
			portals: Vec::new(),
		};
		for left in 0..mesh.cells.len() {
			for right in left + 1..mesh.cells.len() {
				mesh.join([left, right], &mut gates)?;
			}
		}
		if let Some(gate) = gates.values().next() {
			return Err(format!(
				"Navigation gate {:?} must lie on a shared walkable edge",
				gate.entity.as_str()
			));
		}
		Ok(mesh)
	}

	/// Find a deterministic path through cells with enough width, height and step
	/// clearance. Unreachable or unsnappable endpoints return `Ok(None)`.
	pub fn find_path(
		&self,
		start: [f32; 3],
		goal: [f32; 3],
		agent: NavigationAgent,
		closed_gates: &HashSet<EntityKey>,
	) -> Result<Option<NavigationPath>, String> {
		agent.validate()?;
		if !start.into_iter().chain(goal).all(valid_coordinate) {
			return Err("Navigation endpoints must be finite and inside the world limit".into());
		}
		let Some((start_cell, start_point)) = self.project(start, agent) else {
			return Ok(None);
		};
		let Some((goal_cell, goal_point)) = self.project(goal, agent) else {
			return Ok(None);
		};
		let Some(edges) = self.search(start_cell, goal_cell, agent, closed_gates) else {
			return Ok(None);
		};
		let mut cell = start_cell;
		let mut path = NavigationPath {
			cells: Vec::with_capacity(edges.len() + 1),
			waypoints: Vec::with_capacity(edges.len() * 2 + 2),
		};
		path.cells.push(self.cells[cell].id.clone());
		path.waypoints.push(start_point);
		for edge in edges {
			let portal = &self.portals[edge];
			let next = portal.other(cell);
			for index in [cell, next] {
				let waypoint = portal.waypoint(&self.cells[index], agent.radius);
				if path.waypoints.last() != Some(&waypoint) {
					path.waypoints.push(waypoint);
				}
			}
			path.cells.push(self.cells[next].id.clone());
			cell = next;
		}
		if path.waypoints.last() != Some(&goal_point) {
			path.waypoints.push(goal_point);
		}
		Ok(Some(path))
	}

	/// Provide scene-space geometry and the reason each portal is unavailable.
	pub fn debug_geometry(
		&self,
		agent: NavigationAgent,
		closed_gates: &HashSet<EntityKey>,
	) -> Result<NavigationDebug, String> {
		agent.validate()?;
		let cells = self
			.cells
			.iter()
			.map(|cell| NavigationDebugCell {
				id: cell.id.clone(),
				corners: cell
					.surface
					.clone()
					.unwrap_or_else(|| cell.rectangle().to_vec()),
				fits: cell.fits_endpoint(agent),
			})
			.collect();
		let portals = self
			.portals
			.iter()
			.map(|portal| {
				let [left, right] = portal.cells.map(|index| &self.cells[index]);
				NavigationDebugPortal {
					cells: [left.id.clone(), right.id.clone()],
					edge: portal.interval.map(|value| {
						let point = portal.point(left, value);
						[
							point[0],
							point[1].max(right.height_at(surface::xz(point))),
							point[2],
						]
					}),
					gate: portal.gate.clone(),
					state: portal.state([left, right], agent, closed_gates),
				}
			})
			.collect();
		Ok(NavigationDebug { cells, portals })
	}

	fn join(
		&mut self,
		indices: [usize; 2],
		gates: &mut BTreeMap<[usize; 2], &NavigationGate>,
	) -> Result<(), String> {
		let [left, right] = indices.map(|index| &self.cells[index]);
		// Reject separated footprints before testing polygon pairs. Keep near seams
		// eligible for the same tolerance as the exact shared-edge test.
		if !left.near_bounds(right.min, right.max, surface::POSITION_EPSILON) {
			return Ok(());
		}
		if left.overlaps_volume(right) {
			return Err(format!(
				"Walkable cells {:?} and {:?} overlap in the same clearance volume",
				left.id.as_str(),
				right.id.as_str()
			));
		}
		// Stacked edges connect only when both clearance volumes share headroom.
		if left.floor_y.max(right.floor_y) >= left.ceiling_y.min(right.ceiling_y) {
			return Ok(());
		}
		let Some(mut portal) = Portal::shared_edge(indices, left, right) else {
			return Ok(());
		};
		if portal.interval.into_iter().all(|value| {
			portal.point(left, value)[1].max(portal.point(right, value)[1])
				>= left.ceiling_y.min(right.ceiling_y)
		}) {
			return Ok(());
		}
		if let Some(gate) = gates.remove(&indices) {
			if let Some([low, high]) = gate.opening {
				if !(portal.interval[0] <= low && low < high && high <= portal.interval[1]) {
					return Err(format!(
						"Navigation opening for {:?} is outside its shared edge",
						gate.entity.as_str()
					));
				}
				portal.interval = [low, high];
			}
			portal.gate = Some(gate.entity.clone());
		}
		if self.portals.len() == MAX_NAVIGATION_PORTALS {
			return Err("Navigation bake exceeds its portal budget".into());
		}
		for index in indices {
			self.links[index].push(self.portals.len());
		}
		self.portals.push(portal);
		Ok(())
	}

	fn project(&self, point: [f32; 3], agent: NavigationAgent) -> Option<(usize, [f32; 3])> {
		let horizontal = [point[0], point[2]];
		let snap = f64::from(agent.max_snap_distance);
		let max_distance = snap.powi(2);
		self.cells
			.iter()
			.enumerate()
			.filter_map(|(index, cell)| {
				if !cell.near_bounds(horizontal, horizontal, snap) || !cell.fits_endpoint(agent) {
					return None;
				}
				let projected = cell.inset_point(point, agent.radius)?;
				let distance = squared_distance(point, projected);
				(distance <= max_distance).then_some((distance, index, projected))
			})
			.min_by(|left, right| left.0.total_cmp(&right.0).then(left.1.cmp(&right.1)))
			.map(|(_, index, projected)| (index, projected))
	}

	fn search(
		&self,
		start: usize,
		goal: usize,
		agent: NavigationAgent,
		closed_gates: &HashSet<EntityKey>,
	) -> Option<Vec<usize>> {
		let start_state = start * STATES_PER_CELL;
		let mut queue = BinaryHeap::from([Visit {
			state: start_state,
			cost: 0.0,
		}]);
		let mut costs = vec![f64::INFINITY; self.cells.len() * STATES_PER_CELL];
		let mut previous = vec![None; costs.len()];
		costs[start_state] = 0.0;
		while let Some(Visit { state, cost }) = queue.pop() {
			let cell = state / STATES_PER_CELL;
			if cell == goal {
				let mut edges = Vec::new();
				let mut current = state;
				while let Some((prior, edge)) = previous[current] {
					edges.push(edge);
					current = prior;
				}
				edges.reverse();
				return Some(edges);
			}
			if cost > costs[state] {
				continue;
			}
			let base = &self.cells[cell];
			for &edge in &self.links[cell] {
				let portal = &self.portals[edge];
				// Enter and leave a narrow tread through opposite faces. The
				// transverse width test below rules out perpendicular edges.
				if state % STATES_PER_CELL != UNRESTRICTED
					&& state % STATES_PER_CELL == portal.face(base)
				{
					continue;
				}
				let next = portal.other(cell);
				let target = &self.cells[next];
				if portal.state([base, target], agent, closed_gates)
					!= NavigationPortalState::Passable
				{
					continue;
				}
				let threshold =
					f64::midpoint(f64::from(portal.interval[0]), f64::from(portal.interval[1]))
						as f32;
				let entry = portal.point(base, threshold);
				let exit = portal.point(target, threshold);
				let score = cost
					+ squared_distance(base.center(), entry).sqrt()
					+ squared_distance(exit, target.center()).sqrt()
					+ (entry[1] - exit[1]).abs() as f64;
				// Only a narrow rectangular tread restricts the next exit face.
				// Polygon portals always return UNRESTRICTED, even without an inset.
				let face = if target.surface.is_some() || target.fits_endpoint(agent) {
					UNRESTRICTED
				} else {
					portal.face(target)
				};
				let next_state = next * STATES_PER_CELL + face;
				if score < costs[next_state] {
					costs[next_state] = score;
					previous[next_state] = Some((state, edge));
					queue.push(Visit {
						state: next_state,
						cost: score,
					});
				}
			}
		}
		None
	}
}

fn validate_followers(source: &NavigationBake) -> Result<(), String> {
	if source.followers.len() > MAX_NAVIGATION_FOLLOWERS {
		return Err(format!(
			"Navigation supports at most {MAX_NAVIGATION_FOLLOWERS} followers"
		));
	}
	if !source.followers.is_empty() && source.gates.len() > MAX_FOLLOWER_GATE_ENTRIES {
		return Err(format!(
			"A navigation follower scene allows up to {MAX_FOLLOWER_GATE_ENTRIES} live gate entries"
		));
	}
	let mut actors = HashSet::new();
	for follower in &source.followers {
		validate_id(&follower.actor)?;
		validate_id(&follower.destination)?;
		if follower.actor == follower.destination || !actors.insert(&follower.actor) {
			return Err("Each navigation follower needs a distinct actor and a different destination object".into());
		}
		NavigationFollower::validate_arrival(follower.arrival_radius)?;
		if let Some(patrol) = follower.patrol {
			patrol.validate()?;
		}
	}
	Ok(())
}

/// Agent extents come from the upright controller's axis-aligned body. The
/// greater horizontal half-extent fits every aisle or rectangular portal.
pub(crate) fn follower_body(entity: &EntityData) -> Option<(NavigationAgent, [f32; 3])> {
	use crate::scene_data::ColliderData;
	let controller = entity
		.character_controller
		.as_ref()
		.filter(|motor| motor.enabled)?;
	let ColliderData::Box {
		half_extents,
		offset,
		..
	} = entity.collider.as_ref()?
	else {
		return None;
	};
	let agent = NavigationAgent {
		radius: half_extents[0].max(half_extents[2]) + 0.001,
		height: 2.0 * half_extents[1],
		max_step: controller.settings.step_height,
		max_snap_distance: NavigationAgent::default().max_snap_distance,
	};
	agent.validate().ok()?;
	Some((agent, [offset[0], offset[1] - half_extents[1], offset[2]]))
}

impl WalkableCell {
	fn validate(&self) -> Result<(), String> {
		validate_id(&self.id)?;
		if !self
			.min
			.into_iter()
			.chain(self.max)
			.chain([self.floor_y, self.ceiling_y])
			.all(valid_coordinate)
			|| !(self.min[0] < self.max[0]
				&& self.min[1] < self.max[1]
				&& self.floor_y < self.ceiling_y)
		{
			return Err(format!(
				"Invalid walkable cell dimensions for {:?}",
				self.id.as_str()
			));
		}
		if let Some(points) = &self.surface {
			let bounds = Bounds3::from_points(points.iter().copied())?
				.ok_or("Navigation surface is empty")?;
			let [min_x, low, min_z] = bounds.min();
			let [max_x, high, max_z] = bounds.max();
			if self.min != [min_x, min_z]
				|| self.max != [max_x, max_z]
				|| self.floor_y != low
				|| self.ceiling_y <= high
				|| !surface::valid_outline(points)
			{
				return Err(format!(
					"Navigation cell {:?} requires a convex planar footprint with clearance",
					self.id.as_str()
				));
			}
		}
		Ok(())
	}

	/// The footprint or any of its insets can only be as close as its XZ bounds.
	fn near_bounds(&self, min: [f32; 2], max: [f32; 2], gap: f64) -> bool {
		(0..2).all(|axis| {
			f64::from(self.min[axis]) - f64::from(max[axis]) <= gap
				&& f64::from(min[axis]) - f64::from(self.max[axis]) <= gap
		})
	}

	fn overlaps_volume(&self, other: &Self) -> bool {
		(0..2).all(|axis| self.min[axis].max(other.min[axis]) < self.max[axis].min(other.max[axis]))
			&& self.floor_y.max(other.floor_y) < self.ceiling_y.min(other.ceiling_y)
			&& self.overlaps_footprint(other)
	}

	fn overlaps_footprint(&self, other: &Self) -> bool {
		self.surface.is_none() && other.surface.is_none()
			|| surface::overlap(
				self.surface.as_deref().unwrap_or(&self.rectangle()),
				other.surface.as_deref().unwrap_or(&other.rectangle()),
			)
	}

	fn rectangle(&self) -> [[f32; 3]; 4] {
		let [[left, near], [right, far]] = [self.min, self.max];
		[
			[left, self.floor_y, near],
			[right, self.floor_y, near],
			[right, self.floor_y, far],
			[left, self.floor_y, far],
		]
	}

	fn height_at(&self, point: DVec2) -> f32 {
		self.surface
			.as_ref()
			.map_or(self.floor_y, |points| surface::height(points, point))
	}

	fn highest_floor(&self) -> f32 {
		self.surface.as_ref().map_or(self.floor_y, |points| {
			points
				.iter()
				.fold(self.floor_y, |high, point| high.max(point[1]))
		})
	}

	fn fits_endpoint(&self, agent: NavigationAgent) -> bool {
		if f64::from(self.ceiling_y) - f64::from(self.highest_floor()) < f64::from(agent.height) {
			return false;
		}
		match &self.surface {
			Some(points) => {
				surface::inset(points, surface::xz(self.center()), f64::from(agent.radius))
					.is_some()
			}
			None => (0..2).all(|axis| self.fits_width(axis, agent.radius)),
		}
	}

	fn fits_width(&self, axis: usize, radius: f32) -> bool {
		f64::from(self.max[axis]) - f64::from(self.min[axis]) >= f64::from(radius) * 2.0
	}

	fn center(&self) -> [f32; 3] {
		let horizontal = self.surface.as_ref().map(|points| {
			points.iter().copied().map(surface::xz).sum::<DVec2>() / points.len() as f64
		});
		let [x, z] = horizontal.map_or_else(
			|| {
				[
					self.min[0].midpoint(self.max[0]),
					self.min[1].midpoint(self.max[1]),
				]
			},
			|point| point.as_vec2().to_array(),
		);
		[x, self.height_at(DVec2::new(f64::from(x), f64::from(z))), z]
	}

	fn inset_point(&self, mut point: [f32; 3], radius: f32) -> Option<[f32; 3]> {
		if let Some(points) = &self.surface {
			let horizontal = surface::inset(points, surface::xz(point), f64::from(radius))?;
			return Some([
				horizontal.x as f32,
				self.height_at(horizontal),
				horizontal.y as f32,
			]);
		}
		for (axis, world_axis) in [0, 2].into_iter().enumerate() {
			let low = f64::from(self.min[axis]) + f64::from(radius);
			let high = f64::from(self.max[axis]) - f64::from(radius);
			point[world_axis] = if low <= high {
				f64::from(point[world_axis]).clamp(low, high) as f32
			} else {
				self.min[axis].midpoint(self.max[axis])
			};
		}
		point[1] = self.floor_y;
		Some(point)
	}
}

impl Portal {
	fn shared_edge(cells: [usize; 2], left: &WalkableCell, right: &WalkableCell) -> Option<Self> {
		if left.surface.is_some() || right.surface.is_some() {
			let mut edge = surface::shared_edge(
				left.surface.as_deref().unwrap_or(&left.rectangle()),
				right.surface.as_deref().unwrap_or(&right.rectangle()),
			)?;
			let along =
				usize::from((edge[1][1] - edge[0][1]).abs() > (edge[1][0] - edge[0][0]).abs());
			if edge[0][along] > edge[1][along] {
				edge.swap(0, 1);
			}
			return Some(Self {
				cells,
				along,
				edge,
				interval: edge.map(|point| point[along]),
				gate: None,
			});
		}
		for axis in 0..2 {
			let coordinate = if left.max[axis] == right.min[axis] {
				left.max[axis]
			} else if right.max[axis] == left.min[axis] {
				right.max[axis]
			} else {
				continue;
			};
			let other = 1 - axis;
			let low = left.min[other].max(right.min[other]);
			let high = left.max[other].min(right.max[other]);
			if low < high {
				let edge = if axis == 0 {
					[[coordinate, low], [coordinate, high]]
				} else {
					[[low, coordinate], [high, coordinate]]
				};
				return Some(Self {
					cells,
					along: other,
					edge,
					interval: [low, high],
					gate: None,
				});
			}
		}
		None
	}

	fn other(&self, cell: usize) -> usize {
		if self.cells[0] == cell {
			self.cells[1]
		} else {
			self.cells[0]
		}
	}

	fn horizontal(&self, along_edge: f32) -> DVec2 {
		let [start, end] = self
			.edge
			.map(|point| DVec2::from_array(point.map(f64::from)));
		let ratio =
			(f64::from(along_edge) - start[self.along]) / (end[self.along] - start[self.along]);
		let mut result = start.lerp(end, ratio);
		result[self.along] = f64::from(along_edge);
		result
	}

	fn point(&self, cell: &WalkableCell, along_edge: f32) -> [f32; 3] {
		let horizontal = self.horizontal(along_edge);
		[
			horizontal.x as f32,
			cell.height_at(horizontal),
			horizontal.y as f32,
		]
	}

	fn face(&self, cell: &WalkableCell) -> usize {
		let normal = 1 - self.along;
		if cell.surface.is_some() || self.edge[0][normal] != self.edge[1][normal] {
			UNRESTRICTED
		} else if self.edge[0][normal] == cell.min[normal] {
			MIN_FACE
		} else {
			MAX_FACE
		}
	}

	fn waypoint(&self, cell: &WalkableCell, radius: f32) -> [f32; 3] {
		let center = self.interval[0].midpoint(self.interval[1]);
		let point = self.point(cell, center);
		if cell.surface.is_some() {
			point
		} else {
			cell.inset_point(point, radius)
				.expect("rectangle inset always exists")
		}
	}

	fn state(
		&self,
		[left, right]: [&WalkableCell; 2],
		agent: NavigationAgent,
		closed_gates: &HashSet<EntityKey>,
	) -> NavigationPortalState {
		let horizontal = self.interval.map(|value| self.horizontal(value));
		let center = (horizontal[0] + horizontal[1]) * 0.5;
		let radius = f64::from(agent.radius);
		let fits = |cell: &WalkableCell| {
			cell.surface.as_ref().map_or_else(
				|| cell.fits_width(self.along, agent.radius),
				|points| {
					cell.ceiling_y - cell.highest_floor() >= agent.height
						&& surface::fits_edge(points, center, horizontal, radius)
				},
			)
		};
		if horizontal[0].distance(horizontal[1]) < 2.0 * radius
			|| !fits(left)
			|| !fits(right)
			|| horizontal.into_iter().any(|point| {
				let left_y = f64::from(left.height_at(point));
				let right_y = f64::from(right.height_at(point));
				f64::from(left.ceiling_y.min(right.ceiling_y)) - left_y.max(right_y)
					< f64::from(agent.height)
					|| (left_y - right_y).abs() > f64::from(agent.max_step) + 1.0e-6
			}) {
			NavigationPortalState::InsufficientClearance
		} else if self
			.gate
			.as_ref()
			.is_some_and(|key| closed_gates.contains(key))
		{
			NavigationPortalState::Closed
		} else {
			NavigationPortalState::Passable
		}
	}
}

impl Ord for Visit {
	fn cmp(&self, other: &Self) -> Ordering {
		other
			.cost
			.total_cmp(&self.cost)
			.then(other.state.cmp(&self.state))
	}
}

impl PartialOrd for Visit {
	fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
		Some(self.cmp(other))
	}
}

impl PartialEq for Visit {
	fn eq(&self, other: &Self) -> bool {
		self.cmp(other) == Ordering::Equal
	}
}

impl Eq for Visit {}

fn index_gates<'a>(
	source: &'a NavigationBake,
	by_id: &BTreeMap<&str, usize>,
) -> Result<BTreeMap<[usize; 2], &'a NavigationGate>, String> {
	let mut gates = BTreeMap::new();
	for gate in &source.gates {
		validate_id(&gate.entity)?;
		let [left, right] = gate
			.cells
			.each_ref()
			.map(|cell| by_id.get(cell.as_str()).copied());
		let [Some(left), Some(right)] = [left, right] else {
			return Err(format!(
				"Navigation gate {:?} references an unknown cell",
				gate.entity.as_str()
			));
		};
		if left == right
			|| gates
				.insert([left.min(right), left.max(right)], gate)
				.is_some()
		{
			return Err("A navigation gate needs two distinct cells and one entry per edge".into());
		}
	}
	Ok(gates)
}

fn validate_id(id: &EntityKey) -> Result<(), String> {
	if id.as_str().len() > MAX_ID_BYTES || id.as_str().chars().any(char::is_control) {
		return Err(
			"Navigation IDs must be at most 256 bytes and contain no control characters".into(),
		);
	}
	id.validate()
}

pub(crate) fn valid_coordinate(value: f32) -> bool {
	value.is_finite() && value.abs() <= MAX_COORDINATE
}

fn squared_distance(left: [f32; 3], right: [f32; 3]) -> f64 {
	left.into_iter()
		.zip(right)
		.map(|(a, b)| (f64::from(a) - f64::from(b)).powi(2))
		.sum()
}
