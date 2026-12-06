//! Shared glTF metallic-roughness validation for the compiler and runtime.

use gltf::{
	accessor::{DataType, Dimensions, Iter, sparse::IndexType},
	material::AlphaMode,
	mesh::Mode,
	texture::WrappingMode,
};

use crate::normal_tangents::{valid_normal_uv, validate_normal_texture};

pub const MAX_PBR_MESH_VALIDATION_ITEMS: usize = 16 * 1024 * 1024;
const MAX_PBR_MESH_PRIMITIVES: usize = 4096;

/// Encoded pixels preserve glTF channel values. The role chooses color space
/// and filtering at upload, even when more than one role shares a source image.
#[derive(Clone, Copy)]
pub struct PbrTextures<T> {
	pub base_color_srgb: Option<T>,
	pub normal_linear: Option<T>,
	/// Roughness in green and metallic in blue.
	pub metallic_roughness_linear: Option<T>,
	/// Occlusion in red.
	pub occlusion_linear: Option<T>,
	pub emissive_srgb: Option<T>,
}

#[derive(Clone, Copy)]
pub struct PbrPrimitiveSource {
	pub base_color_factor: [f32; 4],
	pub metallic_factor: f32,
	pub roughness_factor: f32,
	pub emissive_factor: [f32; 3],
	pub normal_scale: f32,
	pub occlusion_strength: f32,
	pub alpha_cutoff: Option<f32>,
	pub double_sided: bool,
	pub primary_uv_set: u32,
	pub normal_uv_set: Option<u32>,
	pub image_indices: PbrTextures<usize>,
}

impl PbrPrimitiveSource {
	pub fn image_indices(&self) -> impl Iterator<Item = usize> {
		let images = self.image_indices;
		[
			images.base_color_srgb,
			images.normal_linear,
			images.metallic_roughness_linear,
			images.occlusion_linear,
			images.emissive_srgb,
		]
		.into_iter()
		.flatten()
	}
}

/// Admit a selected mesh before reading buffers or expanding sparse data.
/// Count repeated accessor uses because each primitive is checked separately.
pub fn preflight_mesh(mesh: &gltf::Mesh<'_>) -> Result<usize, String> {
	preflight_mesh_with_limit(mesh, MAX_PBR_MESH_VALIDATION_ITEMS)
}

fn preflight_mesh_with_limit(mesh: &gltf::Mesh<'_>, limit: usize) -> Result<usize, String> {
	if mesh.primitives().len() > MAX_PBR_MESH_PRIMITIVES {
		return Err("PBR mesh exceeds 4096 primitives".into());
	}
	let mut remaining = limit;
	for primitive in mesh.primitives() {
		let material = primitive.material();
		let primary_set = material
			.pbr_metallic_roughness()
			.base_color_texture()
			.map_or(0, |texture| texture.tex_coord());
		let normal_set = material.normal_texture().map(|texture| texture.tex_coord());
		let positions = primitive
			.get(&gltf::Semantic::Positions)
			.ok_or("PBR requires POSITION")?;
		let indices = primitive.indices().unwrap_or_else(|| positions.clone());
		let normal_uv = normal_set
			.filter(|set| *set != primary_set)
			.and_then(|set| primitive.get(&gltf::Semantic::TexCoords(set)));
		let tangent = normal_set.and_then(|_| primitive.get(&gltf::Semantic::Tangents));
		for accessor in [
			Some(positions),
			Some(indices),
			primitive.get(&gltf::Semantic::Normals),
			primitive.get(&gltf::Semantic::TexCoords(primary_set)),
			normal_uv,
			tangent,
		]
		.into_iter()
		.flatten()
		{
			remaining = remaining
				.checked_sub(accessor.count())
				.and_then(|left| {
					left.checked_sub(accessor.sparse().map_or(0, |sparse| sparse.count()))
				})
				.ok_or("PBR mesh exceeds its logical geometry and UV validation budget")?;
		}
	}
	Ok(limit - remaining)
}

