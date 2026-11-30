//! Each frame owns its palette allocation and descriptor until its completion
//! fence is observed. Host-coherent writes occur only after that wait.
use super::{RenderObject, VulkanBuffer, VulkanDevice, VulkanFrameError};
use ash::{Device, vk};
use std::collections::HashMap;

pub(crate) const MAX_PALETTE_MATRICES: usize = 64 * 128;

pub(crate) struct PaletteLayout {
	device: Device,
	pub raw: vk::DescriptorSetLayout,
}
impl PaletteLayout {
	pub fn new(device: &Device) -> Result<Self, vk::Result> {
		let bindings = [vk::DescriptorSetLayoutBinding::default()
			.binding(0)
			.descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
			.descriptor_count(1)
			.stage_flags(vk::ShaderStageFlags::VERTEX)];
		let raw = unsafe {
			device.create_descriptor_set_layout(
				&vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
				None,
			)?
		};
		Ok(Self {
			device: device.clone(),
			raw,
		})
	}
}
impl Drop for PaletteLayout {
	fn drop(&mut self) {
		unsafe {
			self.device.destroy_descriptor_set_layout(self.raw, None);
		}
	}
}

pub(crate) struct PaletteStorage {
	device: Device,
	pool: vk::DescriptorPool,
	pub set: vk::DescriptorSet,
	buffer: VulkanBuffer,
	_layout: PaletteLayout,
	data: PaletteData,
	pub ranges: Vec<Option<(u32, u32)>>,
}

#[derive(Default)]
struct PaletteData {
	matrices: Vec<[f32; 16]>,
	shared: HashMap<(usize, usize), (u32, u32)>,
}

impl PaletteStorage {
	pub fn new(device: &VulkanDevice) -> Result<Self, VulkanFrameError> {
		let buffer = VulkanBuffer::host_storage(device, (MAX_PALETTE_MATRICES * 64) as u64)?;
		let layout = PaletteLayout::new(device.raw())?;
		let sizes = [vk::DescriptorPoolSize {
			ty: vk::DescriptorType::STORAGE_BUFFER,
			descriptor_count: 1,
		}];
		let pool = unsafe {
			device.raw().create_descriptor_pool(
				&vk::DescriptorPoolCreateInfo::default()
					.max_sets(1)
					.pool_sizes(&sizes),
				None,
			)?
		};
		let layouts = [layout.raw];
		let set = match unsafe {
			device.raw().allocate_descriptor_sets(
				&vk::DescriptorSetAllocateInfo::default()
					.descriptor_pool(pool)
					.set_layouts(&layouts),
			)
		} {
			Ok(sets) => sets[0],
			Err(error) => {
				unsafe {
					device.raw().destroy_descriptor_pool(pool, None);
				}
				return Err(error.into());
			}
		};
		let info = [vk::DescriptorBufferInfo::default()
			.buffer(buffer.raw())
			.offset(0)
			.range(buffer.size())];
		unsafe {
			device.raw().update_descriptor_sets(
				&[vk::WriteDescriptorSet::default()
					.dst_set(set)
					.dst_binding(0)
					.descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
					.buffer_info(&info)],
				&[],
			);
		}
		Ok(Self {
			device: device.raw().clone(),
			pool,
			set,
			buffer,
			_layout: layout,
			data: PaletteData::default(),
			ranges: Vec::new(),
		})
	}
	pub fn matrix_count(&self) -> usize {
		self.data.matrices.len()
	}
	pub fn prepare(&mut self, objects: &[RenderObject<'_>]) -> Result<(), VulkanFrameError> {
		self.data.clear();
		self.ranges.clear();
		for object in objects {
			let Some(palette) = object.skin_palette() else {
				self.ranges.push(None);
				continue;
			};
			if object.mesh().skin_buffer().is_none() {
				return Err(VulkanFrameError::Editor(
					"Invalid skin palette or missing immutable influence buffer".into(),
				));
			}
			let range = self.data.push(palette)?;
			self.ranges.push(Some(range));
		}
		if !self.data.matrices.is_empty() {
			self.buffer.write(&self.data.matrices)?;
		}
		Ok(())
	}
}
impl Drop for PaletteStorage {
	fn drop(&mut self) {
		unsafe {
			self.device.destroy_descriptor_pool(self.pool, None);
		}
	}
}

impl PaletteData {
	fn clear(&mut self) {
		self.matrices.clear();
		// Pointer identities are valid only within this preparation. The next
		// frame may change or replace a palette at the same address.
		self.shared.clear();
	}

	fn push(&mut self, palette: &[[f32; 16]]) -> Result<(u32, u32), VulkanFrameError> {
		if palette.is_empty() || palette.len() > 128 {
			return Err(VulkanFrameError::Editor(
				"Invalid skin palette or missing immutable influence buffer".into(),
			));
		}
		let key = (palette.as_ptr() as usize, palette.len());
		if let Some(&range) = self.shared.get(&key) {
			return Ok(range);
		}
		// Render objects borrow immutable palettes throughout preparation, so
		// parts sharing this slice also share its validation and packed data.
		if palette.iter().flatten().any(|value| !value.is_finite()) {
			return Err(VulkanFrameError::Editor(
				"Invalid skin palette or missing immutable influence buffer".into(),
			));
		}
		if self.matrices.len() + palette.len() > MAX_PALETTE_MATRICES {
			return Err(VulkanFrameError::Editor(
				"Frame skin palette budget exceeded".into(),
			));
		}
		let range = (self.matrices.len() as u32, palette.len() as u32);
		self.matrices.extend_from_slice(palette);
		self.shared.insert(key, range);
		Ok(range)
	}
}

/// Preserve the material lane when addressing a second or later instance.
pub(crate) fn apply_palette_range(push: &mut super::ModelPushConstants, base: u32, count: u32) {
	push.flags[1] = base;
	push.flags[2] = count;
}

#[cfg(test)]
#[path = "../../tests/unit/vulkan/skinning.rs"]
mod tests;
