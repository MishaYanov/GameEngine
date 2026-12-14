//! Build a repeatable, ground-following ribbon and keep the authored points in its model.

use super::{
	EditorSession,
	foliage::{FoliageDraft, FoliageOperation, Ground},
};
use crate::{
	EntityKey, asset_catalog::PersistentAsset, scene_catalog::SceneId, scene_data::EntityData,
	world::PreparedTerrainColliders,
};
use glam::Vec2;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashSet;

const MAX_POINTS: usize = 128;
const MAX_SAMPLES: usize = 1024;
const MAX_SEARCH_OBJECTS: usize = 180_000;
const TRAIL_DIRECTORY: &str = "models/authored-trails/";
const CLEARANCE_QUERY_BUDGET: usize = 16_000_000;
const SURFACE_OFFSET_METRES: f32 = 0.045;
pub const MAX_TRAIL_BYTES: usize = 512 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct TrailDraft {
	pub world_id: SceneId,
	pub object_key: Option<EntityKey>,
	pub name: String,
	pub points: Vec<[f32; 3]>,
	pub width_metres: f32,
	pub foliage_clearance_metres: f32,
}

#[derive(Debug, Serialize)]
pub struct TrailPlan {
	pub points: Vec<[f32; 3]>,
	pub length_metres: f32,
	pub foliage_in_clearance: usize,
	#[serde(skip)]
	edges: Vec<TrailSample>,
}

#[derive(Clone, Copy, Debug)]
struct TrailSample {
	left: [f32; 3],
	right: [f32; 3],
	u: f32,
}

impl TrailDraft {
	pub fn validate(&self) -> Result<(), String> {
		if self.name.trim().is_empty()
			|| self.name.len() > 120
			|| self.name.chars().any(char::is_control)
		{
			return Err("Name the trail using 1–120 bytes and no control characters".into());
		}
		if !(2..=MAX_POINTS).contains(&self.points.len())
			|| self
			.points
			.iter()
			.flatten()
			.any(|value| !value.is_finite() || value.abs() > 1_000_000.0)
		{
			return Err("A trail requires 2–128 finite world-space points".into());
		}
		if !(0.25..=40.0).contains(&self.width_metres)
			|| !(0.0..=100.0).contains(&self.foliage_clearance_metres)
		{
			return Err("Use a width of 0.25–40 m and clearance of 0–100 m".into());
		}
		if self
			.points
			.windows(2)
			.any(|pair| xz(pair[0]).distance(xz(pair[1])) < 0.5)
		{
			return Err("Keep successive trail points at least 0.5 m apart".into());
		}
		Ok(())
	}

	pub fn is_clearance_point(&self, point: [f32; 3]) -> bool {
		let pt = xz(point);
		let radius_squared = (self.width_metres / 2.0 + self.foliage_clearance_metres).powi(2);
		self.points.windows(2).any(|pair| {
			let start = xz(pair[0]);
			let edge = xz(pair[1]) - start;
			let along = ((pt - start).dot(edge) / edge.length_squared()).clamp(0.0, 1.0);
			pt.distance_squared(start + along * edge) <= radius_squared
		})
	}
}

