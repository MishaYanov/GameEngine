//! Only IDs select existing assets. Portable hints are matched against the
//! destination catalog and are never passed to filesystem operations.
use super::{check_layout_budget, store, AssetBucket, AssetId};
use crate::editor::documents::resolve_existing;
use crate::editor::game_builder::blueprints::decode_layout;
use runtime::{
	asset_catalog::{AssetCatalog, AssetKind, PersistentAsset},
	assets::project_assets::load_catalog,
	scene_data::validate_model_path,
};
use serde::{Deserialize, Serialize};
use std::{
	collections::{BTreeMap, BTreeSet},
	path::Path,
};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Dependency {
	id: AssetId,
	kind: AssetKind,
	path: String,
	fingerprint: String,
	mesh: Option<AssetId>,
	geometry: Option<String>,
}

pub(super) fn validate(deps: &[Dependency]) -> Result<(), String> {
	let mut seen = BTreeSet::new();
	let digest = |s: &str| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit());
	if deps.len() > 4096 {
		return Err("Too many world dependencies.".into());
	}
	for d in deps {
		validate_model_path(&d.path)?;
		if !matches!(
			d.kind,
			AssetKind::Model | AssetKind::Prefab | AssetKind::Texture
		) || !digest(&d.fingerprint)
			|| d.geometry.as_deref().is_some_and(|s| !digest(s))
			|| d.geometry.is_some() != d.mesh.is_some()
			|| d.mesh.is_some() && d.kind != AssetKind::Model
			|| !seen.insert((&d.id, &d.mesh))
		{
			return Err("Invalid or duplicate asset reference in blueprint.".into());
		}
	}
	Ok(())
}

pub(super) struct References<'a> {
	root: &'a Path,
	catalog: AssetCatalog,
	hints: &'a [Dependency],
	resolved: BTreeMap<(AssetId, Option<AssetId>), Dependency>,
	missing: BTreeSet<String>,
	layouts: BTreeSet<String>,
	layout_bytes: usize,
}

impl<'a> References<'a> {
	pub(super) fn new(root: &'a Path, hints: &'a [Dependency]) -> Result<Self, String> {
		Ok(Self {
			root,
			catalog: load_catalog(root)?,
			hints,
			resolved: BTreeMap::new(),
			missing: BTreeSet::new(),
			layouts: BTreeSet::new(),
			layout_bytes: 0,
		})
	}

	pub(super) fn bucket(&mut self, bucket: &mut AssetBucket) -> Result<(), String> {
		let texture = matches!(bucket.kind.as_str(), "ground" | "paths");
		for entry in &mut bucket.entries {
			if let Some(id) = entry.asset.strip_prefix("layout:") {
				if !self.layouts.insert(id.to_owned()) {
					continue;
				}
				check_layout_budget(self.layouts.len(), self.layout_bytes)?;
				let loaded = store::read(self.root, "blueprints", id);
				if let Ok(text) = &loaded {
					self.layout_bytes += text.len();
					check_layout_budget(self.layouts.len(), self.layout_bytes)?;
				}
				if loaded
					.and_then(|text| decode_layout(self.root, &self.catalog, &text))
					.is_err()
				{
					self.missing.insert(entry.asset.clone());
				}
			} else {
				self.remap(&mut entry.asset, &mut entry.mesh, texture)?;
			}
		}
		Ok(())
	}

	pub(super) fn texture(&mut self, id: &mut String) -> Result<(), String> {
		self.remap(id, &mut None, true)
	}

	fn remap(
		&mut self,
		id: &mut String,
		mesh: &mut Option<String>,
		texture: bool,
	) -> Result<(), String> {
		if id.starts_with("starter:") {
			return Ok(());
		}
		let source = AssetId::new(id.as_str())?;
		let mesh_id = mesh.as_deref().map(AssetId::new).transpose()?;
		let hint = self
			.hints
			.iter()
			.find(|d| d.id == source && d.mesh == mesh_id);
		let target = self.catalog.by_id(&source).or_else(|| {
			// A matching filename alone is weak evidence when projects use
			// different libraries. Require identical bytes for a new identity.
			let d = hint?;
			let compatible =
				|a: &PersistentAsset| a.kind == d.kind && a.fingerprint == d.fingerprint;
			if let Some(asset) = self.catalog.by_path(&d.path).filter(|a| compatible(a)) {
				return Some(asset);
			}
			let mut candidates = self.catalog.assets.iter().filter(|a| compatible(a));
			let first = candidates.next()?;
			candidates.next().is_none().then_some(first)
		});
		let missing = || match hint {
			Some(d) => format!("{} ({})", d.path, d.id.as_str()),
			None => source.as_str().to_owned(),
		};
		let Some(asset) = target.filter(|a| {
			(if texture {
				a.kind == AssetKind::Texture
			} else {
				matches!(a.kind, AssetKind::Model | AssetKind::Prefab)
			}) && resolve_existing(self.root, &a.path)
				.ok()
				.and_then(|path| path.metadata().ok())
				.is_some_and(|meta| meta.len() == a.bytes)
		}) else {
			self.missing.insert(missing());
			return Ok(());
		};
		let mut geometry = None;
		if let Some(old_mesh) = &mesh_id {
			let mut matches = asset
				.meshes
				.iter()
				.filter_map(|m| m.identity.as_ref())
				.filter(|identity| {
					if asset.id == source {
						identity.id.as_str() == old_mesh.as_str()
					} else {
						hint.and_then(|d| d.geometry.as_ref()) == Some(&identity.geometry_sha256)
					}
				});
			let Some(identity) = matches.next().filter(|_| matches.next().is_none()) else {
				self.missing
					.insert(format!("{} mesh {}", missing(), old_mesh.as_str()));
				return Ok(());
			};
			*mesh = Some(identity.id.as_str().to_owned());
			geometry = Some(identity.geometry_sha256.clone());
		}
		let mesh = mesh.as_deref().map(AssetId::new).transpose()?;
		*id = asset.id.as_str().to_owned();
		self.resolved
			.entry((asset.id.clone(), mesh.clone()))
			.or_insert_with(|| Dependency {
				id: asset.id.clone(),
				path: asset.path.clone(),
				fingerprint: asset.fingerprint.clone(),
				kind: asset.kind,
				mesh,
				geometry,
			});
		Ok(())
	}

	pub(super) fn finish(self) -> (Vec<Dependency>, Vec<String>) {
		(
			self.resolved.into_values().collect(),
			self.missing.into_iter().collect(),
		)
	}
}
