use std::{
	error::Error,
	fmt::{Display, Formatter},
	sync::Arc,
};

use ash::{Instance, vk};

use super::{Vertex, VulkanBuffer, VulkanBufferError, VulkanDevice};

mod editor_geometry;
mod editor_picking;

pub(crate) use editor_geometry::EditorTopologyBudget;
use editor_geometry::MeshTopology;
pub use editor_picking::EditorPickGeometry;

pub struct VulkanMesh {
	vertex_buffer: VulkanBuffer,
	index_buffer: VulkanBuffer,
	index_count: u32,
	sort_center: [f32; 3],
	skin: Option<VulkanBuffer>,
	editor_topology: Option<MeshTopology>,
	editor_pick_geometry: Option<Arc<EditorPickGeometry>>,
	editor_vertex_count: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkinInfluence {
	pub joints: [u16; 4],
	pub weights: [f32; 4],
}

#[derive(Debug)]
pub enum VulkanMeshError {
	Buffer(VulkanBufferError),
	TooManyIndices,
}

impl Display for VulkanMeshError {
	fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
		match self {
			Self::Buffer(error) => {
				write!(formatter, "Vulkan mesh buffer error: {error}",)
			}

			Self::TooManyIndices => {
				write!(formatter, "mesh contains too many indices",)
			}
		}
	}
}

impl Error for VulkanMeshError {
	fn source(&self) -> Option<&(dyn Error + 'static)> {
		match self {
			Self::Buffer(error) => Some(error),
			_ => None,
		}
	}
}

impl From<VulkanBufferError> for VulkanMeshError {
	fn from(value: VulkanBufferError) -> Self {
		Self::Buffer(value)
	}
}

impl VulkanMesh {
	pub fn set_debug_label(&self, label: &str) {
		self.vertex_buffer
			.set_debug_label(&format!("{label} · vertices"));
		self.index_buffer
			.set_debug_label(&format!("{label} · indices"));
	}
	pub(crate) fn dynamic(
		instance: &Instance,
		device: &VulkanDevice,
		vertices: usize,
		indices: usize,
	) -> Result<Self, VulkanMeshError> {
		let properties =
			vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT;
		let vertex_buffer = VulkanBuffer::new(
			instance,
			device,
			(vertices * size_of::<Vertex>()) as u64,
			vk::BufferUsageFlags::VERTEX_BUFFER,
			properties,
		)?;
		let index_buffer = VulkanBuffer::new(
			instance,
			device,
			(indices * size_of::<u32>()) as u64,
			vk::BufferUsageFlags::INDEX_BUFFER,
			properties,
		)?;
		Ok(Self {
			vertex_buffer,
			index_buffer,
			index_count: 0,
			sort_center: [0.0; 3],
			skin: None,
			editor_topology: None,
			editor_pick_geometry: None,
			editor_vertex_count: 0,
		})
	}

	/// Caller must wait for all draws that reference these buffers first.
	pub(crate) fn write_dynamic(
		&mut self,
		vertices: &[Vertex],
		indices: &[u32],
	) -> Result<(), VulkanMeshError> {
		let count = u32::try_from(indices.len()).map_err(|_| VulkanMeshError::TooManyIndices)?;
		if size_of_val(vertices) as u64 > self.vertex_buffer.size()
			|| size_of_val(indices) as u64 > self.index_buffer.size()
		{
			return Err(VulkanMeshError::TooManyIndices);
		}
		self.vertex_buffer.write(vertices)?;
		self.index_buffer.write(indices)?;
		self.index_count = count;
		Ok(())
	}
	pub fn new(
		instance: &Instance,
		device: &VulkanDevice,
		vertices: &[Vertex],
		indices: &[u32],
	) -> Result<Self, VulkanMeshError> {
		let resources = Self::prepare_upload(instance, device, vertices, indices)?;
		let (mesh, _) =
			super::upload::submit(device, resources, |(mesh, staging), raw, command| {
				super::upload::copy_buffer(raw, command, &staging[0], mesh.vertex_buffer());
				super::upload::copy_buffer(raw, command, &staging[1], mesh.index_buffer());
			})
			.map_err(VulkanBufferError::from)?;
		Ok(mesh)
	}

