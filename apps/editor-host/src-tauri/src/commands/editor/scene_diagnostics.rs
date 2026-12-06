//! Explicit review of currently loaded Scene meshes. Never writes to the document.
use super::*;
use crate::viewport_tools::{PickTarget, Ray};
use glam::Vec3;
use runtime::{
	asset_catalog::AssetKind,
	assets::project_assets::{asset_path, load_catalog},
	scene_data::SceneData,
};
use std::collections::{HashMap, HashSet};

const MAX_PER_GROUP: usize = 500;
const MAX_PAIRS: usize = 8_000_000;
const MAX_RAYS: usize = 350_000;
const SUPPORT_EPSILON: f32 = 0.05;
const OVERLAP_FRACTION: f32 = 0.8;

impl EditorWorkspace {
	pub(crate) fn diagnostic_targets(&self) -> Result<Arc<[PickTarget]>, String> {
		let session = self.backend.session();
		if session.is_playing() || session.has_transaction() {
			return Err("Stop Play and finish editing before inspecting Scene geometry.".into());
		}
		self.diagnostic_geometry
			.as_ref()
			.filter(|(revision, _)| *revision == session.scene_revision())
			.and_then(|(_, targets)| targets.upgrade())
			.ok_or_else(|| {
				"Open Scene, wait for the current meshes to render and scan again.".into()
			})
	}
}

#[derive(Serialize)]
pub struct ScanReport {
	generation: u64,
	scene_revision: u64,
	meshes: usize,
	limited: bool,
	findings: Vec<Finding>,
}

#[derive(Serialize)]
struct Finding {
	key: String,
	group: &'static str,
	detail: String,
}

#[tauri::command]
pub async fn editor_scan_scene(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	expected_generation: u64,
	expected_revision: u64,
) -> Result<ScanReport, String> {
	trusted_window(&window)?;
	let (document, targets, root) = workspace(state, false, None, move |w| {
		let session = w.backend.session();
		if w.generation != expected_generation || session.scene_revision() != expected_revision {
			return Err("The scene changed. Scan again.".into());
		}
		Ok((
			session.authored_document(),
			w.diagnostic_targets()?,
			w.asset_root.clone(),
		))
	})
	.await?;
	// Release the document lock before doing file lookups and support rays.
	tauri::async_runtime::spawn_blocking(move || {
		let mut scan = Scan::new(expected_generation, expected_revision, targets.len());
		scan.geometry(&targets);
		scan.components(&document, &root)?;
		Ok(scan.report)
	})
	.await
	.map_err(|e| e.to_string())?
}

struct Scan {
	report: ScanReport,
	counts: HashMap<&'static str, usize>,
}

impl Scan {
	fn new(generation: u64, scene_revision: u64, meshes: usize) -> Self {
		Self {
			report: ScanReport {
				generation,
				scene_revision,
				meshes,
				limited: false,
				findings: Vec::new(),
			},
			counts: HashMap::new(),
		}
	}

	fn flag(&mut self, key: &str, group: &'static str, detail: impl FnOnce() -> String) {
		let count = self.counts.entry(group).or_default();
		if *count >= MAX_PER_GROUP {
			self.report.limited = true;
			return;
		}
		*count += 1;
		self.report.findings.push(Finding {
			key: key.to_owned(),
			group,
			detail: detail(),
		});
	}

	fn components(&mut self, document: &SceneData, root: &Path) -> Result<(), String> {
		let catalog = load_catalog(root)?;
		let by_id: HashMap<_, _> = catalog
			.assets
			.iter()
			.map(|asset| (&asset.id, asset))
			.collect();
		let mut broken_by_id = HashMap::new();
		let mut broken_by_path = HashMap::new();
		let mut checked = HashMap::new();
		// Resolve each external texture once. Embedded materials need no override.
		for owner in &catalog.assets {
			let missing = owner
				.dependencies
				.iter()
				.filter_map(|id| by_id.get(id))
				.filter(|asset| asset.kind == AssetKind::Texture)
				.find(|asset| {
					!*checked.entry(&asset.id).or_insert_with(|| {
						asset_path(root, &asset.path, true).is_ok_and(|path| path.is_file())
					})
				});
			if let Some(texture) = missing {
				broken_by_id.insert(&owner.id, texture.path.as_str());
				for path in std::iter::once(&owner.path).chain(&owner.aliases) {
					broken_by_path.insert(path.to_lowercase(), texture.path.as_str());
				}
			}
		}
		let mut masks = HashMap::new();
		for entity in &document.entities {
			let key = entity.key.as_str();
			let missing = match entity.asset_id.as_ref() {
				Some(id) => broken_by_id.get(id),
				None if !broken_by_path.is_empty() => {
					broken_by_path.get(&entity.model_path.to_lowercase())
				}
				None => None,
			};
			if let Some(path) = missing {
				self.flag(key, "Material references", || {
					format!("A catalogued texture is unavailable. Check {path}.")
				});
			}
			if entity.active
				&& entity.renderable
				&& (!entity.collision_enabled
					|| (entity.collider.is_none()
						&& !entity
							.terrain_tile
							.as_ref()
							.is_some_and(|tile| tile.enabled)))
			{
				self.flag(key, "No own collision", || {
					if entity.collision_enabled {
						"No collider on this mesh. Check for a separate collider or intentional decoration.".into()
					} else {
						"Collision is disabled on this mesh.".into()
					}
				});
			}
			// An absent override uses the model's embedded material and is valid.
			if let Some(layer) = entity
				.material
				.as_ref()
				.and_then(|m| m.pbr.as_ref())
				.and_then(|p| p.weathering.as_ref())
			{
				let id = &layer.mask_asset_id;
				let result = masks.entry(id).or_insert_with(|| {
					bridge::weathering_mask::entry(&catalog, id)
						.and_then(|entry| bridge::weathering_mask::read(root, entry))
						.map(|_| ())
				});
				if let Err(error) = result {
					self.flag(key, "Material references", || {
						format!("Weathering mask {}. {error}", id.as_str())
					});
				}
			}
		}
		Ok(())
	}

