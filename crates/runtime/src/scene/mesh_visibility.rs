//! Cataloged camera-only detail resources shared by scene instances.

use std::{collections::HashMap, sync::Arc};

use bridge::visibility_asset::OpaqueMeshPart;
use engine_core::{
	Bounds3,
	asset_catalog::{AssetCatalog, AssetKind, PersistentAsset},
	asset_registry::AssetRef,
	visibility::{LodMesh, VisibilitySettings, occlusion::OccluderFacing},
};
use renderer::WindowRenderer;

use super::{Scene, SceneEntry};
use crate::assets::{AssetManager, Model, project_assets};

const MAX_SCENE_OCCLUDER_BYTES: usize = 4 * 1024 * 1024;

pub(super) struct MeshVisibilityAssets {
	variants: Vec<Option<Arc<Model>>>,
	opaque_parts: Vec<OpaqueMeshPart>,
}

#[cfg(test)]
impl MeshVisibilityAssets {
	pub(super) fn for_test(
		variants: Vec<Option<Arc<Model>>>,
		opaque_parts: Vec<OpaqueMeshPart>,
	) -> Arc<Self> {
		Arc::new(Self {
			variants,
			opaque_parts,
		})
	}
}

impl SceneEntry {
	pub(super) fn static_lod_mesh(&self) -> Option<LodMesh> {
		if self.instance.model().animation_asset().is_some()
			|| self.foliage_instance.is_some()
			|| self.terrain_tile.is_some()
			|| self.water_surface.is_some()
			|| self
				.material
				.as_ref()
				.is_some_and(|material| material.pbr.is_some())
		{
			return None;
		}
		Some(LodMesh {
			model: self.asset_id.clone()?,
			mesh: self.mesh_id.clone()?,
		})
	}

	pub(super) fn matches_lod_mesh(&self, mesh: &LodMesh) -> bool {
		self.asset_id.as_ref() == Some(&mesh.model) && self.mesh_id.as_ref() == Some(&mesh.mesh)
	}

	pub(super) fn lod_variant(&self, level: usize) -> Option<&Model> {
		self.visibility_assets
			.as_ref()?
			.variants
			.get(level.checked_sub(1)?)?
			.as_deref()
	}

	pub(super) fn occlusion_geometry(
		&self,
	) -> impl Iterator<Item = (&[[f32; 3]], &[u32], OccluderFacing)> {
		self.visibility_assets
			.iter()
			.flat_map(|assets| &assets.opaque_parts)
			.map(|part| {
				let facing = if part.double_sided {
					OccluderFacing::DoubleSided
				} else {
					OccluderFacing::CounterClockwise
				};
				(part.positions.as_ref(), part.indices.as_ref(), facing)
			})
	}
}

impl Scene {
	/// Resolve optional detail resources once per retained native scene/settings.
	/// The original model remains the authoritative fallback on every draw.
	pub fn prepare_mesh_visibility(
		&mut self,
		assets: &mut AssetManager,
		renderer: &WindowRenderer,
		settings: &VisibilitySettings,
	) -> Result<(), String> {
		if self.prepared_mesh_visibility.as_ref() == Some(settings) {
			return Ok(());
		}
		// A previous camera pass can still reference an outgoing variant. The
		// base asset cache may already have retired its copy after a scene edit.
		if self
			.entries
			.iter()
			.any(|entry| entry.visibility_assets.is_some())
		{
			renderer.wait_for_scene_draw()?;
		}
		if settings.is_empty() {
			if self.prepared_mesh_visibility.take().is_some()
				|| self
					.entries
					.iter()
					.any(|entry| entry.visibility_assets.is_some())
			{
				for entry in &mut self.entries {
					entry.visibility_assets = None;
				}
			}
			self.prepared_mesh_visibility = Some(VisibilitySettings::default());
			return Ok(());
		}
		settings.validate()?;
		let catalog = project_assets::load_catalog(assets.root())?;
		let chains: HashMap<_, _> = settings
			.mesh_lods
			.iter()
			.map(|chain| (&chain.base, chain))
			.collect();
		let mut prepared: HashMap<(LodMesh, *const Model), Arc<MeshVisibilityAssets>> =
			HashMap::new();
		let mut variants = HashMap::new();
		let mut remaining_bytes = MAX_SCENE_OCCLUDER_BYTES;
		for entry in &mut self.entries {
			entry.visibility_assets = None;
			let Some(base) = entry.static_lod_mesh() else {
				continue;
			};
			let chain = chains.get(&base);
			let occluder = settings.occluders.contains(&base);
			if chain.is_none() && !occluder {
				continue;
			}
			let base_model = entry.instance.model();
			let key = (base, std::ptr::from_ref(base_model));
			if let Some(shared) = prepared.get(&key) {
				entry.visibility_assets = Some(Arc::clone(shared));
				continue;
			}
			let variants = chain.map_or_else(Vec::new, |chain| {
				chain
					.variants
					.iter()
					.map(|variant| {
						let model = variants.entry(variant.source.clone()).or_insert_with(|| {
							load_variant(&catalog, &variant.source, assets, renderer)
								.map_err(|error| {
									engine_logger::warn!(
										"Mesh LOD fell back to full detail: {error}"
									);
								})
								.ok()
						});
						model
							.as_ref()
							.filter(|model| compatible_bounds(base_model.bounds(), model.bounds()))
							.cloned()
					})
					.collect()
			});
			let opaque_parts = if occluder {
				prepare_occluder(&catalog, &key.0, assets, base_model, &mut remaining_bytes)
					.unwrap_or_else(|error| {
						engine_logger::warn!("Occluder was excluded: {error}");
						Vec::new()
					})
			} else {
				Vec::new()
			};
			let shared = Arc::new(MeshVisibilityAssets {
				variants,
				opaque_parts,
			});
			prepared.insert(key, Arc::clone(&shared));
			entry.visibility_assets = Some(shared);
		}
		self.prepared_mesh_visibility = Some(settings.clone());
		Ok(())
	}
}

