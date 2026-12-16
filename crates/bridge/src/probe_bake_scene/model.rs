//! Read only the positions, indices and color factors used by the probe bake.

use std::{
	borrow::Cow,
	collections::HashMap,
	path::{Component, Path, PathBuf},
};

use engine_core::{
	asset_catalog::{AssetCatalog, PersistentAsset},
	material::definition::{MaterialLibrary, apply_surface},
	probe_grid::bake::{MAX_PROBE_BAKE_TRIANGLES, ProbeBakeTriangle},
	scene_data::EntityData,
};
use gltf::{buffer::Source, material::AlphaMode, mesh::Mode};

use crate::{
	asset_io::{contained_file, read_bounded, verified_bytes},
	gltf_data::{self, MAX_RESOURCE_BYTES},
	gltf_document,
	pbr_material::validate_probe_geometry_ranges,
};

use super::{check_cancelled, reserve_faces};

const MAX_PROBE_MODEL_JSON_BYTES: usize = 8 * 1024 * 1024;
const MAX_PROBE_MODEL_BYTES: usize = 256 * 1024 * 1024;
const MAX_PROBE_SCENE_MODEL_BYTES: usize = 512 * 1024 * 1024;
const MAX_PROBE_MESH_PRIMITIVES: usize = 4096;
const MAX_PROBE_MESH_VERTICES: usize = MAX_PROBE_BAKE_TRIANGLES * 3;

type CheckFile<'a> = dyn FnMut(&Path, &[u8]) -> Result<(), String> + 'a;

pub(super) struct ProbeModels<'a> {
	catalog: &'a AssetCatalog,
	materials: MaterialLibrary,
	local_faces: HashMap<(String, usize), Vec<ProbeBakeTriangle>>,
	source: ProbeModelSource<'a>,
}

struct ProbeModelSource<'a> {
	root: &'a Path,
	remaining_bytes: usize,
	check_file: &'a mut CheckFile<'a>,
}

impl<'a> ProbeModels<'a> {
	pub(super) fn new(
		root: &'a Path,
		catalog: &'a AssetCatalog,
		check_file: &'a mut CheckFile<'a>,
	) -> Self {
		Self {
			catalog,
			materials: MaterialLibrary::new(),
			local_faces: HashMap::new(),
			source: ProbeModelSource {
				root,
				remaining_bytes: MAX_PROBE_SCENE_MODEL_BYTES,
				check_file,
			},
		}
	}

	pub(super) fn surface(&mut self, entity: &EntityData) -> Result<([f32; 4], f32), String> {
		let Some(material) = &entity.material else {
			return Ok(([1.0; 4], 1.0));
		};
		let Some(binding) = &material.binding else {
			return Ok((material.base_color_factor, material.effective_saturation()));
		};
		let definition = crate::material_asset::cached_definition(
			&mut self.materials,
			self.source.root,
			self.catalog,
			&binding.asset_id,
			|asset, bytes| {
				charge(&mut self.source.remaining_bytes, bytes.len())?;
				(self.source.check_file)(Path::new(&asset.path), bytes)
			},
		)?;
		Ok(apply_surface(
			&definition.resolve(binding)?,
			material.base_color_factor,
			material.saturation,
		))
	}

	pub(super) fn faces(
		&mut self,
		entity: &EntityData,
		max_faces: usize,
		cancelled: &mut impl FnMut() -> bool,
	) -> Result<&[ProbeBakeTriangle], String> {
		let reference = entity.model_reference()?;
		let resolved = self.catalog.resolve_mesh_reference(&reference)?;
		let (path, mesh_index) = resolved.map_or_else(
			|| (reference.path.clone(), reference.mesh_index.unwrap_or(0)),
			|(asset, mesh_index)| (asset.path.clone(), mesh_index),
		);
		let key = (path, mesh_index);
		match self.local_faces.entry(key) {
			std::collections::hash_map::Entry::Occupied(entry) => Ok(entry.into_mut()),
			std::collections::hash_map::Entry::Vacant(entry) => {
				let loaded = load_faces(
					&mut self.source,
					&entry.key().0,
					mesh_index,
					resolved.map(|pair| pair.0),
					max_faces,
					cancelled,
				)?;
				Ok(entry.insert(loaded))
			}
		}
	}
}

