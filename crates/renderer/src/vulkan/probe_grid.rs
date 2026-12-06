//! Bounded runtime input and GPU upload for one diffuse irradiance volume.

use ash::{Instance, vk};

use super::{VulkanBuffer, VulkanBufferError, VulkanDevice, upload};

const PROBE_HEADER_ROWS: usize = 3;
const MAX_PROBE_IRRADIANCE: f32 = 64.0;

/// World-space probe lattice containing linear RGB diffuse irradiance.
/// The sample order is X first, then Y, then Z.
#[derive(Debug, Clone, Copy)]
pub struct ProbeGridInput<'a> {
	pub origin: [f32; 3],
	pub spacing: [f32; 3],
	pub dimensions: [u32; 3],
	pub irradiance: &'a [[f32; 3]],
}

pub(super) struct ProbeGridSlot {
	fallback: VulkanBuffer,
	pub(super) active: Option<VulkanBuffer>,
}

impl ProbeGridInput<'_> {
	pub(crate) fn upload(
		self,
		instance: &Instance,
		device: &VulkanDevice,
	) -> Result<VulkanBuffer, String> {
		let rows = self.storage_rows()?;
		let size = size_of_val(rows.as_slice()) as u64;
		let staging = VulkanBuffer::new(
			instance,
			device,
			size,
			vk::BufferUsageFlags::TRANSFER_SRC,
			vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
		)
		.map_err(|error| format!("Stage probe grid: {error}"))?;
		staging
			.write(&rows)
			.map_err(|error| format!("Stage probe grid: {error}"))?;
		let buffer = VulkanBuffer::new(
			instance,
			device,
			size,
			vk::BufferUsageFlags::TRANSFER_DST | vk::BufferUsageFlags::STORAGE_BUFFER,
			vk::MemoryPropertyFlags::DEVICE_LOCAL,
		)
		.map_err(|error| format!("Allocate probe grid: {error}"))?;
		buffer.set_debug_label("Diffuse irradiance grid");
		let (_, buffer) = upload::submit(
			device,
			(staging, buffer),
			|(staging, buffer), raw, command| {
				let barrier = vk::BufferMemoryBarrier::default()
					.buffer(buffer.raw())
					.size(size)
					.src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
					.dst_access_mask(vk::AccessFlags::SHADER_READ)
					.src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
					.dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED);
				unsafe {
					raw.cmd_copy_buffer(
						command,
						staging.raw(),
						buffer.raw(),
						&[vk::BufferCopy::default().size(size)],
					);
					raw.cmd_pipeline_barrier(
						command,
						vk::PipelineStageFlags::TRANSFER,
						vk::PipelineStageFlags::FRAGMENT_SHADER,
						vk::DependencyFlags::empty(),
						&[],
						&[barrier],
						&[],
					);
				}
			},
		)
		.map_err(|error| format!("Upload probe grid: {error:?}"))?;
		Ok(buffer)
	}

	fn storage_rows(self) -> Result<Vec<[u32; 4]>, &'static str> {
		if self
			.dimensions
			.iter()
			.any(|dimension| !(2..=16).contains(dimension))
		{
			return Err("Probe grids need 2–16 samples per axis");
		}
		let samples = self
			.dimensions
			.into_iter()
			.map(|dimension| dimension as usize)
			.product::<usize>();
		if self.irradiance.len() != samples {
			return Err("Probe grid sample count does not match grid dimensions");
		}
		for axis in 0..3 {
			let origin = self.origin[axis];
			let spacing = self.spacing[axis];
			if !origin.is_finite()
				|| spacing <= 0.0
				|| !spacing.is_normal()
				|| !spacing.recip().is_normal()
			{
				return Err(
					"Probe grids require a finite origin and positive representable spacing",
				);
			}
			let position = |index: u32| spacing.mul_add(index as f32, origin);
			if (1..self.dimensions[axis])
				.any(|i| !position(i).is_finite() || position(i) <= position(i - 1))
			{
				return Err("Probe grid positions must be finite and distinct");
			}
		}
		if self
			.irradiance
			.iter()
			.flatten()
			.any(|channel| !(0.0..=MAX_PROBE_IRRADIANCE).contains(channel))
		{
			return Err("Probe grid irradiance needs finite linear RGB from 0 to 64");
		}
		let padded = |[x, y, z]: [f32; 3]| [x, y, z, 0.0].map(f32::to_bits);
		let mut rows = Vec::with_capacity(PROBE_HEADER_ROWS + samples);
		rows.push(padded(self.origin));
		rows.push(padded(self.spacing.map(f32::recip)));
		let [width, height, depth] = self.dimensions;
		rows.push([width, height, depth, 0]);
		rows.extend(self.irradiance.iter().copied().map(padded));
		Ok(rows)
	}
}