/// Inspect a validated glTF document before decoding its image data. Legacy
/// materials can continue to use the ordinary loader's compatibility path.
pub fn inspect_primitive(
	primitive: &gltf::Primitive<'_>,
	mesh_index: usize,
	needs_weathering_uv: bool,
) -> Result<PbrPrimitiveSource, String> {
	let invalid = |message: &str| {
		format!(
			"mesh {mesh_index}, primitive {}: {message}",
			primitive.index()
		)
	};
	if primitive.mode() != Mode::Triangles {
		return Err(invalid("PBR requires triangle primitives"));
	}
	let material = primitive.material();
	let alpha_cutoff = match material.alpha_mode() {
		AlphaMode::Opaque => None,
		AlphaMode::Mask => Some(material.alpha_cutoff().unwrap_or(0.5)),
		AlphaMode::Blend => {
			return Err(invalid(
				"PBR requires OPAQUE or MASK alpha mode; BLEND is unsupported",
			));
		}
	};
	if alpha_cutoff.is_some_and(|value| !value.is_finite() || value < 0.0) {
		return Err(invalid("PBR alpha cutoff must be finite and nonnegative"));
	}
	let pbr = material.pbr_metallic_roughness();
	let base_color_factor = pbr.base_color_factor();
	let metallic_factor = pbr.metallic_factor();
	let roughness_factor = pbr.roughness_factor();
	let emissive_factor = material.emissive_factor();
	let occlusion = material.occlusion_texture();
	let occlusion_strength = occlusion.as_ref().map_or(1.0, |texture| texture.strength());
	if base_color_factor
		.into_iter()
		.chain(emissive_factor)
		.chain([metallic_factor, roughness_factor, occlusion_strength])
		.any(|value| !(0.0..=1.0).contains(&value))
	{
		return Err(invalid(
			"PBR color, metallic, roughness, emissive and occlusion factors must be finite values from zero to one",
		));
	}
	let color = pbr.base_color_texture();
	let primary_uv_set = color.as_ref().map_or(0, |texture| texture.tex_coord());
	let metallic_roughness = pbr.metallic_roughness_texture();
	let emissive = material.emissive_texture();
	for (semantic, texture) in [
		(
			"base color",
			color
				.as_ref()
				.map(|info| (info.tex_coord(), info.texture())),
		),
		(
			"metallic-roughness",
			metallic_roughness
				.as_ref()
				.map(|info| (info.tex_coord(), info.texture())),
		),
		(
			"occlusion",
			occlusion
				.as_ref()
				.map(|info| (info.tex_coord(), info.texture())),
		),
		(
			"emissive",
			emissive
				.as_ref()
				.map(|info| (info.tex_coord(), info.texture())),
		),
	] {
		let Some((set, texture)) = texture else {
			continue;
		};
		if set != primary_uv_set {
			return Err(invalid(&format!(
				"PBR {semantic} texture uses TEXCOORD_{set}, expected primary TEXCOORD_{primary_uv_set}"
			)));
		}
		let sampler = texture.sampler();
		if sampler.wrap_s() != WrappingMode::Repeat || sampler.wrap_t() != WrappingMode::Repeat {
			return Err(invalid(&format!(
				"PBR {semantic} texture requires REPEAT wrapping on both axes"
			)));
		}
	}
	if color.is_some()
		|| metallic_roughness.is_some()
		|| occlusion.is_some()
		|| emissive.is_some()
		|| needs_weathering_uv
	{
		validate_uv_shape(primitive, primary_uv_set).map_err(|message| invalid(&message))?;
	}
	let normal = material.normal_texture();
	let normal_uv_set = normal.as_ref().map(|texture| texture.tex_coord());
	if let Some(normal) = &normal {
		validate_normal_texture(normal).map_err(invalid)?;
		validate_uv_shape(primitive, normal.tex_coord()).map_err(|message| invalid(&message))?;
	}
	Ok(PbrPrimitiveSource {
		base_color_factor,
		metallic_factor,
		roughness_factor,
		emissive_factor,
		normal_scale: normal.as_ref().map_or(1.0, |texture| texture.scale()),
		occlusion_strength,
		alpha_cutoff,
		double_sided: material.double_sided(),
		primary_uv_set,
		normal_uv_set,
		image_indices: PbrTextures {
			base_color_srgb: color.map(|texture| texture.texture().source().index()),
			normal_linear: normal.map(|texture| texture.texture().source().index()),
			metallic_roughness_linear: metallic_roughness
				.map(|texture| texture.texture().source().index()),
			occlusion_linear: occlusion.map(|texture| texture.texture().source().index()),
			emissive_srgb: emissive.map(|texture| texture.texture().source().index()),
		},
	})
}