fn load_faces(
	source: &mut ProbeModelSource<'_>,
	path: &str,
	mesh_index: usize,
	record: Option<&PersistentAsset>,
	max_faces: usize,
	cancelled: &mut impl FnMut() -> bool,
) -> Result<Vec<ProbeBakeTriangle>, String> {
	let mut model_budget = MAX_PROBE_MODEL_BYTES.min(source.remaining_bytes);
	let limit = MAX_RESOURCE_BYTES.min(model_budget);
	let bytes = if let Some(record) = record {
		verified_bytes(source.root, record, limit, "Probe model")?
	} else {
		read_bounded(&contained_file(source.root, path)?, limit)?
	};
	charge(&mut model_budget, bytes.len())?;
	charge(&mut source.remaining_bytes, bytes.len())?;
	check_cancelled(cancelled)?;
	(source.check_file)(Path::new(path), &bytes)?;
	let json_bytes = if bytes.starts_with(b"glTF") {
		gltf::binary::Glb::from_slice(&bytes)
			.map_err(|error| error.to_string())?
			.json
			.len()
	} else {
		bytes.len()
	};
	if json_bytes > MAX_PROBE_MODEL_JSON_BYTES {
		return Err("Probe model metadata exceeds 8 MiB".into());
	}
	let model = gltf_document::parse_checked(&bytes, || check_cancelled(cancelled))
		.map_err(|error| error.to_string())?;
	drop(bytes);
	if model.skins().len() != 0 {
		return Ok(Vec::new());
	}
	let mesh = model
		.meshes()
		.nth(mesh_index)
		.ok_or("Probe model mesh is missing")?;
	let count = admit_mesh(&mesh, max_faces, cancelled)?;
	if count == 0 {
		return Ok(Vec::new());
	}
	let buffers = load_buffers(source, path, &model, &mut model_budget, cancelled)?;
	let mut faces = Vec::new();
	reserve_faces(&mut faces, count)?;
	for primitive in mesh.primitives().filter(is_opaque) {
		check_cancelled(cancelled)?;
		let buffer = |index: usize| buffers.get(index).map(Cow::as_ref);
		validate_probe_geometry_ranges(&primitive, buffer)?;
		let reader = primitive.reader(|buffer_ref| buffer(buffer_ref.index()));
		let color = primitive
			.material()
			.pbr_metallic_roughness()
			.base_color_factor();
		if color.iter().any(|value| !(0.0..=1.0).contains(value)) {
			return Err(
				"Probe model requires finite base color factors between zero and one".into(),
			);
		}
		let mut positions = Vec::new();
		let positions_reader = reader
			.read_positions()
			.ok_or("Missing probe mesh positions")?;
		positions
			.try_reserve_exact(positions_reader.len())
			.map_err(|error| error.to_string())?;
		for (index, position) in positions_reader.enumerate() {
			if index % 256 == 0 {
				check_cancelled(cancelled)?;
			}
			if position.iter().any(|coordinate| !coordinate.is_finite()) {
				return Err("Probe model requires finite positions".into());
			}
			positions.push(position);
		}
		let albedo = [color[0], color[1], color[2]];
		if primitive.indices().is_some() {
			let mut indices = reader
				.read_indices()
				.ok_or("Missing probe mesh indices")?
				.into_u32()
				.enumerate();
			while let Some((index, a)) = indices.next() {
				if index % 768 == 0 {
					check_cancelled(cancelled)?;
				}
				let (_, b) = indices.next().ok_or("Incomplete probe model triangle")?;
				let (_, c) = indices.next().ok_or("Incomplete probe model triangle")?;
				let vertex = |index: u32| {
					positions
						.get(index as usize)
						.copied()
						.ok_or("Probe model index is outside its positions")
				};
				faces.push(ProbeBakeTriangle {
					vertices: [vertex(a)?, vertex(b)?, vertex(c)?],
					albedo,
				});
			}
		} else {
			for (index, vertices) in positions.as_chunks::<3>().0.iter().enumerate() {
				if index % 256 == 0 {
					check_cancelled(cancelled)?;
				}
				faces.push(ProbeBakeTriangle {
					vertices: *vertices,
					albedo,
				});
			}
		}
	}
	if faces.len() != count {
		return Err("Probe model triangles differ from declared geometry".into());
	}
	Ok(faces)
}

fn is_opaque(primitive: &gltf::Primitive<'_>) -> bool {
	primitive.material().alpha_mode() == AlphaMode::Opaque
		&& primitive.morph_targets().next().is_none()
}

