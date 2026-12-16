//! Load checked material definitions and their typed texture references.

use std::{
	collections::{BTreeSet, btree_map::Entry},
	path::Path,
};

use engine_core::{
	SceneData,
	asset_catalog::{AssetCatalog, AssetId, AssetKind, PersistentAsset},
	material::definition::{MAX_BYTES, MaterialDefinition, MaterialLibrary},
	scene_data::EntityData,
};

use crate::{
	asset_io::{is_bounded_png_texture, verified_bytes},
	input_actions::{canonical_root, read_catalog},
	particle_sprite::{self, MAX_SPRITE_BYTES, SpriteImage},
};

pub fn load_project(
	root: &Path,
	id: &AssetId,
) -> Result<(PersistentAsset, MaterialDefinition), String> {
	let root = canonical_root(root)?;
	let catalog = read_catalog(&root)?;
	let asset = entry(&catalog, id)?;
	let (_, definition) = read_definition(&root, asset)?;
	verify_textures(&root, &catalog, &asset.dependencies)?;
	Ok((asset.clone(), definition))
}

/// Resolve every owner against the same catalog. A scene with no bindings
/// needs neither a catalog nor an asset directory.
pub fn prepare_scene(root: &Path, scene: &SceneData) -> Result<MaterialLibrary, String> {
	if !scene.entities.iter().any(|entity| {
		entity
			.material
			.as_ref()
			.is_some_and(|material| material.binding.is_some())
	}) {
		return Ok(MaterialLibrary::new());
	}
	let root = canonical_root(root)?;
	let catalog = read_catalog(&root)?;
	prepare_entities(&root, &catalog, &scene.entities)
}

/// Validate expanded prefab entities against their pending catalog revision.
pub fn prepare_entities(
	root: &Path,
	catalog: &AssetCatalog,
	entities: &[EntityData],
) -> Result<MaterialLibrary, String> {
	prepare_with_library(root, catalog, entities, MaterialLibrary::new())
}

/// Evaluate the pending definition alongside every other material in the same
/// document before publishing the candidate file or mutating the catalog.
pub fn validate_replacement(
	root: &Path,
	catalog: &AssetCatalog,
	entities: &[EntityData],
	id: &AssetId,
	candidate: &MaterialDefinition,
) -> Result<(), String> {
	if !entities.iter().any(|entity| entity.material.as_ref()
		.and_then(|m| m.binding.as_ref()).is_some_and(|b| &b.asset_id == id))
	{
		return Ok(());
	}
	let library = [(id.clone(), candidate.clone())].into();
	prepare_with_library(root, catalog, entities, library).map(|_| ())
}

fn prepare_with_library(
	root: &Path,
	catalog: &AssetCatalog,
	entities: &[EntityData],
	mut library: MaterialLibrary,
) -> Result<MaterialLibrary, String> {
	let bindings = entities.iter().filter_map(|entity| {
		let binding = entity.material.as_ref()?.binding.as_ref()?;
		Some((&entity.name, binding))
	});
	let mut textures = BTreeSet::new();
	let mut sphere_count = 0;
	let mut programs = BTreeSet::new();
	let mut probe = false;
	let mut mirror = false;
	for (owner, binding) in bindings {
		let definition = cached_definition(
			&mut library,
			root,
			catalog,
			&binding.asset_id,
			|asset, _| {
				textures.extend(asset.dependencies.iter().cloned());
				Ok(())
			},
		)?;
		let (parameters, program) = definition.resolve_surface(binding).map_err(|error| {
			format!(
				"Material {} on {owner:?}: {error}",
				binding.asset_id.as_str()
			)
		})?;
		if definition.parameters.contains_key(engine_core::material::definition::SATURATION_SPHERE) {
			sphere_count += 1;
			if sphere_count > engine_core::material::definition::MAX_SATURATION_SPHERES {
				return Err("A resident scene supports at most eight saturation spheres".into());
			}
		}
		if let Some(program) = program {
			programs.insert(program.words());
			if programs.len() > engine_core::material::effect::MAX_PROGRAMS {
				return Err("A resident scene supports eight distinct bound material effects".into());
			}
		}
		use engine_core::material::definition::{REFLECTION_PROBE, PLANAR_REFLECTION, MaterialValue};
		if matches!(parameters.get(REFLECTION_PROBE), Some(MaterialValue::Vector4(v)) if v[3] > 0.)
			&& std::mem::replace(&mut probe, true)
		{
			return Err("A resident scene supports one active reflection probe".into());
		}
		if matches!(parameters.get(PLANAR_REFLECTION), Some(MaterialValue::Float(v)) if *v > 0.)
			&& std::mem::replace(&mut mirror, true)
		{
			return Err("A resident scene supports one planar reflection surface".into());
		}
		textures.extend(binding.texture_dependencies());
	}
	verify_textures(root, catalog, &textures)?;
	Ok(library)
}