impl ProbeGridSlot {
	pub(super) fn new(device: &VulkanDevice) -> Result<Self, VulkanBufferError> {
		let rows = [[0_u32; 4]; PROBE_HEADER_ROWS];
		let fallback = VulkanBuffer::host_storage(device, size_of_val(&rows) as u64)?;
		fallback.write(&rows)?;
		fallback.set_debug_label("Inactive irradiance grid");
		Ok(Self {
			fallback,
			active: None,
		})
	}

	pub(super) fn descriptor(&self, candidate: Option<&VulkanBuffer>) -> vk::DescriptorBufferInfo {
		let buffer = candidate.unwrap_or(&self.fallback);
		vk::DescriptorBufferInfo::default()
			.buffer(buffer.raw())
			.range(buffer.size())
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn storage_pads_header_and_x_major_irradiance_for_std430() {
		let irradiance = std::array::from_fn::<_, 12, _>(|i| [i as f32, i as f32 / 2.0, 0.0]);
		let input = ProbeGridInput {
			origin: [-3.0, 8.0, 2.0],
			spacing: [0.25, 2.0, 4.0],
			dimensions: [3, 2, 2],
			irradiance: &irradiance,
		};
		let rows = input.storage_rows().unwrap();
		assert_eq!(size_of_val(rows.as_slice()), 240);
		assert_eq!(rows[0].map(f32::from_bits), [-3.0, 8.0, 2.0, 0.0]);
		assert_eq!(rows[1].map(f32::from_bits), [4.0, 0.5, 0.25, 0.0]);
		assert_eq!(rows[2], [3, 2, 2, 0]);
		for (row, rgb) in rows[3..].iter().zip(irradiance) {
			assert_eq!(&row.map(f32::from_bits)[..3], &rgb);
		}
	}

	#[test]
	fn rejects_unrepresentable_geometry_and_invalid_channels_before_allocation() {
		let mut irradiance = [[1.0; 3]; 8];
		let valid = ProbeGridInput {
			origin: [0.0; 3],
			spacing: [1.0; 3],
			dimensions: [2; 3],
			irradiance: &irradiance,
		};
		for input in [
			ProbeGridInput {
				dimensions: [17, 2, 2],
				..valid
			},
			ProbeGridInput {
				origin: [f32::INFINITY, 0.0, 0.0],
				..valid
			},
			ProbeGridInput {
				origin: [10_000_000.0; 3],
				spacing: [0.01; 3],
				..valid
			},
			ProbeGridInput {
				origin: [f32::MAX; 3],
				spacing: [f32::MAX; 3],
				..valid
			},
			ProbeGridInput {
				spacing: [f32::NAN, 1.0, 1.0],
				..valid
			},
			ProbeGridInput {
				irradiance: &irradiance[..7],
				..valid
			},
		] {
			assert!(input.storage_rows().is_err(), "{input:?}");
		}
		for channel in [65.0, f32::INFINITY, f32::NAN, -1.0] {
			let mut samples = irradiance;
			samples[0][0] = channel;
			assert!(
				ProbeGridInput {
					irradiance: &samples,
					..valid
				}
				.storage_rows()
				.is_err()
			);
		}
		irradiance[7] = [64.0; 3];
		assert!(
			ProbeGridInput {
				irradiance: &irradiance,
				origin: [0.0; 3],
				spacing: [1.0; 3],
				dimensions: [2; 3]
			}
			.storage_rows()
			.is_ok()
		);
	}
}
