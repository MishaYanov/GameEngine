//! Bind glTF PBR image roles to pixels from the bounded model resource loader.

use std::collections::HashSet;

use bridge::pbr_material::{
	PbrPrimitiveSource, PbrTextures, inspect_primitive, preflight_mesh, validate_geometry_ranges,
	validate_uv_ranges,
};

use super::{GltfLoaderError, charge, rejected, resources::ImageResource};
use crate::assets::ImageAsset;

#[derive(Clone)]
pub(in crate::assets) struct ImportedPbrMaterial {
	pub source: PbrPrimitiveSource,
	pub images: PbrTextures<ImageAsset>,
}

/// Inspect every primitive before decoding any new semantic image. The same
/// source metadata drives the required image list and the final bindings.
pub(super) fn inspect_mesh(
	mesh: &gltf::Mesh<'_>,
	buffers: &[gltf::buffer::Data],
	needs_weathering_uv: bool,
) -> Result<Vec<PbrPrimitiveSource>, GltfLoaderError> {
	preflight_mesh(mesh).map_err(rejected)?;
	mesh.primitives()
		.map(|primitive| {
			let source = inspect_primitive(&primitive, mesh.index(), needs_weathering_uv)
				.map_err(rejected)?;
			let bytes = |index: usize| buffers.get(index).map(|buffer| buffer.0.as_slice());
			validate_uv_ranges(&primitive, &source, bytes).map_err(rejected)?;
			validate_geometry_ranges(&primitive, &source, bytes).map_err(rejected)?;
			Ok(source)
		})
		.collect()
}

/// Reuse the confined resource loader's decoded pixels and the geometry
/// importer's per-mesh image budget. Commit the charge only if all images
/// have been successfully resolved and admitted.
pub(super) fn prepare_images(
	source: PbrPrimitiveSource,
	images: &[ImageResource],
	shared_images: &mut HashSet<usize>,
	budget: &mut usize,
) -> Result<ImportedPbrMaterial, GltfLoaderError> {
	let mut pending = [None; 5];
	let mut next = 0;
	let mut remaining = *budget;
	let mut resolve = |index: Option<usize>| {
		index
			.map(|index| {
				let Some(ImageResource::Decoded(image)) = images.get(index) else {
					return Err(GltfLoaderError::InvalidImageReference(index));
				};
				if !shared_images.contains(&index) && !pending.contains(&Some(index)) {
					charge(&mut remaining, image.pixels().len())?;
					pending[next] = Some(index);
					next += 1;
				}
				Ok(image.clone())
			})
			.transpose()
	};
	let images = PbrTextures {
		base_color_srgb: resolve(source.image_indices.base_color_srgb)?,
		normal_linear: resolve(source.image_indices.normal_linear)?,
		metallic_roughness_linear: resolve(source.image_indices.metallic_roughness_linear)?,
		occlusion_linear: resolve(source.image_indices.occlusion_linear)?,
		emissive_srgb: resolve(source.image_indices.emissive_srgb)?,
	};
	shared_images.extend(pending.into_iter().flatten());
	*budget = remaining;
	Ok(ImportedPbrMaterial { source, images })
}

#[cfg(test)]
#[path = "../../../tests/unit/assets/gltf_loader/pbr.rs"]
mod tests;
