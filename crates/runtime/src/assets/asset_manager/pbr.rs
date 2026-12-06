//! Cache checked material variants and their complete texture mip chains.

use std::{
	collections::{HashMap, HashSet},
	path::Path,
	sync::Arc,
};

use engine_core::{
	asset_catalog::AssetCatalog, asset_registry::AssetRef, material::pbr::PbrMaterialOverride,
};
use renderer::{
	MAX_MIP_UPLOAD_BYTES, Rgba8MipUpload, TextureColorSpace, WindowRenderer,
	vulkan::{PbrMaterialInput, PbrWeathering, VulkanMaterial, VulkanPbrBinding, VulkanTexture},
};

use crate::assets::{
	ImageAsset, Model,
	texture_mips::{MipRecipe, generate_mips, mip_layout},
};

use super::{AssetManager, AssetManagerError, ImportedPrimitive, ModelPart, gpu_budget::GpuBudget};
use crate::assets::gltf_loader::{ImportedPbrMaterial, load_resources_in_root};

#[derive(Default)]
pub(super) struct PbrModelCache {
	models: HashMap<PbrModelKey, Arc<Model>>,
}

#[derive(PartialEq, Eq, Hash)]
pub(super) struct PbrModelKey {
	model: AssetRef,
	source_fingerprint: String,
	external_fingerprint: Option<String>,
	settings: String,
	mask_fingerprint: Option<String>,
}

impl PbrModelKey {
	pub(super) fn new(
		model: AssetRef,
		source_fingerprint: String,
		external_fingerprint: Option<String>,
		settings: &PbrMaterialOverride,
		mask_fingerprint: Option<&str>,
	) -> Result<Self, AssetManagerError> {
		settings.validate().map_err(invalid_material)?;
		// A small, ordered structure. Floating-point options keep inherited and zero distinct.
		let settings =
			serde_json::to_string(settings).map_err(|error| invalid_material(error.to_string()))?;
		Ok(Self {
			model,
			source_fingerprint,
			external_fingerprint,
			settings,
			mask_fingerprint: mask_fingerprint.map(str::to_owned),
		})
	}
}

impl PbrModelCache {
	pub(super) fn get(&self, key: &PbrModelKey) -> Option<Arc<Model>> {
		self.models.get(key).cloned()
	}

	pub(super) fn admit(&mut self) -> Result<(), AssetManagerError> {
		if self.models.len() >= GpuBudget::MAX_RESOURCES {
			self.sweep();
		}
		if self.models.len() >= GpuBudget::MAX_RESOURCES {
			return Err(AssetManagerError::ResourceBudget(
				"Physically based material variant limit reached".into(),
			));
		}
		Ok(())
	}

	pub(super) fn remember(&mut self, key: PbrModelKey, model: &Arc<Model>) {
		self.models.insert(key, Arc::clone(model));
	}

	pub(super) fn remove_source(&mut self, path: &str) {
		self.models.retain(|key, _| key.model.path != path);
	}

	pub(super) fn remap_source(&mut self, source: &str, destination: &str) {
		if source == destination {
			return;
		}
		let old = std::mem::take(&mut self.models);
		self.models.extend(old.into_iter().map(|(mut key, value)| {
			if key.model.path == source {
				key.model.path = destination.to_owned();
			}
			(key, value)
		}));
	}

	pub(super) fn sweep(&mut self) {
		self.models.retain(|_, model| Arc::strong_count(model) > 1);
	}

	pub(super) fn clear(&mut self) {
		self.models.clear();
	}
}

impl AssetManager {
	pub(crate) fn load_pbr_asset(
		&mut self,
		renderer: &WindowRenderer,
		reference: &AssetRef,
		settings: &PbrMaterialOverride,
		catalog: &mut Option<AssetCatalog>,
	) -> Result<Arc<Model>, AssetManagerError> {
		self.load_pbr_asset_with_source(renderer, reference, settings, catalog, None)
	}