impl EditorSession {
	pub fn preview_world_trail(
		&self,
		expected_revision: u64,
		draft: &TrailDraft,
	) -> Result<TrailPlan, String> {
		self.check_trail_scope(expected_revision, draft)?;
		let points: Vec<_> = draft.points.iter().copied().map(xz).collect();
		let (min, max) = points.iter().fold(
			(Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY)),
			|(min, max), &point| (min.min(point), max.max(point)),
		);
		let margin = draft.width_metres + draft.foliage_clearance_metres;
		let min = min - Vec2::splat(margin);
		let max = max + Vec2::splat(margin);
		let regions: Vec<_> = self
			.project()
			.world_regions
			.iter()
			.filter(|cell| {
				cell.world == draft.world_id
					&& cell.bounds.max[0] >= min.x
					&& cell.bounds.min[0] <= max.x
					&& cell.bounds.max[2] >= min.y
					&& cell.bounds.min[2] <= max.y
			})
			.collect();
		if regions.len() > 32 {
			return Err("Split the trail into sections covering at most 32 cells".into());
		}
		let probe = FoliageDraft {
			scene_id: draft.world_id.clone(),
			center_xz: ((min + max) * 0.5).to_array(),
			radius_metres: ((max - min) * 0.5).max_element(),
			surface: Default::default(),
			operation: FoliageOperation::Erase,
		};
		let terrain = self.prepare_terrain_colliders(&draft.world_id, &self.data)?;
		let mut ground = Ground::new(&self.data, &probe, &terrain)?;
		let mut clearance = count_clearance(draft, &self.data)?;
		let mut inspected = self.data.entities.len();
		for region in &regions {
			let scene = self.scene_document(&region.scene)?;
			inspected = inspected.saturating_add(scene.entities.len());
			if inspected > MAX_SEARCH_OBJECTS
				|| inspected.saturating_mul(points.len()) > CLEARANCE_QUERY_BUDGET
			{
				return Err("Trail crosses too many objects. Preview a smaller section".into());
			}
			ground.extend(&scene, &probe, &PreparedTerrainColliders::default())?;
			clearance += count_clearance(draft, &scene)?;
		}
		let mut plan = ribbon(draft, &points, |p| {
			ground
				.highest(p.to_array(), probe.surface, None)?
				.ok_or_else(|| format!("No solid trail surface near X {:.1}, Z {:.1}", p.x, p.y))
		})?;
		plan.foliage_in_clearance = clearance;
		Ok(plan)
	}

	pub fn check_trail_scope(
		&self,
		expected_revision: u64,
		draft: &TrailDraft,
	) -> Result<(), String> {
		self.require_edit()?;
		self.require_no_transaction()?;
		if self.revision() != expected_revision || self.active_scene_id() != &draft.world_id {
			return Err("Open the persistent world and refresh the trail preview".into());
		}
		if self
			.project()
			.world_regions
			.iter()
			.any(|cell| cell.scene == draft.world_id)
		{
			return Err("Trails belong to the persistent world scene".into());
		}
		draft.validate()?;
		if let Some(key) = &draft.object_key
			&& !self
			.data
			.entities
			.iter()
			.any(|entity| &entity.key == key && is_trail_path(&entity.model_path))
		{
			return Err("The authored trail is no longer in this world".into());
		}
		Ok(())
	}

	pub(crate) fn apply_world_trail(
		&mut self,
		expected_revision: u64,
		draft: &TrailDraft,
		asset: &PersistentAsset,
	) -> Result<(), String> {
		self.check_trail_scope(expected_revision, draft)?;
		if !is_trail_path(&asset.path) || asset.meshes.is_empty() {
			return Err("The prepared trail model is invalid".into());
		}
		let mut next = (*self.data).clone();
		let (key, label) = if let Some(key) = &draft.object_key {
			let entity = next
				.entities
				.iter_mut()
				.find(|entity| &entity.key == key)
				.ok_or("The trail object was removed")?;
			entity.name = draft.name.trim().into();
			entity.model_path.clone_from(&asset.path);
			entity.asset_id = Some(asset.id.clone());
			entity.mesh_index = Some(0);
			entity.mesh_id = None;
			(key.clone(), "Update trail")
		} else {
			let retained = self.retained_entity_keys();
			let key = generate_key(&retained);
			let mut entity = EntityData::new(key.clone(), draft.name.trim(), asset.path.clone())
				.with_asset_id(Some(asset.id.clone()))
				.with_mesh_index(Some(0));
			entity.collision_enabled = false;
			next.entities.push(entity);
			(key, "Create trail")
		};
		self.commit(next, vec![key], label)
	}
}

pub fn is_trail_path(path: &str) -> bool {
	path.strip_prefix(TRAIL_DIRECTORY)
		.and_then(|name| name.strip_suffix(".glb"))
		.is_some_and(|hash| hash.len() == 64 && hash.bytes().all(|ch| ch.is_ascii_hexdigit()))
}

fn generate_key(retained: &HashSet<EntityKey>) -> EntityKey {
	loop {
		let key = EntityKey::generate();
		if !retained.contains(&key) {
			return key;
		}
	}
}

