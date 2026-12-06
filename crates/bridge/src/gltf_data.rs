//! Bounded decoding for embedded glTF buffer and image data.

pub const MAX_RESOURCE_BYTES: usize = 64 * 1024 * 1024;

pub fn decode(uri: &str, budget: usize) -> Result<Vec<u8>, String> {
	let data = uri.strip_prefix("data:").ok_or("Expected a data URI")?;
	let (_, encoded) = data.split_once(";base64,").ok_or("Unsupported glTF data URI")?;
	let limit = MAX_RESOURCE_BYTES.min(budget);
	if encoded.len() > limit.div_ceil(3) * 4 {
		return Err("glTF data URI exceeds its byte limit".into());
	}
	let bytes = base64::decode(encoded).map_err(|error| error.to_string())?;
	if bytes.len() > limit {
		return Err("Decoded glTF data exceeds its byte limit".into());
	}
	Ok(bytes)
}

/// Validate a selected encoded image and return its bounded logical RGBA8 size.
pub fn validate_image(encoded: &[u8], budget: usize) -> Result<usize, String> {
	let format = image::guess_format(encoded).map_err(|error| error.to_string())?;
	if !matches!(format, image::ImageFormat::Png | image::ImageFormat::Jpeg) {
		return Err("glTF material images require PNG or JPEG".into());
	}
	let mut reader = image::ImageReader::with_format(std::io::Cursor::new(encoded), format);
	let mut limits = image::Limits::default();
	limits.max_image_width = Some(4096);
	limits.max_image_height = Some(4096);
	limits.max_alloc = Some(MAX_RESOURCE_BYTES.min(budget) as u64);
	reader.limits(limits);
	let image = reader.decode().map_err(|error| error.to_string())?;
	let bytes = image.width() as usize * image.height() as usize * 4;
	if bytes > budget {
		return Err("Decoded glTF material images exceed their byte budget".into());
	}
	Ok(bytes)
}
