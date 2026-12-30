use std::{collections::HashSet, path::Path, sync::Arc};

use renderer::{
	MAX_MIP_UPLOAD_BYTES, Rgba8MipUpload, TextureColorSpace, WindowRenderer,
	vulkan::{Vertex, VulkanTexture},
};

use super::{AssetManager, AssetManagerError};
use crate::assets::{
	ImageAsset, MeshData,
	gltf_loader::{ImportedNormalMap, ImportedPrimitive},
	texture_mips::{MipRecipe, generate_mips, mip_layout},
};

pub(super) const MATERIAL_PREFIX: &str = "gltf-material:";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum TextureSampling {
	Base(TextureColorSpace),
	Mips(MipRecipe),
}

impl TextureSampling {
	pub(super) fn normal(trilinear: bool) -> Self {
		if trilinear {
			Self::Mips(MipRecipe::TangentNormal)
		} else {
			Self::Base(TextureColorSpace::Linear)
		}
	}

	pub(super) fn bytes(
		self,
		width: u32,
		height: u32,
		base_bytes: usize,
	) -> Result<usize, AssetManagerError> {
		match self {
			Self::Base(_) => Ok(base_bytes),
			Self::Mips(_) => mip_bytes(width, height),
		}
	}

	pub(super) fn material_key(self, image: &ImageAsset) -> String {
		let digest = image.content_digest();
		match self {
			Self::Base(space) => format!("{MATERIAL_PREFIX}{space:?}:{digest}"),
			Self::Mips(recipe) => format!("{MATERIAL_PREFIX}mips:{recipe:?}:{digest}"),
		}
	}
}

pub(super) fn mip_bytes(width: u32, height: u32) -> Result<usize, AssetManagerError> {
	let layout = mip_layout(width, height, MAX_MIP_UPLOAD_BYTES)
		.map_err(AssetManagerError::ResourceBudget)?;
	Ok(layout.iter().map(|level| level.bytes).sum())
}

enum PendingUpload<'a> {
	Mesh {
		id: String,
		data: &'a MeshData,
		bytes: usize,
	},
	Texture {
		id: String,
		image: &'a ImageAsset,
		color_space: TextureColorSpace,
	},
}

impl PendingUpload<'_> {
	fn bytes(&self) -> usize {
		match self {
			Self::Mesh { bytes, .. } => *bytes,
			Self::Texture { image, .. } => image.pixels().len(),
		}
	}
}

impl AssetManager {
	pub(super) fn preflight_model_upload(
		&mut self,
		path: &Path,
		parts: &[ImportedPrimitive],
	) -> Result<(), AssetManagerError> {
		let mut bytes = 0usize;
		let mut entries = 0usize;
		let mut images = HashSet::new();
		for part in parts {
			let mesh_key = format!(
				"{}#mesh:{}#primitive:{}",
				path.display(),
				part.mesh_index,
				part.primitive_index
			);
			if !self.meshes.contains_key(&mesh_key) {
				bytes = bytes.checked_add(mesh_bytes(&part.mesh)?).ok_or_else(|| {
					AssetManagerError::ResourceBudget("mesh byte count overflow".into())
				})?;
				entries += 1;
			}
			for (id, image, sampling) in primitive_textures(part) {
				if !self.image_textures.contains_key(&id) && images.insert(id) {
					let size = match image {
						Some(image) => {
							sampling.bytes(image.width(), image.height(), image.pixels().len())?
						}
						None => 4,
					};
					bytes = bytes.checked_add(size).ok_or_else(|| {
						AssetManagerError::ResourceBudget("texture byte count overflow".into())
					})?;
					entries += 1;
				}
			}
		}
		self.gpu_budget.admit(bytes, entries)
	}