fn validate_uv_shape(primitive: &gltf::Primitive<'_>, set: u32) -> Result<(), String> {
	let uv = primitive
		.get(&gltf::Semantic::TexCoords(set))
		.ok_or_else(|| format!("PBR requires TEXCOORD_{set}"))?;
	let positions = primitive
		.get(&gltf::Semantic::Positions)
		.ok_or("PBR requires POSITION")?;
	if positions.count() == 0 || uv.count() != positions.count() || !valid_normal_uv(&uv) {
		return Err(format!(
			"PBR TEXCOORD_{set} requires one float or normalized unsigned VEC2 per POSITION"
		));
	}
	Ok(())
}

/// Check texture-coordinate data before project publication or geometry
/// decoding. Validate byte ranges before instantiating the glTF iterator.
pub fn validate_uv_ranges<'a>(
	primitive: &gltf::Primitive<'_>,
	source: &PbrPrimitiveSource,
	buffer_data: impl Fn(usize) -> Option<&'a [u8]>,
) -> Result<(), String> {
	let sets = [
		Some(source.primary_uv_set),
		source
			.normal_uv_set
			.filter(|set| *set != source.primary_uv_set),
	];
	for set in sets.into_iter().flatten() {
		let Some(uv) = primitive.get(&gltf::Semantic::TexCoords(set)) else {
			// An untextured primitive need not supply a primary UV set.
			continue;
		};
		validate_uv_shape(primitive, set)?;
		validate_accessor_range(&uv, &buffer_data)
			.map_err(|message| format!("PBR TEXCOORD_{set}: {message}"))?;
		if uv.data_type() == DataType::F32 {
			let samples = Iter::<[f32; 2]>::new(uv, |buffer| buffer_data(buffer.index()))
				.ok_or_else(|| format!("PBR TEXCOORD_{set} could not be read"))?;
			if samples.flatten().any(|coordinate| !coordinate.is_finite()) {
				return Err(format!(
					"PBR TEXCOORD_{set} must contain finite coordinates"
				));
			}
		}
	}
	Ok(())
}

/// Check the remaining mesh inputs before the opt-in importer reads their
/// typed iterators. Numeric geometry checks still happen during assembly.
pub fn validate_geometry_ranges<'a>(
	primitive: &gltf::Primitive<'_>,
	source: &PbrPrimitiveSource,
	buffer_data: impl Fn(usize) -> Option<&'a [u8]>,
) -> Result<(), String> {
	validate_mesh_ranges(primitive, Some(source), buffer_data)
}

/// The static probe bake only reads positions and triangle indices.
pub(crate) fn validate_probe_geometry_ranges<'a>(
	primitive: &gltf::Primitive<'_>,
	buffer_data: impl Fn(usize) -> Option<&'a [u8]>,
) -> Result<(), String> {
	validate_mesh_ranges(primitive, None, buffer_data)
}

fn validate_mesh_ranges<'a>(
	primitive: &gltf::Primitive<'_>,
	detail: Option<&PbrPrimitiveSource>,
	buffer_data: impl Fn(usize) -> Option<&'a [u8]>,
) -> Result<(), String> {
	let positions = primitive
		.get(&gltf::Semantic::Positions)
		.ok_or("PBR requires POSITION")?;
	let vertex_count = positions.count();
	let normal = detail.and_then(|_| primitive.get(&gltf::Semantic::Normals));
	let tangent = detail
		.and_then(|source| source.normal_uv_set)
		.and_then(|_| primitive.get(&gltf::Semantic::Tangents));
	for (semantic, accessor, dimensions, types, per_vertex) in [
		(
			"POSITION",
			Some(positions),
			Dimensions::Vec3,
			[DataType::F32].as_slice(),
			true,
		),
		(
			"NORMAL",
			normal,
			Dimensions::Vec3,
			[DataType::F32].as_slice(),
			true,
		),
		(
			"TANGENT",
			tangent,
			Dimensions::Vec4,
			[DataType::F32].as_slice(),
			true,
		),
		(
			"indices",
			primitive.indices(),
			Dimensions::Scalar,
			[DataType::U8, DataType::U16, DataType::U32].as_slice(),
			false,
		),
	] {
		let Some(accessor) = accessor else { continue };
		if accessor.count() == 0
			|| (per_vertex && accessor.count() != vertex_count)
			|| accessor.dimensions() != dimensions
			|| accessor.normalized()
			|| !types.contains(&accessor.data_type())
		{
			return Err(format!("Invalid PBR {semantic} accessor layout"));
		}
		validate_accessor_range(&accessor, &buffer_data)
			.map_err(|message| format!("PBR {semantic}: {message}"))?;
	}
	Ok(())
}

