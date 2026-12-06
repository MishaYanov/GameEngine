//! Scan glTF mesh metadata and resolve payload URIs.

use engine_core::asset_catalog::CATALOG_FILE;
use std::{borrow::Cow, collections::BTreeSet};

use super::{Closure, MAX_URI_EDGES, Path, PathBuf};

impl Closure<'_> {
	pub(super) fn capture_uri(&mut self, model: &Path, uri: &str) -> Result<(), String> {
		if self.uri_edges == MAX_URI_EDGES {
			return Err("Model dependency closure exceeds 100000 URI edges".into());
		}
		self.uri_edges += 1;
		if let Some(path) = uri_path(model, uri)? {
			if path == Path::new(CATALOG_FILE)
				|| (cfg!(windows) && path.to_string_lossy().eq_ignore_ascii_case(CATALOG_FILE))
			{
				return Err(
					"Model dependencies cannot reference reserved root asset-catalog.json metadata"
						.into(),
				);
			}
			let path = self.key(&path)?;
			if path == Path::new(CATALOG_FILE)
				|| (cfg!(windows) && path.to_string_lossy().eq_ignore_ascii_case(CATALOG_FILE))
			{
				return Err(
					"Model dependencies cannot reference reserved root asset-catalog.json metadata"
						.into(),
				);
			}
			// Capture source bytes once. Every later stage still verifies the
			// fingerprint before and during its exclusive output copy.
			if !self.files.contains_key(&path) {
				self.file(&path)?;
			}
		}
		Ok(())
	}

	pub(super) fn model(&mut self, relative: &Path, mesh: Option<usize>) -> Result<(), String> {
		let relative = self.key(relative)?;
		if let Some(count) = self.models.get(&relative) {
			return if mesh.unwrap_or(0) < *count {
				Ok(())
			} else {
				Err("Referenced mesh index is unavailable".into())
			};
		}
		let bytes = self.file(&relative)?;
		let model = bridge::gltf_document::parse(&bytes).map_err(|error| format!("Invalid glTF: {error}"))?;
		let count = model.meshes().count();
		if count > 10_000 || model.buffers().count() > 10_000 || model.images().count() > 10_000 {
			return Err("Model dependency metadata exceeds 10000 entries".into());
		}
		if mesh.unwrap_or(0) >= count {
			return Err("Referenced mesh index is unavailable".into());
		}
		self.models.insert(relative.to_owned(), count);
		let mut uris = Vec::new();
		for buffer in model.buffers() {
			if let gltf::buffer::Source::Uri(uri) = buffer.source() {
				uris.push(uri);
			}
		}
		for image in model.images() {
			if let gltf::image::Source::Uri { uri, .. } = image.source() {
				uris.push(uri);
			}
		}
		for uri in uris {
			self.capture_uri(&relative, uri)?;
		}
		Ok(())
	}

	pub(super) fn pbr_mesh(&mut self, relative: &Path, mesh_index: usize, weathering: bool) -> Result<(), String> {
		use bridge::pbr_material::{inspect_primitive, validate_geometry_ranges, validate_uv_ranges};

		let key = (self.key(relative)?, mesh_index, weathering);
		if self.pbr_meshes.contains(&key) {
			return Ok(());
		}
		let bytes = self.file(&key.0)?;
		let model = bridge::gltf_document::parse(&bytes).map_err(|error| format!("Invalid PBR model: {error}"))?;
		if model.skins().len() != 0 {
			return Err("Physically based material overrides require a static model".into());
		}
		let mesh = model.meshes().nth(mesh_index).ok_or("Missing PBR mesh")?;
		bridge::pbr_material::preflight_mesh(&mesh)?;
		let mut buffer_budget = 256 * 1024 * 1024usize;
		let buffers = model.buffers().map(|buffer| {
			let source = match buffer.source() {
				gltf::buffer::Source::Bin => Cow::Borrowed(model.blob.as_deref().ok_or("Missing GLB buffer")?),
				gltf::buffer::Source::Uri(uri) => Cow::Owned(self.pbr_resource(&key.0, uri, buffer_budget)?),
			};
			buffer_budget = buffer_budget.checked_sub(source.len()).ok_or("PBR buffers exceed their 256 MiB budget")?;
			if source.len() < buffer.length() {
				return Err("PBR buffer is smaller than its declared length".into());
			}
			Ok::<_, String>(source)
		}).collect::<Result<Vec<_>, _>>()?;
		let buffer_at = |index| buffers.get(index).map(std::borrow::Cow::as_ref);
		let mut required_images = BTreeSet::new();
		for primitive in mesh.primitives() {
			let source = inspect_primitive(&primitive, mesh_index, weathering)?;
			validate_uv_ranges(&primitive, &source, buffer_at)?;
			validate_geometry_ranges(&primitive, &source, buffer_at)?;
			required_images.extend(source.image_indices());
		}
		for image in model.images().filter(|image| required_images.contains(&image.index())) {
			let image_key = (key.0.clone(), image.index());
			if self.pbr_images.contains(&image_key) {
				continue;
			}
			let bytes = match image.source() {
				gltf::image::Source::Uri { uri, .. } => Cow::Owned(self.pbr_resource(&key.0, uri, buffer_budget)?),
				gltf::image::Source::View { view, .. } => {
					let end = view.offset().checked_add(view.length()).ok_or("PBR image range overflow")?;
					Cow::Borrowed(buffer_at(view.buffer().index())
						.and_then(|buffer| buffer.get(view.offset()..end))
						.ok_or("PBR image extends outside its declared model buffer")?)
				}
			};
			let decoded = bridge::gltf_data::validate_image(&bytes, buffer_budget)?;
			buffer_budget -= decoded;
			self.pbr_images.insert(image_key);
		}
		self.pbr_meshes.insert(key);
		Ok(())
	}

	fn pbr_resource(&mut self, model_path: &Path, uri: &str, budget: usize) -> Result<Vec<u8>, String> {
		let Some(relative) = uri_path(model_path, uri)? else {
			return bridge::gltf_data::decode(uri, budget);
		};
		let relative = self.key(&relative)?;
		let recorded = self.files.get(&relative).ok_or("PBR resource was missing from export dependencies")?;
		if recorded.bytes > budget as u64 {
			return Err("PBR resources exceed their 256 MiB budget".into());
		}
		self.file(&relative)
	}
}

fn uri_path(model: &Path, uri: &str) -> Result<Option<PathBuf>, String> {
	if uri.starts_with("data:") {
		return Ok(None);
	}
	let decoded = urlencoding::decode(uri).map_err(|error| error.to_string())?;
	if decoded.contains([':', '\\', '\0']) || Path::new(decoded.as_ref()).is_absolute() {
		return Err("Model dependency must use a relative contained URI".into());
	}
	let mut result = model.parent().unwrap_or(Path::new("")).to_path_buf();
	for component in Path::new(decoded.as_ref()).components() {
		match component {
			std::path::Component::Normal(value) => result.push(value),
			std::path::Component::CurDir => {}
			std::path::Component::ParentDir => {
				if !result.pop() {
					return Err("Model dependency escapes the asset root".into());
				}
			}
			_ => return Err("Model dependency must be relative".into()),
		}
	}
	Ok(Some(result))
}