	pub(super) fn upload_model_resources(
		&mut self,
		renderer: &WindowRenderer,
		path: &Path,
		parts: &[ImportedPrimitive],
	) -> Result<(), AssetManagerError> {
		let white = ImageAsset::from_rgba8(1, 1, vec![255; 4])?;
		let mut pending = Vec::new();
		let mut images = HashSet::new();
		for part in parts {
			let mesh_id = format!(
				"{}#mesh:{}#primitive:{}",
				path.display(),
				part.mesh_index,
				part.primitive_index
			);
			if !self.meshes.contains_key(&mesh_id) {
				pending.push(PendingUpload::Mesh {
					id: mesh_id,
					data: &part.mesh,
					bytes: mesh_bytes(&part.mesh)?,
				});
			}
			for (id, image, sampling) in primitive_textures(part) {
				if !self.image_textures.contains_key(&id) && images.insert(id.clone()) {
					let image = image.unwrap_or(&white);
					// The batch API only uploads level zero. Submit full chains separately.
					match sampling {
						TextureSampling::Base(color_space) => {
							pending.push(PendingUpload::Texture {
								id,
								image,
								color_space,
							})
						}
						TextureSampling::Mips(recipe) => {
							self.load_mips_with_key(renderer, id, image, recipe)?;
						}
					}
				}
			}
		}
		let mut remaining = pending.as_slice();
		while !remaining.is_empty() {
			let count = next_upload_batch_len(remaining.iter().map(PendingUpload::bytes));
			let (batch, tail) = remaining.split_at(count);
			if batch[0].bytes() > renderer::MAX_UPLOAD_BATCH_BYTES {
				// A single asset retains the established larger upload allowance.
				match &batch[0] {
					PendingUpload::Mesh { id, data, .. } => {
						self.load_mesh(renderer, id.clone(), data)?;
					}
					PendingUpload::Texture {
						id,
						image,
						color_space,
					} => {
						self.load_image_texture_in_color_space(
							renderer,
							id.clone(),
							image,
							*color_space,
						)?;
					}
				}
			} else {
				let meshes: Vec<_> = batch
					.iter()
					.filter_map(|upload| match upload {
						PendingUpload::Mesh { data, .. } => Some(renderer::MeshUpload {
							vertices: data.vertices(),
							indices: data.indices(),
						}),
						_ => None,
					})
					.collect();
				let textures: Vec<_> = batch
					.iter()
					.filter_map(|upload| match upload {
						PendingUpload::Texture {
							image, color_space, ..
						} => Some(renderer::Rgba8UploadWithColorSpace {
							width: image.width(),
							height: image.height(),
							pixels: image.pixels(),
							color_space: *color_space,
						}),
						_ => None,
					})
					.collect();
				let uploaded = renderer
					.upload_batch_with_color_space(&meshes, &textures)
					.map_err(AssetManagerError::Upload)?;
				let mut meshes = uploaded.meshes.into_iter();
				let mut textures = uploaded.textures.into_iter();
				// Upload completion owns all staging/fence handling; only completed
				// resources become visible in caches. Earlier chunks stay reusable if
				// a later chunk fails, matching individual-upload cache semantics.
				for upload in batch {
					let bytes = upload.bytes();
					match upload {
						PendingUpload::Mesh { id, .. } => {
							let mesh = Arc::new(meshes.next().expect("one mesh per upload"));
							mesh.set_debug_label(id);
							self.gpu_budget.track_mesh(&mesh, bytes);
							self.meshes.insert(id.clone(), mesh);
						}
						PendingUpload::Texture { id, .. } => {
							let texture =
								Arc::new(textures.next().expect("one texture per upload"));
							texture.set_debug_label(id);
							self.gpu_budget.track_texture(&texture, bytes);
							self.image_textures.insert(id.clone(), texture);
						}
					}
				}
			}
			remaining = tail;
		}
		Ok(())
	}

	pub(super) fn load_mips_with_key(
		&mut self,
		renderer: &WindowRenderer,
		id: String,
		image: &ImageAsset,
		recipe: MipRecipe,
	) -> Result<Arc<VulkanTexture>, AssetManagerError> {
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

pub(super) fn color_image_key(part: &ImportedPrimitive) -> String {
	part.material.base_color_image.as_ref().map_or_else(
		|| "builtin:white".to_owned(),
		|image| TextureSampling::Base(TextureColorSpace::Srgb).material_key(image),
	)
}

pub(super) fn normal_image_key(normal: &ImportedNormalMap) -> String {
	TextureSampling::normal(normal.trilinear).material_key(&normal.image)
}

fn primitive_textures(
	part: &ImportedPrimitive,
) -> impl Iterator<Item = (String, Option<&ImageAsset>, TextureSampling)> {
	let normal = part.normal_map.as_ref().map(|normal| {
		(
			normal_image_key(normal),
			Some(&normal.image),
			TextureSampling::normal(normal.trilinear),
		)
	});
	std::iter::once((
		color_image_key(part),
		part.material.base_color_image.as_ref(),
		TextureSampling::Base(TextureColorSpace::Srgb),
	))
	.chain(normal)
}

fn next_upload_batch_len(sizes: impl Iterator<Item = usize>) -> usize {
	let mut bytes = 0usize;
	let mut count = 0;
	for size in sizes.take(renderer::MAX_UPLOAD_BATCH_RESOURCES) {
		if size > renderer::MAX_UPLOAD_BATCH_BYTES {
			return count.max(1);
		}
		if bytes > renderer::MAX_UPLOAD_BATCH_BYTES - size {
			break;
		}
		bytes += size;
		count += 1;
	}
	count
}

pub(super) fn mesh_bytes(data: &MeshData) -> Result<usize, AssetManagerError> {
	data.vertices()
		.len()
		.checked_mul(std::mem::size_of::<Vertex>())
		.and_then(|vertices| {
			data.indices()
				.len()
				.checked_mul(std::mem::size_of::<u32>())
				.and_then(|indices| vertices.checked_add(indices))
		})
		.ok_or_else(|| AssetManagerError::ResourceBudget("mesh byte count overflow".into()))
}

#[cfg(test)]
#[path = "../../../tests/unit/assets/asset_manager/upload.rs"]
mod tests;