fn admit_mesh(
	mesh: &gltf::Mesh<'_>,
	max_faces: usize,
	cancelled: &mut impl FnMut() -> bool,
) -> Result<usize, String> {
	if mesh.primitives().len() > MAX_PROBE_MESH_PRIMITIVES {
		return Err("Probe mesh exceeds 4096 primitives".into());
	}
	let mut face_budget = max_faces;
	let mut position_budget = MAX_PROBE_MESH_VERTICES;
	for primitive in mesh.primitives().filter(is_opaque) {
		check_cancelled(cancelled)?;
		if primitive.mode() != Mode::Triangles {
			return Err("Probe bake requires triangle primitives".into());
		}
		let positions = primitive
			.get(&gltf::Semantic::Positions)
			.ok_or("Probe mesh requires positions")?
			.count();
		position_budget = position_budget
			.checked_sub(positions)
			.ok_or("Probe model exceeds the position limit")?;
		let indices = primitive
			.indices()
			.map_or(positions, |accessor| accessor.count());
		if positions == 0 || indices == 0 || !indices.is_multiple_of(3) {
			return Err("Probe geometry requires complete triangles".into());
		}
		face_budget = face_budget.checked_sub(indices / 3).ok_or_else(|| {
			format!("Probe bake supports at most {MAX_PROBE_BAKE_TRIANGLES} triangles")
		})?;
	}
	Ok(max_faces - face_budget)
}

fn load_buffers<'a>(
	source: &mut ProbeModelSource<'_>,
	path: &str,
	model: &'a gltf::Gltf,
	model_budget: &mut usize,
	cancelled: &mut impl FnMut() -> bool,
) -> Result<Vec<Cow<'a, [u8]>>, String> {
	if model.buffers().len() > MAX_PROBE_MESH_PRIMITIVES {
		return Err("Probe model exceeds 4096 buffers".into());
	}
	let mut embedded = model.blob.as_deref();
	model
		.buffers()
		.map(|buffer| {
			check_cancelled(cancelled)?;
			let limit = MAX_RESOURCE_BYTES
				.min(*model_budget)
				.min(source.remaining_bytes);
			let data = match buffer.source() {
				Source::Bin => Cow::Borrowed(
					embedded
						.take()
						.ok_or("Probe model is missing its GLB buffer")?,
				),
				Source::Uri(uri) => {
					let bytes = if uri.starts_with("data:") {
						gltf_data::decode(uri, limit)?
					} else {
						let relative = relative_uri(path, uri)?;
						let bytes = read_bounded(&contained_file(source.root, &relative)?, limit)?;
						check_cancelled(cancelled)?;
						(source.check_file)(Path::new(&relative), &bytes)?;
						bytes
					};
					charge(model_budget, bytes.len())?;
					charge(&mut source.remaining_bytes, bytes.len())?;
					Cow::Owned(bytes)
				}
			};
			if data.len() < buffer.length() || data.len() > MAX_RESOURCE_BYTES {
				return Err("Probe model buffer does not match its declared size".into());
			}
			Ok(data)
		})
		.collect()
}

fn charge(remaining: &mut usize, bytes: usize) -> Result<(), String> {
	*remaining = remaining
		.checked_sub(bytes)
		.ok_or("Probe model source exceeds its byte budget")?;
	Ok(())
}

fn relative_uri(model: &str, uri: &str) -> Result<String, String> {
	let mut bytes = Vec::with_capacity(uri.len());
	let mut pending = uri.as_bytes().iter().copied();
	while let Some(byte) = pending.next() {
		if byte == b'%' {
			let digit = |byte: Option<u8>| {
				byte.and_then(|byte| (byte as char).to_digit(16))
					.map(|value| value as u8)
			};
			let a = digit(pending.next()).ok_or("Invalid glTF URI escape")?;
			let b = digit(pending.next()).ok_or("Invalid glTF URI escape")?;
			bytes.push(a * 16 + b);
		} else {
			bytes.push(byte);
		}
	}
	let decoded = std::str::from_utf8(&bytes).map_err(|_| "Invalid glTF URI text")?;
	if decoded.contains([':', '\\', '\0']) || Path::new(decoded).is_absolute() {
		return Err("Probe model buffers need a contained relative URI".into());
	}
	let mut path = Path::new(model)
		.parent()
		.unwrap_or(Path::new(""))
		.to_path_buf();
	for component in Path::new(decoded).components() {
		match component {
			Component::Normal(name) => path.push(name),
			Component::CurDir => (),
			Component::ParentDir if path.pop() => (),
			_ => return Err("Probe model buffer URI escapes its asset root".into()),
		}
	}
	logical_path(path)
}

fn logical_path(path: PathBuf) -> Result<String, String> {
	path.to_str()
		.map(|path| path.replace('\\', "/"))
		.ok_or("Invalid probe model buffer path".into())
}
