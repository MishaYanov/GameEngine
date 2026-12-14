//! Saved-asset previews never touch the live renderer or its GPU budget.
use super::{trusted_window, EditorState};
use base64::{engine::general_purpose::STANDARD, Engine};
use glam::Mat4;
use image::{codecs::png::PngEncoder, ImageEncoder, RgbaImage};
use runtime::{
	asset_catalog::{AssetCatalog, AssetKind, PersistentAsset},
	assets::{
		gltf_loader::load_mesh_in_root,
		project_assets::{asset_path, load_catalog, load_prefab_source},
	},
	scene_data::EntityData,
	SceneData,
};
use std::{
	collections::HashMap,
	fs::File,
	io::{BufReader, Read},
	path::Path,
	sync::{Arc, Mutex},
};
use tauri::{State, WebviewWindow};

mod raster;

// One decoder across all windows bounds peak scratch memory even for large imports.
static DECODER: Mutex<()> = Mutex::new(());
const MAX_DOCUMENT_BYTES: u64 = 32 * 1024 * 1024;
const MAX_INSTANCES: usize = 192;
const MAX_MESHES: usize = 16;

#[tauri::command]
pub async fn editor_asset_thumbnail(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	expected_generation: u64,
	path: String,
	material: bool,
	orbit: Option<[i16; 2]>,
) -> Result<Option<String>, String> {
	trusted_window(&window)?;
	let shared = Arc::clone(&state.editor);
	tauri::async_runtime::spawn_blocking(move || {
		let _decoder = DECODER.lock().unwrap_or_else(|poison| poison.into_inner());
		let scope = || {
			let slot = shared.lock().map_err(|_| "Editor state lock failed")?;
			let workspace = slot
				.as_ref()
				.filter(|w| w.generation == expected_generation)
				.ok_or("Thumbnail belongs to a previous workspace")?;
			let scene = workspace
				.backend
				.session()
				.project()
				.scenes
				.iter()
				.any(|s| s.asset_path() == path);
			Ok::<_, String>((workspace.asset_root.clone(), scene))
		};
		let (root, scene) = scope()?;
		let image = preview(&root, &path, scene, material, orbit)?;
		let result = image
			.map(|pixels| {
				let mut bytes = Vec::new();
				PngEncoder::new(&mut bytes)
					.write_image(
						&pixels,
						pixels.width(),
						pixels.height(),
						image::ExtendedColorType::Rgba8,
					)
					.map_err(|e| e.to_string())?;
				Ok::<_, String>(format!("data:image/png;base64,{}", STANDARD.encode(bytes)))
			})
			.transpose()?;
		if scope()? != (root, scene) {
			return Ok(None);
		}
		Ok(result)
	})
	.await
	.map_err(|e| format!("Asset thumbnail worker failed: {e}"))?
}

fn preview(
	root: &Path,
	path: &str,
	scene: bool,
	material: bool,
	orbit: Option<[i16; 2]>,
) -> Result<Option<RgbaImage>, String> {
	let catalog = load_catalog(root)?;
	let kind = if scene {
		AssetKind::Scene
	} else {
		catalog
			.by_path(path)
			.filter(|a| a.path == path)
			.ok_or("Thumbnail requires a catalogued asset")?
			.kind
	};
	let file = asset_path(root, path, true)?;
	let mut studio = raster::Studio::new(orbit);
	match kind {
		AssetKind::Texture | AssetKind::SkyPanorama => return texture(&file).map(Some),
		AssetKind::Model => studio.add(
			load_mesh_in_root(&file, root, 0).map_err(|e| e.to_string())?,
			&[(Mat4::IDENTITY, None)],
		),
		AssetKind::Prefab => {
			let source = load_prefab_source(root, path)?;
			gather(root, &catalog, &source.prefab.expanded_entities()?, &mut studio);
		}
		AssetKind::Scene => {
			let mut source = String::new();
			File::open(&file)
				.map_err(|e| e.to_string())?
				.take(MAX_DOCUMENT_BYTES + 1)
				.read_to_string(&mut source)
				.map_err(|e| e.to_string())?;
			if source.len() as u64 > MAX_DOCUMENT_BYTES {
				return Ok(None);
			}
			gather(root, &catalog, &SceneData::from_json(&source)?.entities, &mut studio);
		}
		_ => return Ok(None),
	}
	Ok(studio.finish(material))
}

fn texture(file: &Path) -> Result<RgbaImage, String> {
	let file = File::open(file).map_err(|e| e.to_string())?;
	let mut reader = image::ImageReader::new(BufReader::new(file.take(64 * 1024 * 1024)))
		.with_guessed_format()
		.map_err(|e| e.to_string())?;
	let mut limits = image::Limits::default();
	limits.max_image_width = Some(16384);
	limits.max_image_height = Some(16384);
	limits.max_alloc = Some(128 * 1024 * 1024);
	reader.limits(limits);
	let pixels = reader.decode().map_err(|e| e.to_string())?;
	Ok(pixels.thumbnail(160, 160).to_rgba8())
}

fn mesh<'a>(
	catalog: &'a AssetCatalog,
	entity: &EntityData,
) -> Option<(&'a PersistentAsset, usize)> {
	let asset = if let Some(id) = &entity.asset_id {
		catalog.by_id(id)
	} else {
		catalog.by_path(&entity.model_path)
	}?;
	if asset.kind != AssetKind::Model {
		return None;
	}
	let index = if let Some(id) = &entity.mesh_id {
		asset.mesh_by_id(id)?.index
	} else {
		entity.mesh_index.unwrap_or(0)
	};
	Some((asset, index))
}

fn gather(
	root: &Path,
	catalog: &AssetCatalog,
	entities: &[EntityData],
	studio: &mut raster::Studio,
) {
	let by_key: HashMap<_, _> = entities.iter().map(|e| (&e.key, e)).collect();
	let mut groups: Vec<(&str, usize, Vec<raster::Instance>)> = Vec::new();
	let mut count = 0;
	for e in entities.iter().filter(|e| e.active && e.renderable) {
		let Some((asset, index)) = mesh(catalog, e) else {
			continue;
		};
		let mut world = e.transform.matrix();
		let mut parent = e.parent.as_ref();
		let mut depth = 0;
		while let Some(p) = parent.and_then(|key| by_key.get(key)) {
			if !p.active || depth >= 128 {
				break;
			}
			world = p.transform.matrix() * world;
			parent = p.parent.as_ref();
			depth += 1;
		}
		if parent.is_some() || !world.is_finite() {
			continue;
		}
		let group = match groups
			.iter()
			.position(|(path, i, _)| *path == asset.path && *i == index)
		{
			Some(i) => i,
			None if groups.len() < MAX_MESHES => {
				groups.push((&asset.path, index, Vec::new()));
				groups.len() - 1
			}
			None => continue,
		};
		groups[group]
			.2
			.push((world, e.material.as_ref().map(|m| m.base_color_factor)));
		count += 1;
		if count >= MAX_INSTANCES {
			break;
		}
	}
	for (path, index, instances) in groups {
		if studio.full() {
			break;
		}
		let Ok(file) = asset_path(root, path, true) else {
			continue;
		};
		if let Ok(parts) = load_mesh_in_root(&file, root, index) {
			studio.add(parts, &instances)
		}
	}
}

#[cfg(test)]
#[path = "../../../tests/unit/commands/editor/asset_thumbnail.rs"]
mod tests;