	pub(super) fn load_pbr_asset_with_source(
		&mut self,
		renderer: &WindowRenderer,
		reference: &AssetRef,
		settings: &PbrMaterialOverride,
		catalog: &mut Option<AssetCatalog>,
		prepared_source_fingerprint: Option<&str>,
	) -> Result<Arc<Model>, AssetManagerError> {
		let (resolved, model_fingerprint) =
			crate::assets::project_assets::resolve_asset_with_model(
				&self.root,
				reference,
				catalog,
				|asset| asset.map(|asset| asset.fingerprint.clone()),
			)
			.map_err(invalid_material)?;
		let model_fingerprint = prepared_source_fingerprint.or(model_fingerprint.as_deref());
		let mask_entry = settings
			.weathering
			.as_ref()
			.map(|layer| {
				bridge::weathering_mask::entry(
					catalog
						.as_ref()
						.expect("model resolution loaded the catalog"),
					&layer.mask_asset_id,
				)
			})
			.transpose()
			.map_err(invalid_material)?;
		let mesh_index = resolved.mesh_index.unwrap_or(0);
		let cache_reference =
			AssetRef::new(&resolved.path, Some(mesh_index)).map_err(invalid_material)?;
		let mask_fingerprint = mask_entry.map(|entry| entry.fingerprint.as_str());
		if let Some(fingerprint) = model_fingerprint {
			let key = PbrModelKey::new(cache_reference.clone(), fingerprint.to_owned(), None, settings, mask_fingerprint)?;
			if let Some(model) = self.pbr_models.get(&key) {
				return Ok(model);
			}
		}
		self.pbr_models.admit()?;
		let path = self.resolve(&resolved.path)?;
		let mut resources = load_resources_in_root(&path, &self.root)?;
		if model_fingerprint.is_some_and(|hash| hash != resources.source_fingerprint)
		{
			return Err(invalid_material(
				"PBR model source differs from its catalog fingerprint".into(),
			));
		}
		let key = PbrModelKey::new(cache_reference, resources.source_fingerprint.clone(), resources.pbr_external_fingerprint(), settings, mask_fingerprint)?;
		if let Some(model) = self.pbr_models.get(&key) {
			return Ok(model);
		}
		let parts = resources.import_mesh_pbr(mesh_index, mask_entry.is_some())?;
		let mask = mask_entry
			.map(|entry| {
				let (_, image) =
					bridge::weathering_mask::read(&self.root, entry).map_err(invalid_material)?;
				Ok::<_, AssetManagerError>(ImageAsset::from_rgba8(
					image.width,
					image.height,
					image.rgba8,
				)?)
			})
			.transpose()?;
		let white = ImageAsset::from_rgba8(1, 1, vec![255; 4])?;
		self.preflight_pbr_parts(&path, &key, &parts, &white, mask.as_ref())?;
		let mask = mask
			.as_ref()
			.map(|image| self.load_mipped_texture(renderer, image, MipRecipe::Linear))
			.transpose()?;
		let weathering =
			settings
				.weathering
				.as_ref()
				.zip(mask)
				.map(|(layer, mask)| PbrWeathering {
					base_color_linear: layer.base_color_linear,
					metallic_factor: layer.metallic,
					roughness_factor: layer.roughness,
					strength: layer.strength,
					mask,
				});
		let mut uploaded = Vec::with_capacity(parts.len());
		let mut bounds: Option<crate::Bounds3> = None;
		for (part, pbr) in parts {
			if let Some(part_bounds) = crate::Bounds3::from_points(
				part.mesh.vertices().iter().map(|vertex| vertex.position),
			)
			.map_err(invalid_material)?
			{
				bounds = Some(bounds.map_or(part_bounds, |bounds| bounds.union(part_bounds)));
			}
			let mesh = self.load_mesh(renderer, mesh_key(&path, &key, &part), &part.mesh)?;
			let images = &pbr.images;
			let imported = pbr.source;
			let base = self.load_mipped_texture(
				renderer,
				images.base_color_srgb.as_ref().unwrap_or(&white),
				MipRecipe::Srgb,
			)?;
			let mut material =
				VulkanMaterial::new(base, imported.double_sided, imported.base_color_factor)
					.with_surface(part.surface);
			let mut load = |image: Option<&ImageAsset>, recipe| {
				image
					.map(|image| self.load_mipped_texture(renderer, image, recipe))
					.transpose()
			};
			if let Some(normal) = load(images.normal_linear.as_ref(), MipRecipe::TangentNormal)? {
				material = material.with_normal_map(normal, imported.normal_scale);
			}
			let input = PbrMaterialInput {
				metallic_factor: settings.metallic.unwrap_or(imported.metallic_factor),
				roughness_factor: settings.roughness.unwrap_or(imported.roughness_factor),
				occlusion_strength: imported.occlusion_strength,
				emissive_factor: imported.emissive_factor,
				metallic_roughness_map: load(
					images.metallic_roughness_linear.as_ref(),
					MipRecipe::Linear,
				)?,
				occlusion_map: load(images.occlusion_linear.as_ref(), MipRecipe::Linear)?,
				emissive_map: load(images.emissive_srgb.as_ref(), MipRecipe::Srgb)?,
				weathering: weathering.clone(),
			};
			let material = renderer
				.prepare_pbr_material(material, input)
				.map_err(invalid_material)?;
			self.gpu_budget
				.track_pbr(material.pbr_binding().expect("prepared PBR binding"));
			uploaded.push(ModelPart::new(mesh, material));
		}
		let model = Arc::new(Model::with_bounds(uploaded, bounds));
		self.pbr_models.remember(key, &model);
		Ok(model)
	}