	fn geometry(&mut self, targets: &[PickTarget]) {
		// Sweep world bounds along X. Test support only for nearby footprints and
		// publish positive gaps only after every candidate support has been considered.
		let mut sorted: Vec<_> = targets.iter().collect();
		sorted.sort_by(|a, b| a.bounds.min()[0].total_cmp(&b.bounds.min()[0]));
		let mut gaps = vec![f32::INFINITY; sorted.len()];
		let mut overlap = HashSet::new();
		let mut pairs = MAX_PAIRS;
		let mut rays = MAX_RAYS;
		for (i, a) in sorted.iter().enumerate() {
			let lo = Vec3::from_array(a.bounds.min());
			let hi = Vec3::from_array(a.bounds.max());
			for (j, b) in sorted.iter().enumerate().skip(i + 1) {
				let other = Vec3::from_array(b.bounds.min());
				if other.x > hi.x {
					break;
				}
				if pairs == 0 {
					self.report.limited = true;
					return;
				}
				pairs -= 1;
				let top = Vec3::from_array(b.bounds.max());
				if other.z > hi.z || top.z < lo.z {
					continue;
				}
				let common = (hi.min(top) - lo.max(other)).max(Vec3::ZERO);
				let span = hi.max(top) - lo.min(other);
				if span.min_element() > 0.001
					&& (common / span).min_element() >= OVERLAP_FRACTION
					&& overlap.insert(j)
				{
					self.flag(&b.key, "Possible overlap", || {
                        format!("World bounds overlap at least 80% along every axis with {}. Check for duplicate placement.", a.key)
                    });
				}
				for (index, object, support) in [(i, *a, *b), (j, *b, *a)] {
					if gaps[index] <= SUPPORT_EPSILON {
						continue;
					}
					if !probe_support(object, support, &mut gaps[index], &mut rays) {
						self.report.limited = true;
						return;
					}
				}
			}
			let gap = gaps[i];
			if gap.is_finite() && gap > SUPPORT_EPSILON {
				self.flag(&a.key, "Possible floating", || {
                    format!("Sampled gap {gap:.2} m below the mesh bounds. Check for intentional suspension or separate supports.")
                });
			}
		}
	}
}

// Probe the footprint center and four inset corners. The pick path falls back to
// bounds for animated meshes and meshes outside the CPU triangle budget.
fn probe_support(
	object: &PickTarget,
	support: &PickTarget,
	gap: &mut f32,
	budget: &mut usize,
) -> bool {
	let lo = Vec3::from_array(object.bounds.min());
	let hi = Vec3::from_array(object.bounds.max());
	let base = lo.y;
	if support.bounds.min()[1] > base + SUPPORT_EPSILON || base - support.bounds.max()[1] > *gap {
		return true;
	}
	for (x, z) in [
		(0.5, 0.5),
		(0.15, 0.15),
		(0.85, 0.15),
		(0.15, 0.85),
		(0.85, 0.85),
	] {
		if *budget == 0 {
			return false;
		}
		*budget -= 1;
		let origin = Vec3::new(
			lo.x + (hi.x - lo.x) * x,
			base + SUPPORT_EPSILON,
			lo.z + (hi.z - lo.z) * z,
		);
		let ray = Ray {
			origin,
			direction: Vec3::NEG_Y,
			max_distance: 1000.0,
		};
		if let Some(distance) = support.surface_distance(ray) {
			*gap = gap.min(distance - SUPPORT_EPSILON);
			if *gap <= SUPPORT_EPSILON {
				break;
			}
		}
	}
	true
}

#[cfg(test)]
mod tests {
	use super::*;
	fn box_at(key: &str, y: f32) -> PickTarget {
		PickTarget::new(
			key.into(),
			runtime::Bounds3::new([0., y, 0.], [1., y + 1., 1.]).unwrap(),
		)
	}
	#[test]
	fn touching_is_supported_and_duplicate_bounds_are_reported() {
		let mut scan = Scan::new(1, 2, 4);
		scan.geometry(&[
			box_at("ground", 0.),
			box_at("seated", 1.),
			box_at("floating", 3.),
			box_at("duplicate", 1.),
		]);
		let issues = scan.report.findings;
		assert_eq!(issues.len(), 2);
		assert!(issues.iter().any(|f| f.group == "Possible overlap"));
		assert!(issues
			.iter()
			.any(|f| f.key == "floating" && f.detail.contains("1.00 m")));
	}
	#[test]
	fn higher_support_cancels_a_gap_and_open_space_is_inconclusive() {
		let mut scan = Scan::new(1, 2, 3);
		scan.geometry(&[box_at("lower", 0.), box_at("step", 1.), box_at("top", 2.)]);
		assert!(scan.report.findings.is_empty());
	}
}
