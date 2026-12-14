//! Portable World Builder recipes and CPU-only generation. Scene and catalog
//! publication belongs to the host's reviewed, revision-checked edit.
use crate::{asset_catalog::AssetId, terrain::TerrainTile};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

mod forest;
mod generate;
mod geometry;
mod landscape;
mod routes;
mod support;
mod validate;
pub use routes::check_navigation;
mod random;
pub use forest::{crossroads, forest, village};
pub use generate::generate;
#[cfg(test)]
mod tests;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct WorldRecipe {
	pub schema_version: u32,
	pub id: String,
	#[serde(default)]
	pub name: String,
	#[serde(default)]
	pub seed: u32,
	pub bounds: [f32; 4],
	pub grid: f32,
	#[serde(default)]
	pub terrain: bool,
	#[serde(default = "tile_size")]
	pub tile_size: f32,
	#[serde(default)]
	pub erosion: u32,
	#[serde(default)]
	pub buckets: Vec<AssetBucket>,
	#[serde(default)]
	pub layers: Vec<Layer>,
	#[serde(default)]
	pub drawings: Vec<Drawing>,
	#[serde(default)]
	pub pins: Vec<Pin>,
}

fn tile_size() -> f32 {
	32.0
}

impl Default for WorldRecipe {
	fn default() -> Self {
		Self {
			schema_version: 1,
			id: "world".into(),
			name: "New World".into(),
			seed: 0,
			bounds: [-32., -16., 32., 16.],
			grid: 2.,
			terrain: false,
			tile_size: tile_size(),
			erosion: 0,
			buckets: vec![],
			layers: vec![],
			drawings: vec![],
			pins: vec![],
		}
	}
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AssetBucket {
	pub id: String,
	#[serde(default)]
	pub name: String,
	pub kind: String,
	#[serde(default)]
	pub entries: Vec<BucketEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct BucketEntry {
	pub id: String,
	pub asset: String,
	pub mesh: Option<String>,
	pub weight: f32,
	pub scale: [f32; 2],
	pub yaw: [f32; 2],
	pub radius: f32,
	pub role: String,
	pub length: f32,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub depth: Option<f32>,
	#[serde(skip_serializing_if = "single_floor")]
	pub floors: u8,
}

fn single_floor(floors: &u8) -> bool {
	*floors == 1
}
impl Default for BucketEntry {
	fn default() -> Self {
		Self {
			id: String::new(),
			asset: String::new(),
			mesh: None,
			weight: 1.,
			scale: [1., 1.],
			yaw: [0., 360.],
			radius: 0.5,
			role: "body".into(),
			length: 2.,
			depth: None,
			floors: 1,
		}
	}
}

impl BucketEntry {
	/// The wall footprint, excluding the roof overhang. Older recipes have no depth.
	pub fn building(&self) -> Option<[f32; 2]> {
		matches!(self.asset.as_str(), "starter:cottage" | "starter:workshop")
			.then_some([self.length, self.depth.unwrap_or(4.)])
	}

	fn footprint_radius(&self) -> f32 {
		self.building().map_or(self.radius, |[w, d]| {
			self.radius.max((w * 0.5 + 0.32).hypot(d * 0.5 + 0.32))
		})
	}
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Layer {
	pub id: String,
	pub name: String,
	pub enabled: bool,
	pub bucket: String,
}
impl Default for Layer {
	fn default() -> Self {
		Self {
			id: String::new(),
			name: String::new(),
			enabled: true,
			bucket: String::new(),
		}
	}
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Drawing {
	pub id: String,
	pub layer: String,
	pub kind: String,
	pub points: Vec<ControlPoint>,
	pub holes: Vec<Vec<ControlPoint>>,
	pub bucket: String,
	pub border: String,
	pub asset: String,
	pub width: f32,
	pub shoulder: f32,
	#[serde(skip_serializing_if = "String::is_empty")]
	pub road: String,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub flow: Option<f32>,
	pub density: f32,
	pub spacing: f32,
	pub height: f32,
	pub falloff: f32,
	#[serde(skip_serializing_if = "no_transition")]
	pub transition: f32,
	pub roughness: f32,
	pub cluster: f32,
	pub slope: [f32; 2],
	pub elevation: [f32; 2],
	pub moisture: [f32; 2],
	pub surface: String,
	pub reroll: u32,
}
fn no_transition(width: &f32) -> bool {
	*width == 0.
}
impl Default for Drawing {
	fn default() -> Self {
		Self {
			id: String::new(),
			layer: String::new(),
			kind: String::new(),
			points: vec![],
			holes: vec![],
			bucket: String::new(),
			border: String::new(),
			asset: String::new(),
			width: 2.,
			shoulder: 0.5,
			road: String::new(),
			flow: None,
			density: 0.1,
			spacing: 1.,
			height: 6.,
			falloff: 1.,
			transition: 0.,
			roughness: 0.1,
			cluster: 3.,
			slope: [0., 90.],
			elevation: [-10_000., 10_000.],
			moisture: [0., 1.],
			surface: String::new(),
			reroll: 0,
		}
	}
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ControlPoint {
	pub id: String,
	pub x: f32,
	pub z: f32,
	#[serde(default)]
	pub bucket: String,
	#[serde(default)]
	pub asset: String,
	#[serde(default)]
	pub reroll: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Pin {
	pub id: String,
	pub drawing: String,
	pub entry: String,
	pub position: Option<[f32; 3]>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub scale: Option<f32>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub yaw: Option<f32>,
	pub fixed: bool,
	pub detached: bool,
	pub reroll: u32,
}
impl Default for Pin {
	fn default() -> Self {
		Self {
			id: String::new(),
			drawing: String::new(),
			entry: String::new(),
			position: None,
			scale: None,
			yaw: None,
			fixed: true,
			detached: false,
			reroll: 0,
		}
	}
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Placement {
	pub id: String,
	pub drawing: String,
	pub segment: String,
	pub bucket: String,
	pub entry: String,
	pub position: [f32; 3],
	pub scale: f32,
	pub yaw: f32,
	pub normal: [f32; 3],
}

#[derive(Clone, Debug)]
pub struct PlacedTile {
	pub origin: [f32; 3],
	pub tile: TerrainTile,
}

#[derive(Clone, Debug, Default)]
pub struct GenerationInput {
	pub world: String,
	pub terrain_id: Option<AssetId>,
	pub textures: HashMap<String, AssetId>,
	/// Existing tiles in world coordinates for terrain-disabled recipes.
	pub terrain: Vec<PlacedTile>,
	/// Manually authored offsets relative to a previously generated height map.
	pub sculpt_deltas: HashMap<[i32; 2], Vec<f32>>,
	/// Static floor rectangles in world space, min XZ, max XZ, top Y.
	pub floors: Vec<[f32; 5]>,
	/// Walkable support triangles for transformed floors and static meshes.
	pub faces: Vec<[[f32; 3]; 3]>,
	/// Protected world footprints in min XZ, max XZ order.
	pub exclusions: Vec<[f32; 4]>,
	/// Previously managed objects that were detached, edited or deleted.
	pub protected_ids: std::collections::HashSet<String>,
	/// Character-controller positions. Passable gate openings can cover them.
	pub spawns: Vec<[f32; 2]>,
}

#[derive(Clone, Debug, Default)]
pub struct GenerationPlan {
	pub placements: Vec<Placement>,
	pub tiles: Vec<PlacedTile>,
	pub trails: Vec<ProjectedTrail>,
	pub rivers: Vec<ProjectedRiver>,
	pub warnings: Vec<String>,
	pub blocked: Vec<String>,
	pub skipped: usize,
}

#[derive(Clone, Debug)]
pub struct ProjectedRiver {
	pub id: String,
	pub drawing: String,
	pub water: crate::water::WaterRecipe,
}

#[derive(Clone, Debug)]
pub struct ProjectedTrail {
	pub id: String,
	pub drawing: String,
	pub asset: String,
	pub glb: Vec<u8>,
	pub section: Option<RoadSection>,
}

#[derive(Clone, Debug)]
pub struct RoadSection {
	pub bridge: bool,
	pub center: [f32; 3],
	pub yaw: f32,
	pub length: f32,
	pub width: f32,
	/// Mitered pavement edges in world space at each point of a curved street.
	pub sidewalks: Vec<[[f32; 3]; 4]>,
}

impl RoadSection {
	pub fn sidewalk_collider(&self) -> Result<crate::collider::ColliderData, String> {
		use crate::collider::{ColliderData, StaticTriMeshData};
		let vertices = self.sidewalks.iter().flatten().copied().collect();
		let mut indices = Vec::new();
		for i in 0..self.sidewalks.len().saturating_sub(1) as u32 {
			for j in [4 * i, 4 * i + 2] {
				indices.extend([j, j + 1, j + 5, j, j + 5, j + 4]);
			}
		}
		Ok(ColliderData::StaticTriMesh(Box::new(
			StaticTriMeshData::new(vertices, indices)?,
		)))
	}
}

impl Drawing {
	pub fn road_margin(&self) -> f32 {
		match self.road.as_str() {
			"street" => 1.2,
			"bridge" => 0.22,
			_ => 0.,
		}
	}
}
