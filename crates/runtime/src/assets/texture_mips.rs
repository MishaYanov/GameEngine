//! Checked RGBA8 mip recipes for authored material textures.

use glam::DVec3;

const MAX_TEXTURE_SIDE: u32 = 16_384;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MipRecipe {
	Srgb,
	Linear,
	TangentNormal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MipExtent {
	pub width: u32,
	pub height: u32,
	pub bytes: usize,
}

pub struct MipLevel {
	pub extent: MipExtent,
	pub rgba8: Vec<u8>,
}

/// Calculate the entire allocation including level zero before building images.
pub fn mip_layout(width: u32, height: u32, byte_budget: usize) -> Result<Vec<MipExtent>, String> {
	if !(1..=MAX_TEXTURE_SIDE).contains(&width) || !(1..=MAX_TEXTURE_SIDE).contains(&height) {
		return Err("Texture mip dimensions are outside their supported range".into());
	}
	let (mut width, mut height) = (width, height);
	let mut levels = Vec::new();
	let mut remaining = byte_budget;
	loop {
		let bytes = (width as usize)
			.checked_mul(height as usize)
			.and_then(|size| size.checked_mul(4))
			.ok_or("Texture mip byte count overflowed")?;
		remaining = remaining
			.checked_sub(bytes)
			.ok_or("Texture mip chain exceeds its allocation budget")?;
		levels.push(MipExtent {
			width,
			height,
			bytes,
		});
		if width == 1 && height == 1 {
			break;
		}
		width = (width / 2).max(1);
		height = (height / 2).max(1);
	}
	Ok(levels)
}

/// Generate the smaller levels. The caller retains the original level zero.
pub fn generate_mips(
	width: u32,
	height: u32,
	rgba8: &[u8],
	recipe: MipRecipe,
	byte_budget: usize,
) -> Result<Vec<MipLevel>, String> {
	let layout = mip_layout(width, height, byte_budget)?;
	if rgba8.len() != layout[0].bytes {
		return Err("Texture pixels do not match the declared RGBA8 extent".into());
	}
	let srgb_to_linear: [f64; 256] = std::array::from_fn(|index| {
		let value = index as f64 / 255.0;
		if value <= 0.04045 {
			value / 12.92
		} else {
			((value + 0.055) / 1.055).powf(2.4)
		}
	});
	let mut levels: Vec<MipLevel> = Vec::with_capacity(layout.len() - 1);
	for pair in layout.windows(2) {
		let pixels = levels.last().map_or(rgba8, |level| level.rgba8.as_slice());
		let reduced = reduce(pair[0], pair[1], pixels, recipe, &srgb_to_linear)?;
		levels.push(MipLevel {
			extent: pair[1],
			rgba8: reduced,
		});
	}
	Ok(levels)
}

fn reduce(
	source: MipExtent,
	target: MipExtent,
	pixels: &[u8],
	recipe: MipRecipe,
	srgb: &[f64; 256],
) -> Result<Vec<u8>, String> {
	let mut result = Vec::new();
	result
		.try_reserve_exact(target.bytes)
		.map_err(|error| error.to_string())?;
	let total_weight = f64::from(source.width) * f64::from(source.height);
	for z in 0..target.height {
		let rows = filter_span(z, source.height, target.height);
		for x in 0..target.width {
			let columns = filter_span(x, source.width, target.width);
			let mut sum = [0.0; 4];
			for (row, weight_z) in rows.clone() {
				for (column, weight_x) in columns.clone() {
					let index = ((row * source.width + column) * 4) as usize;
					let weight = f64::from(weight_x * weight_z);
					for channel in 0..4 {
						let byte = pixels[index + channel];
						let sample = if channel < 3 && recipe == MipRecipe::Srgb {
							srgb[usize::from(byte)]
						} else {
							f64::from(byte) / 255.0
						};
						sum[channel] += sample * weight;
					}
				}
			}
			let [red, green, blue, alpha] = sum.map(|channel| channel / total_weight);
			let channels = match recipe {
				MipRecipe::Srgb => [red, green, blue].map(linear_to_srgb),
				MipRecipe::Linear => [red, green, blue].map(byte),
				MipRecipe::TangentNormal => {
					let normal = DVec3::new(red, green, blue) * 2.0 - DVec3::ONE;
					let normal = if normal.length_squared() <= 1.0e-12 {
						DVec3::Z
					} else {
						normal.normalize()
					};
					(normal * 0.5 + DVec3::splat(0.5)).to_array().map(byte)
				}
			};
			result.extend([channels[0], channels[1], channels[2], byte(alpha)]);
		}
	}
	Ok(result)
}

/// Represent fractional overlaps exactly in units of the destination dimension.
fn filter_span(index: u32, source: u32, target: u32) -> impl Clone + Iterator<Item = (u32, u32)> {
	let left = index * source;
	let right = (index + 1) * source;
	(left / target..right.div_ceil(target)).map(move |sample| {
		let overlap = right.min((sample + 1) * target) - left.max(sample * target);
		(sample, overlap)
	})
}

fn byte(value: f64) -> u8 {
	(value.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn linear_to_srgb(value: f64) -> u8 {
	byte(if value <= 0.0031308 {
		value * 12.92
	} else {
		1.055 * value.powf(1.0 / 2.4) - 0.055
	})
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn mip_layout_uses_vulkan_extents_and_checks_the_full_chain() {
		assert_eq!(
			mip_layout(9, 5, 224)
				.unwrap()
				.into_iter()
				.map(|level| (level.width, level.height, level.bytes))
				.collect::<Vec<_>>(),
			[(9, 5, 180), (4, 2, 32), (2, 1, 8), (1, 1, 4)]
		);
		assert!(mip_layout(9, 5, 223).is_err());
		assert!(mip_layout(0, 1, usize::MAX).is_err());
		assert!(generate_mips(1, 1, &[], MipRecipe::Linear, 4).is_err());
	}

	#[test]
	fn odd_edges_receive_area_weight_including_a_split_center_pixel() {
		let row = [0, 0, 255, 0, 255]
			.map(|value| [value, value, value, 255])
			.concat();
		let levels = generate_mips(5, 1, &row, MipRecipe::Linear, 32).unwrap();
		assert_eq!(levels[0].rgba8, [51, 51, 51, 255, 153, 153, 153, 255]);
		assert_eq!(levels[1].rgba8, [102, 102, 102, 255]);
	}

	#[test]
	fn rgb_averages_in_linear_light_and_alpha_is_always_linear() {
		let rgba8 = [0, 0, 0, 0, 255, 255, 255, 255];
		let srgb = generate_mips(2, 1, &rgba8, MipRecipe::Srgb, 12).unwrap();
		let linear = generate_mips(2, 1, &rgba8, MipRecipe::Linear, 12).unwrap();
		assert_eq!(srgb[0].rgba8, [188, 188, 188, 128]);
		assert_eq!(linear[0].rgba8, [128; 4]);
	}

	#[test]
	fn tangent_normals_renormalize_with_a_neutral_fallback() {
		let cancel = [255, 128, 128, 255, 0, 127, 127, 255];
		let result = generate_mips(2, 1, &cancel, MipRecipe::TangentNormal, 12).unwrap();
		assert_eq!(result[0].rgba8, [128, 128, 255, 255]);
		let diagonal = [255, 128, 128, 255, 128, 255, 128, 255];
		let result = generate_mips(2, 1, &diagonal, MipRecipe::TangentNormal, 12).unwrap();
		assert_eq!(result[0].rgba8, [218, 218, 128, 255]);
	}
}