pub(crate) fn cached_definition<'a>(
	library: &'a mut MaterialLibrary,
	root: &Path,
	catalog: &AssetCatalog,
	id: &AssetId,
	record: impl FnOnce(&PersistentAsset, &[u8]) -> Result<(), String>,
) -> Result<&'a MaterialDefinition, String> {
	Ok(match library.entry(id.clone()) {
		Entry::Occupied(slot) => slot.into_mut(),
		Entry::Vacant(slot) => {
			let asset = entry(catalog, slot.key())?;
			let (bytes, definition) = read_definition(root, asset)?;
			record(asset, &bytes)?;
			slot.insert(definition)
		}
	})
}

fn entry<'a>(catalog: &'a AssetCatalog, id: &AssetId) -> Result<&'a PersistentAsset, String> {
	catalog
		.by_id(id)
		.filter(|asset| asset.kind == AssetKind::Material)
		.ok_or_else(|| format!("Missing Material asset {}", id.as_str()))
}

/// Return the exact bytes used for validation so export can pin that revision.
pub fn read_definition(
	root: &Path,
	asset: &PersistentAsset,
) -> Result<(Vec<u8>, MaterialDefinition), String> {
	asset.validate()?;
	if asset.kind != AssetKind::Material {
		return Err("Material binding requires a Material asset".into());
	}
	let bytes = verified_bytes(&canonical_root(root)?, asset, MAX_BYTES, "Material")?;
	let definition = MaterialDefinition::from_json(&bytes)
		.map_err(|error| format!("{}: {error}", asset.path))?;
	if definition.texture_dependencies() != asset.dependencies {
		return Err(format!(
			"Material dependency metadata differs from {:?}",
			asset.path
		));
	}
	Ok((bytes, definition))
}

pub fn verify_textures<'a>(
	root: &Path,
	catalog: &AssetCatalog,
	textures: impl IntoIterator<Item = &'a AssetId>,
) -> Result<(), String> {
	for id in textures {
		read_texture(root, texture_entry(catalog, id)?)?;
	}
	Ok(())
}

pub fn texture_entry<'a>(
	catalog: &'a AssetCatalog,
	id: &AssetId,
) -> Result<&'a PersistentAsset, String> {
	catalog
		.by_id(id)
		.filter(|asset| is_bounded_png_texture(asset, MAX_SPRITE_BYTES))
		.ok_or_else(|| {
			format!(
				"Material texture {} must be a catalogued PNG Texture within 4 MiB",
				id.as_str()
			)
		})
}

pub fn read_texture(
	root: &Path,
	asset: &PersistentAsset,
) -> Result<(Vec<u8>, SpriteImage), String> {
	asset.validate()?;
	if !is_bounded_png_texture(asset, MAX_SPRITE_BYTES) {
		return Err("Material requires a self-contained PNG Texture within 4 MiB".into());
	}
	let bytes = verified_bytes(
		&canonical_root(root)?,
		asset,
		MAX_SPRITE_BYTES,
		"Material texture",
	)?;
	let image = particle_sprite::decode(&bytes)
		.map_err(|error| format!("Invalid material texture {:?}: {error}", asset.path))?;
	Ok((bytes, image))
}
