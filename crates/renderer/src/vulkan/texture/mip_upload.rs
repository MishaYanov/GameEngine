//! Validate a complete encoded RGBA8 chain and plan its staging copies.

use std::{error::Error, fmt};

use ash::vk;

use super::TextureColorSpace;

/// Upper bound on the single mapped staging buffer for a complete chain.
pub const MAX_MIP_UPLOAD_BYTES: usize = 192 * 1024 * 1024;

/// Encoded levels in Vulkan mip order, including the original image at level zero.
/// The chain halves each dimension independently, rounding down to at least one.
/// RGB uses the declared color space and alpha always uses a linear encoding.
#[derive(Debug, Clone, Copy)]
pub struct Rgba8MipUpload<'a> {
	pub width: u32,
	pub height: u32,
	pub levels: &'a [&'a [u8]],
	pub color_space: TextureColorSpace,
}

impl Rgba8MipUpload<'_> {
	/// Validate the sizes and return their combined logical byte cost. Device
	/// allocation can be larger due to image tiling or memory alignment.
	pub fn payload_bytes(&self) -> Result<usize, MipUploadError> {
		self.visit_levels(u32::MAX, |_| {})
	}

	pub(super) fn plan(&self, max_image_side: u32) -> Result<MipUploadPlan, MipUploadError> {
		let mut regions = Vec::new();
		let payload_bytes = self.visit_levels(max_image_side, |region| regions.push(region))?;
		Ok(MipUploadPlan {
			payload_bytes,
			regions,
		})
	}

	fn visit_levels(
		&self,
		max_image_side: u32,
		mut visit: impl FnMut(vk::BufferImageCopy),
	) -> Result<usize, MipUploadError> {
		let mut width = self.width;
		let mut height = self.height;
		if !(1..=max_image_side).contains(&width) || !(1..=max_image_side).contains(&height) {
			return Err(MipUploadError::Dimensions {
				width,
				height,
				max_image_side,
			});
		}
		let expected_levels = (width.max(height).ilog2() + 1) as usize;
		if self.levels.len() != expected_levels {
			return Err(MipUploadError::LevelCount {
				expected: expected_levels,
				actual: self.levels.len(),
			});
		}

		let mut offset = 0usize;
		for (index, level) in self.levels.iter().enumerate() {
			let size = (width as usize)
				.checked_mul(height as usize)
				.and_then(|texels| texels.checked_mul(4))
				.ok_or(MipUploadError::SizeOverflow)?;
			if level.len() != size {
				return Err(MipUploadError::PixelCount {
					level: index,
					expected: size,
					actual: level.len(),
				});
			}
			// Each RGBA8 texel contributes four bytes, so the cumulative offset
			// stays aligned to both Vulkan's texel block and transfer requirements.
			visit(
				vk::BufferImageCopy::default()
					.buffer_offset(offset as vk::DeviceSize)
					.image_subresource(
						vk::ImageSubresourceLayers::default()
							.aspect_mask(vk::ImageAspectFlags::COLOR)
							.mip_level(index as u32)
							.layer_count(1),
					)
					.image_extent(vk::Extent3D {
						width,
						height,
						depth: 1,
					}),
			);
			offset = offset
				.checked_add(size)
				.ok_or(MipUploadError::SizeOverflow)?;
			if offset > MAX_MIP_UPLOAD_BYTES {
				return Err(MipUploadError::StagingBudget);
			}
			width = (width / 2).max(1);
			height = (height / 2).max(1);
		}
		Ok(offset)
	}
}