fn resolve<'a>(
	catalog: &'a AssetCatalog,
	mesh: &LodMesh,
) -> Result<(&'a PersistentAsset, usize), String> {
	let asset = catalog
		.by_id(&mesh.model)
		.filter(|model| model.kind == AssetKind::Model)
		.ok_or_else(|| format!("Model {} is missing", mesh.model.as_str()))?;
	let index = asset
		.mesh_by_id(&mesh.mesh)
		.ok_or_else(|| format!("Stable mesh {} is missing", mesh.mesh.as_str()))?
		.index;
	Ok((asset, index))
}

fn load_variant(
	catalog: &AssetCatalog,
	mesh: &LodMesh,
	assets: &mut AssetManager,
	renderer: &WindowRenderer,
) -> Result<Arc<Model>, String> {
	let (record, index) = resolve(catalog, mesh)?;
	let reference = AssetRef::new(&record.path, Some(index))?
		.with_asset_id(Some(mesh.model.clone()))
		.with_mesh_id(Some(mesh.mesh.clone()));
	let model = assets
		.load_asset(renderer, &reference)
		.map_err(|error| error.to_string())?;
	if model.source_fingerprint() != Some(record.fingerprint.as_str()) {
		return Err(format!(
			"Model {} no longer matches its catalog revision",
			record.path
		));
	}
	Ok(model)
}

fn compatible_bounds(base: Option<Bounds3>, variant: Option<Bounds3>) -> bool {
	let Some((base, variant)) = base.zip(variant) else {
		return false;
	};
	(0..3).all(|axis| {
		variant.min()[axis] >= base.min()[axis] && variant.max()[axis] <= base.max()[axis]
	})
}

fn prepare_occluder(
	catalog: &AssetCatalog,
	source: &LodMesh,
	assets: &AssetManager,
	model: &Model,
	remaining_bytes: &mut usize,
) -> Result<Vec<OpaqueMeshPart>, String> {
	let (asset, index) = resolve(catalog, source)?;
	if model.source_fingerprint() != Some(asset.fingerprint.as_str()) {
		return Err(format!(
			"Occluder model {} does not match the currently rendered revision",
			asset.path
		));
	}
	let parts = bridge::visibility_asset::read_opaque_mesh(assets.root(), asset, index)?;
	if parts.len() != model.parts().len()
		|| parts.iter().zip(model.parts()).any(|(cpu, gpu)| {
			cpu.double_sided != gpu.material().double_sided()
				|| cpu.indices.len() != gpu.mesh().index_count() as usize
		}) {
		return Err("Occluder CPU geometry differs from the currently rendered model".into());
	}
	let bytes = parts
		.iter()
		.map(|part| {
			std::mem::size_of_val(part.positions.as_ref())
				+ std::mem::size_of_val(part.indices.as_ref())
		})
		.sum();
	*remaining_bytes = remaining_bytes
		.checked_sub(bytes)
		.ok_or("Scene occluders exceed their 4 MiB geometry budget")?;
	Ok(parts)
}