fn validate_accessor_range<'a>(
	accessor: &gltf::Accessor<'_>,
	buffer_data: &impl Fn(usize) -> Option<&'a [u8]>,
) -> Result<(), &'static str> {
	if accessor.count() > MAX_PBR_MESH_VALIDATION_ITEMS {
		return Err("logical accessor count exceeds the PBR validation budget");
	}
	let element = accessor.size();
	if let Some(view) = accessor.view() {
		view_range(
			view,
			buffer_data,
			accessor.offset(),
			accessor.count(),
			element,
			accessor.data_type().size(),
		)?;
	} else if accessor.sparse().is_none() {
		return Err("missing buffer view");
	}
	if let Some(sparse) = accessor.sparse() {
		if sparse.count() == 0 || sparse.count() > accessor.count() {
			return Err("invalid sparse count");
		}
		let indices = sparse.indices();
		let values = sparse.values();
		if indices.view().stride().is_some() || values.view().stride().is_some() {
			return Err("sparse views must be tightly packed");
		}
		let index_type = indices.index_type();
		let size = index_type.size();
		let indices = view_range(
			indices.view(),
			buffer_data,
			indices.offset(),
			sparse.count(),
			size,
			size,
		)?;
		view_range(
			values.view(),
			buffer_data,
			values.offset(),
			sparse.count(),
			element,
			accessor.data_type().size(),
		)?;
		let mut previous = None;
		for bytes in indices.chunks_exact(size) {
			let index = match index_type {
				IndexType::U8 => u32::from(bytes[0]),
				IndexType::U16 => u32::from(u16::from_le_bytes([bytes[0], bytes[1]])),
				IndexType::U32 => u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
			};
			if index as usize >= accessor.count()
				|| previous.is_some_and(|previous| previous >= index)
			{
				return Err("sparse indices must be distinct, sorted and within the accessor");
			}
			previous = Some(index);
		}
	}
	Ok(())
}

fn view_range<'buffer>(
	view: gltf::buffer::View<'_>,
	buffer_data: &impl Fn(usize) -> Option<&'buffer [u8]>,
	offset: usize,
	count: usize,
	element: usize,
	component: usize,
) -> Result<&'buffer [u8], &'static str> {
	let buffer = view.buffer();
	let view_offset = view.offset();
	let view_end = view_offset
		.checked_add(view.length())
		.ok_or("buffer view range overflow")?;
	let data = buffer_data(buffer.index())
		.and_then(|buffer| buffer.get(view_offset..view_end))
		.ok_or("buffer view exceeds the loaded buffer")?;
	if view_end > buffer.length() {
		return Err("buffer view exceeds the declared buffer length");
	}
	let stride = view.stride().unwrap_or(element);
	let start = view_offset
		.checked_add(offset)
		.ok_or("accessor start overflow")?;
	if stride < element
		|| stride % component != 0
		|| offset % component != 0
		|| start % component != 0
	{
		return Err("invalid accessor stride or alignment");
	}
	let end = count
		.checked_sub(1)
		.and_then(|index| index.checked_mul(stride))
		.and_then(|length| offset.checked_add(length))
		.and_then(|last| last.checked_add(element))
		.ok_or("accessor byte range overflow or a zero count")?;
	data.get(offset..end)
		.ok_or("accessor exceeds its buffer view")
}

#[cfg(test)]
#[path = "pbr_material/tests.rs"]
mod tests;