pub(super) struct MipUploadPlan {
	pub(super) payload_bytes: usize,
	pub(super) regions: Vec<vk::BufferImageCopy>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum MipUploadError {
	Dimensions {
		width: u32,
		height: u32,
		max_image_side: u32,
	},
	LevelCount {
		expected: usize,
		actual: usize,
	},
	PixelCount {
		level: usize,
		expected: usize,
		actual: usize,
	},
	SizeOverflow,
	StagingBudget,
}

impl fmt::Display for MipUploadError {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		match *self {
			Self::Dimensions {
				width,
				height,
				max_image_side,
			} => write!(
				formatter,
				"Mip chain extent {width}×{height} requires both sides in 1..={max_image_side}"
			),
			Self::LevelCount { expected, actual } => write!(
				formatter,
				"Expected {expected} consecutive levels through 1×1 for the mip chain, got {actual}"
			),
			Self::PixelCount {
				level,
				expected,
				actual,
			} => write!(
				formatter,
				"Mip level {level} requires {expected} RGBA8 bytes, got {actual}"
			),
			Self::SizeOverflow => write!(formatter, "Mip chain exceeds the supported byte count"),
			Self::StagingBudget => write!(formatter, "Mip upload staging exceeds 192 MiB"),
		}
	}
}

impl Error for MipUploadError {}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn odd_rectangular_chain_packs_staging_offsets_by_subresource() {
		let upload = Rgba8MipUpload {
			width: 9,
			height: 5,
			levels: &[&[0; 180], &[0; 32], &[0; 8], &[0; 4]],
			color_space: TextureColorSpace::Srgb,
		};
		let plan = upload.plan(16).unwrap();
		assert_eq!(upload.payload_bytes(), Ok(224));
		assert_eq!(plan.payload_bytes, 224);
		assert_eq!(plan.regions.len(), 4);
		for (index, (&(offset, width, height), region)) in
			[(0, 9, 5), (180, 4, 2), (212, 2, 1), (220, 1, 1)]
				.iter()
				.zip(&plan.regions)
				.enumerate()
		{
			assert_eq!(region.buffer_offset, offset);
			assert_eq!(region.buffer_row_length, 0);
			assert_eq!(region.buffer_image_height, 0);
			assert_eq!(
				region.image_subresource.aspect_mask,
				vk::ImageAspectFlags::COLOR
			);
			assert_eq!(region.image_subresource.mip_level, index as u32);
			assert_eq!(region.image_subresource.base_array_layer, 0);
			assert_eq!(region.image_subresource.layer_count, 1);
			assert_eq!(
				region.image_extent,
				vk::Extent3D {
					width,
					height,
					depth: 1
				}
			);
		}
	}

	#[test]
	fn invalid_lengths_and_device_sizes_fail_before_staging() {
		let mut upload = Rgba8MipUpload {
			width: 1,
			height: 5,
			levels: &[&[0; 20], &[0; 8]],
			color_space: TextureColorSpace::Linear,
		};
		assert_eq!(
			upload.payload_bytes(),
			Err(MipUploadError::LevelCount {
				expected: 3,
				actual: 2
			})
		);
		upload.levels = &[&[0; 20], &[0; 12], &[0; 4]];
		assert_eq!(
			upload.payload_bytes(),
			Err(MipUploadError::PixelCount {
				level: 1,
				expected: 8,
				actual: 12
			})
		);
		upload.levels = &[&[0; 20], &[0; 8], &[0; 4]];
		assert_eq!(upload.payload_bytes(), Ok(32));
		assert!(matches!(
			upload.plan(4),
			Err(MipUploadError::Dimensions { height: 5, .. })
		));
		upload.width = 0;
		assert!(matches!(
			upload.payload_bytes(),
			Err(MipUploadError::Dimensions { width: 0, .. })
		));
	}

	#[test]
	fn single_texel_is_a_complete_chain_and_large_extents_check_overflow() {
		let mut upload = Rgba8MipUpload {
			width: 1,
			height: 1,
			levels: &[&[0; 4]],
			color_space: TextureColorSpace::Linear,
		};
		assert_eq!(upload.plan(1).unwrap().regions[0].buffer_offset, 0);
		let levels = [&[][..]; 32];
		upload.width = u32::MAX;
		upload.height = u32::MAX;
		upload.levels = &levels;
		assert_eq!(upload.payload_bytes(), Err(MipUploadError::SizeOverflow));
	}
}