	pub(super) fn prepare_upload(
		instance: &Instance,
		device: &VulkanDevice,
		vertices: &[Vertex],
		indices: &[u32],
	) -> Result<(Self, [VulkanBuffer; 2]), VulkanMeshError> {
		let index_count =
			u32::try_from(indices.len()).map_err(|_| VulkanMeshError::TooManyIndices)?;
		let editor_vertex_count = u32::try_from(vertices.len()).unwrap_or(0);
		let sort_center = mesh_center(vertices);

		let (vertices, vertex_buffer) = VulkanBuffer::prepare_static(
			instance,
			device,
			vertices,
			vk::BufferUsageFlags::VERTEX_BUFFER,
		)?;

		let (indices, index_buffer) = VulkanBuffer::prepare_static(
			instance,
			device,
			indices,
			vk::BufferUsageFlags::INDEX_BUFFER,
		)?;

		Ok((
			Self {
				vertex_buffer,
				index_buffer,
				index_count,
				sort_center,
				skin: None,
				editor_topology: None,
				editor_pick_geometry: None,
				editor_vertex_count,
			},
			[vertices, indices],
		))
	}

	pub fn vertex_buffer(&self) -> &VulkanBuffer {
		&self.vertex_buffer
	}

	pub fn new_skinned(
		instance: &Instance,
		device: &VulkanDevice,
		vertices: &[Vertex],
		indices: &[u32],
		influences: &[SkinInfluence],
	) -> Result<Self, VulkanMeshError> {
		if vertices.len() != influences.len() {
			return Err(VulkanMeshError::TooManyIndices);
		}
		let mut mesh = Self::new(instance, device, vertices, indices)?;
		mesh.skin = Some(VulkanBuffer::vertex(instance, device, influences)?);
		Ok(mesh)
	}
	pub fn skin_buffer(&self) -> Option<&VulkanBuffer> {
		self.skin.as_ref()
	}

	pub fn index_buffer(&self) -> &VulkanBuffer {
		&self.index_buffer
	}

	pub fn index_count(&self) -> u32 {
		self.index_count
	}

	/// Static bounds center in bind pose. Dynamic effects sort at their origin.
	pub(super) fn sort_center(&self) -> [f32; 3] {
		self.sort_center
	}

	pub(crate) fn editor_vertex_count(&self) -> u32 {
		self.editor_vertex_count
	}

	pub(crate) fn retain_editor_topology(
		&mut self,
		budget: &EditorTopologyBudget,
		indices: &[u32],
	) {
		self.editor_topology = MeshTopology::retain(budget, indices);
	}

	/// CPU pick data exists only for static meshes uploaded by an editor renderer.
	pub fn editor_pick_geometry(&self) -> Option<&Arc<EditorPickGeometry>> {
		self.editor_pick_geometry.as_ref()
	}

	pub(crate) fn retain_editor_pick_geometry(
		&mut self,
		budget: &EditorTopologyBudget,
		vertices: &[Vertex],
		indices: &[u32],
	) {
		self.editor_pick_geometry = EditorPickGeometry::retain(budget, vertices, indices);
	}

	pub(crate) fn prepare_editor_edges(&self, instance: &Instance, device: &VulkanDevice) {
		if let Some(topology) = &self.editor_topology {
			topology.prepare(instance, device);
		}
	}

	pub(crate) fn editor_edges(&self) -> Option<(&VulkanBuffer, u32)> {
		self.editor_topology.as_ref()?.edges()
	}
}

fn mesh_center(vertices: &[Vertex]) -> [f32; 3] {
	let mut low = glam::Vec3::splat(f32::INFINITY);
	let mut high = glam::Vec3::splat(f32::NEG_INFINITY);
	for vertex in vertices {
		let point = glam::Vec3::from_array(vertex.position);
		low = low.min(point);
		high = high.max(point);
	}
	let center = low * 0.5 + high * 0.5;
	if center.is_finite() { center.to_array() } else { [0.0; 3] }
}