	fn preflight_pbr_parts(
		&mut self,
		path: &Path,
		key: &PbrModelKey,
		parts: &[(ImportedPrimitive, ImportedPbrMaterial)],
		white: &ImageAsset,
		mask: Option<&ImageAsset>,
	) -> Result<(), AssetManagerError> {
		let mut bytes = 0usize;
		let mut entries = 0usize;
		let mut seen = HashSet::new();
		let mut reserve = |amount: usize| -> Result<(), AssetManagerError> {
			bytes = bytes.checked_add(amount).ok_or_else(|| {
				AssetManagerError::ResourceBudget("PBR model allocation size overflow".into())
			})?;
			entries += 1;
			Ok(())
		};
		for (part, _) in parts {
			if !self.meshes.contains_key(&mesh_key(path, key, part)) {
				reserve(super::mesh_bytes(&part.mesh)?)?;
			}
			reserve(VulkanPbrBinding::UNIFORM_BYTES)?;
		}
		let images = parts
			.iter()
			.flat_map(|(_, part)| {
				let images = &part.images;
				[
					(
						Some(images.base_color_srgb.as_ref().unwrap_or(white)),
						MipRecipe::Srgb,
					),
					(images.normal_linear.as_ref(), MipRecipe::TangentNormal),
					(images.metallic_roughness_linear.as_ref(), MipRecipe::Linear),
					(images.occlusion_linear.as_ref(), MipRecipe::Linear),
					(images.emissive_srgb.as_ref(), MipRecipe::Srgb),
				]
			})
			.chain(std::iter::once((mask, MipRecipe::Linear)));
		for (image, recipe) in
			images.filter_map(|(image, recipe)| image.map(|image| (image, recipe)))
		{
			let id = mip_key(image, recipe);
			if !self.image_textures.contains_key(&id) && seen.insert(id) {
				let levels = mip_layout(image.width(), image.height(), MAX_MIP_UPLOAD_BYTES)
					.map_err(AssetManagerError::ResourceBudget)?;
				reserve(levels.iter().map(|level| level.bytes).sum())?;
			}
		}
		self.gpu_budget.admit(bytes, entries)
	}