fn count_clearance(draft: &TrailDraft, scene: &crate::SceneData) -> Result<usize, String> {
	if !scene
		.entities
		.iter()
		.any(|entity| entity.foliage_instance.is_some())
	{
		return Ok(0);
	}
	Ok(scene
		.entities
		.iter()
		.zip(scene.world_matrices()?)
		.filter(|(entity, matrix)| {
			entity.foliage_instance.is_some()
				&& draft.is_clearance_point(matrix.w_axis.truncate().to_array())
		})
		.count())
}

fn xz([x, _, z]: [f32; 3]) -> Vec2 {
	Vec2::new(x, z)
}

pub(super) fn ribbon(
	draft: &TrailDraft,
	points: &[Vec2],
	mut ground: impl FnMut(Vec2) -> Result<f32, String>,
) -> Result<TrailPlan, String> {
	let segment_steps: Vec<_> = points
		.windows(2)
		.map(|pair| (pair[1].distance(pair[0]) / 2.0).ceil() as usize)
		.collect();
	if segment_steps.iter().sum::<usize>() >= MAX_SAMPLES {
		return Err("Split trails longer than about 2 km into separate sections".into());
	}
	let normals: Vec<_> = points
		.windows(2)
		.map(|pair| {
			let tangent = (pair[1] - pair[0]).normalize();
			Vec2::new(-tangent.y, tangent.x)
		})
		.collect();
	let mut plan = TrailPlan {
		points: Vec::new(),
		length_metres: 0.0,
		foliage_in_clearance: 0,
		edges: Vec::new(),
	};
	for (index, pair) in points.windows(2).enumerate() {
		let (start, end) = (pair[0], pair[1]);
		let normal = normals[index];
		let steps = segment_steps[index];
		let distance = start.distance(end);
		for step in usize::from(index != 0)..=steps {
			let t = step as f32 / steps as f32;
			let p = start.lerp(end, t);
			let right = if step == steps {
				let corner = (normal + normals.get(index + 1).copied().unwrap_or(normal))
					.normalize_or_zero();
				if corner == Vec2::ZERO {
					return Err(
						"Smooth the trail turn instead of doubling back at the same point".into(),
					);
				}
				corner * (draft.width_metres * 0.5 / normal.dot(corner).max(0.5))
			} else {
				normal * (draft.width_metres * 0.5)
			};
			let y = ground(p)?;
			let l = p - right;
			let r = p + right;
			plan.points.push([p.x, y, p.y]);
			plan.edges.push(TrailSample {
				left: [l.x, ground(l)? + SURFACE_OFFSET_METRES, l.y],
				right: [r.x, ground(r)? + SURFACE_OFFSET_METRES, r.y],
				u: plan.length_metres + distance * t,
			});
		}
		plan.length_metres += distance;
	}
	Ok(plan)
}