	fn load_mipped_texture(
		&mut self,
		renderer: &WindowRenderer,
		image: &ImageAsset,
		recipe: MipRecipe,
	) -> Result<Arc<VulkanTexture>, AssetManagerError> {
		let id = mip_key(image, recipe);
		if let Some(texture) = self.image_textures.get(&id) {
			return Ok(Arc::clone(texture));
		}
		let width = image.width();
		let height = image.height();
		let layout = mip_layout(width, height, MAX_MIP_UPLOAD_BYTES)
			.map_err(AssetManagerError::ResourceBudget)?;
		let bytes = layout.iter().map(|level| level.bytes).sum();
		self.gpu_budget.admit(bytes, 1)?;
		let mips = generate_mips(width, height, image.pixels(), recipe, bytes)
			.map_err(AssetManagerError::ResourceBudget)?;
		debug_assert!(
			mips.iter()
				.zip(&layout[1..])
				.all(|(level, extent)| level.extent == *extent)
		);
		let levels: Vec<_> = std::iter::once(image.pixels())
			.chain(mips.iter().map(|level| level.rgba8.as_slice()))
			.collect();
		let color_space = match recipe {
			MipRecipe::Srgb => TextureColorSpace::Srgb,
			MipRecipe::Linear | MipRecipe::TangentNormal => TextureColorSpace::Linear,
		};
		let texture = Arc::new(renderer.upload_rgba8_mips(Rgba8MipUpload {
			width,
			height,
			levels: &levels,
			color_space,
		})?);
		texture.set_debug_label(&id);
		self.gpu_budget.track_texture(&texture, bytes);
		self.image_textures.insert(id, Arc::clone(&texture));
		Ok(texture)
	}
}

fn mesh_key(path: &Path, key: &PbrModelKey, part: &ImportedPrimitive) -> String {
	format!(
		"{}#mesh:{}#primitive:{}#pbr:{}:{}",
		path.display(),
		part.mesh_index,
		part.primitive_index,
		key.source_fingerprint,
		key.external_fingerprint.as_deref().unwrap_or_default(),
	)
}

fn mip_key(image: &ImageAsset, recipe: MipRecipe) -> String {
	format!(
		"{}mips:{recipe:?}:{}",
		super::upload::MATERIAL_PREFIX,
		image.content_digest()
	)
}

fn invalid_material(message: String) -> AssetManagerError {
	AssetManagerError::Gltf(crate::assets::gltf_loader::GltfLoaderError::Resource(
		message,
	))
}

/// Check the exact opted-in mesh and weathering mask before publishing an edit.
pub fn validate_pbr_asset(
	root: &Path,
	reference: &AssetRef,
	settings: &PbrMaterialOverride,
) -> Result<(), String> {
	settings.validate()?;
	let mut catalog = None;
	let (reference, fingerprint) = crate::assets::project_assets::resolve_asset_with_model(
		root,
		reference,
		&mut catalog,
		|asset| asset.map(|asset| asset.fingerprint.clone()),
	)?;
	let mut resources = load_resources_in_root(&root.join(&reference.path), root)
		.map_err(|error| error.to_string())?;
	if fingerprint.is_some_and(|hash| hash != resources.source_fingerprint) {
		return Err("PBR model source differs from its catalog fingerprint".into());
	}
	if let Some(layer) = &settings.weathering {
		let mask = bridge::weathering_mask::entry(
			catalog
				.as_ref()
				.expect("model resolution loaded the catalog"),
			&layer.mask_asset_id,
		)?;
		bridge::weathering_mask::read(root, mask)?;
	}
	resources
		.import_mesh_pbr(
			reference.mesh_index.unwrap_or(0),
			settings.weathering.is_some(),
		)
		.map_err(|error| error.to_string())?;
	Ok(())
}