impl TrailPlan {
	/// Bundle the recipe and meter-space UVs in a portable glTF model with no external files.
	pub fn glb(&self, draft: &TrailDraft) -> Result<Vec<u8>, String> {
		let count = (self.edges.len() - 1) * 6;
		let mut binary = Vec::with_capacity(count * 32);
		let mut min = glam::Vec3::splat(f32::INFINITY);
		let mut max = glam::Vec3::splat(f32::NEG_INFINITY);
		for pair in self.edges.windows(2) {
			let [head, tail] = [pair[0], pair[1]];
			let half = draft.width_metres * 0.5;
			let a = (head.left, [head.u, -half]);
			let b = (head.right, [head.u, half]);
			let c = (tail.left, [tail.u, -half]);
			let d = (tail.right, [tail.u, half]);
			for triangle in [[a, b, c], [b, d, c]] {
				let positions = triangle.map(|vertex| glam::Vec3::from_array(vertex.0));
				let normal = (positions[1] - positions[0])
					.cross(positions[2] - positions[0])
					.normalize_or_zero();
				for (point, uv) in triangle {
					let position = glam::Vec3::from_array(point);
					min = min.min(position);
					max = max.max(position);
					for value in point.into_iter().chain(normal.to_array()).chain(uv) {
						binary.extend_from_slice(&value.to_le_bytes());
					}
				}
			}
		}
		let mut recipe = draft.clone();
		recipe.object_key = None;
		let mut json = serde_json::to_vec(&json!({
			"asset": {"version": "2.0", "generator": "Game Engine 2 World Trails"},
			"scene": 0, "scenes": [{"nodes":[0]}], "nodes": [{"mesh":0}],
			"buffers": [{"byteLength": binary.len()}],
			"bufferViews": [{"buffer": 0, "byteLength": binary.len(), "byteStride":32, "target":34962}],
			"accessors": [
				{"bufferView": 0, "componentType":5126, "count":count, "type":"VEC3", "min":min.to_array(), "max":max.to_array()},
				{"bufferView": 0, "byteOffset":12, "componentType":5126, "count":count, "type":"VEC3"},
				{"bufferView": 0, "byteOffset":24, "componentType":5126, "count":count, "type":"VEC2"}
			],
			"materials":[{"name":"Trail Soil", "pbrMetallicRoughness":{
				"baseColorFactor":[0.21, 0.15, 0.085, 1.0], "metallicFactor":0.0, "roughnessFactor":0.97
			}}],
			"meshes":[{"name":"Trail", "primitives":[{"material":0,"attributes":{"POSITION":0,"NORMAL":1,"TEXCOORD_0":2}}]}],
			"extras":{"world_trail_version":1,"world_trail":recipe}
		})).map_err(|error| error.to_string())?;
		json.resize(json.len().next_multiple_of(4), b' ');
		let size = 28 + json.len() + binary.len();
		let mut glb = Vec::with_capacity(size);
		glb.extend_from_slice(b"glTF");
		for word in [2, size as u32, json.len() as u32, 0x4E4F_534A] {
			glb.extend_from_slice(&word.to_le_bytes());
		}
		glb.extend(json);
		glb.extend_from_slice(&(binary.len() as u32).to_le_bytes());
		glb.extend_from_slice(b"BIN\0");
		glb.extend(binary);
		Ok(glb)
	}
}

pub fn read_trail_recipe(bytes: &[u8]) -> Result<TrailDraft, String> {
	let invalid = || "The authored trail model is missing its supported recipe".to_string();
	if bytes.len() > MAX_TRAIL_BYTES
		|| bytes.len() < 20
		|| &bytes[..4] != b"glTF"
		|| &bytes[4..8] != 2_u32.to_le_bytes().as_slice()
		|| &bytes[16..20] != b"JSON"
	{
		return Err(invalid());
	}
	let length = u32::from_le_bytes(bytes[12..16].try_into().map_err(|_| invalid())?) as usize;
	let document: serde_json::Value = serde_json::from_slice(
		bytes
			.get(20..20usize.saturating_add(length))
			.ok_or_else(invalid)?,
	)
		.map_err(|_| invalid())?;
	if document["extras"]["world_trail_version"] != 1 {
		return Err(invalid());
	}
	let draft: TrailDraft =
		serde_json::from_value(document["extras"]["world_trail"].clone()).map_err(|_| invalid())?;
	draft.validate()?;
	Ok(draft)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn ribbon_uses_solid_surface_height_and_round_trips_its_recipe() {
		let draft = TrailDraft {
			world_id: SceneId::new("greatwood").unwrap(),
			object_key: None,
			name: "North trail".into(),
			points: vec![[0., 0., 0.], [0., 0., 10.], [10., 0., 10.]],
			width_metres: 4.,
			foliage_clearance_metres: 3.,
		};
		let points: Vec<_> = draft.points.iter().copied().map(xz).collect();
		let plan = ribbon(&draft, &points, |point| Ok(point.y * 0.1)).unwrap();
		assert_eq!(plan.length_metres, 20.);
		assert_eq!(plan.points[5], [0., 1., 10.]);
		assert!(plan.edges[0].left[1] >= SURFACE_OFFSET_METRES);
		assert!(draft.is_clearance_point([4., 0., 1.]));
		assert!(!draft.is_clearance_point([-6., 0., 1.]));
		let bytes = plan.glb(&draft).unwrap();
		assert_eq!(bytes, plan.glb(&draft).unwrap());
		assert_eq!(read_trail_recipe(&bytes).unwrap().points, draft.points);
		assert!(read_trail_recipe(&bytes[..32]).is_err());
	}
}
