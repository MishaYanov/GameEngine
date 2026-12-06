use ash::{Device, vk};

use crate::vulkan::VulkanDevice;

pub(in crate::vulkan) struct GpuTimer {
	_metrics: engine_logger::metrics::ResourceGuard,
	device: Device,
	pool: vk::QueryPool,
	valid_bits: u32,
	period_ns: f32,
	boundary: bool,
	pending: bool,
	last_ms: Option<f64>,
	last_boundary_ms: Option<f64>,
}

impl GpuTimer {
	pub(in crate::vulkan) fn new(device: &VulkanDevice) -> Result<Option<Self>, vk::Result> {
		Self::with_boundary(device, false)
	}

	pub(super) fn with_boundary(
		device: &VulkanDevice,
		boundary: bool,
	) -> Result<Option<Self>, vk::Result> {
		let Some((valid_bits, period_ns)) = device.timestamp_properties() else {
			return Ok(None);
		};
		let count = if boundary { 3 } else { 2 };
		let info = vk::QueryPoolCreateInfo::default()
			.query_type(vk::QueryType::TIMESTAMP)
			.query_count(count);
		let pool = unsafe { device.raw().create_query_pool(&info, None)? };
		Ok(Some(Self {
			_metrics: crate::metrics::object(
				device.raw(),
				"query_pool",
				pool,
				"GPU timestamp queries",
				if boundary { "count=3" } else { "count=2" },
			),
			device: device.raw().clone(),
			pool,
			valid_bits,
			period_ns,
			boundary,
			pending: false,
			last_ms: None,
			last_boundary_ms: None,
		}))
	}

	pub(in crate::vulkan) fn collect(&mut self) -> Result<bool, vk::Result> {
		if !self.pending {
			return Ok(false);
		}
		// [timestamp, availability] per query. Never use WAIT: profiling must
		// not add synchronization to the renderer's existing frame fence.
		let count = if self.boundary { 3 } else { 2 };
		let mut samples = [[0_u64; 2]; 3];
		match unsafe {
			self.device.get_query_pool_results(
				self.pool,
				0,
				&mut samples[..count],
				vk::QueryResultFlags::TYPE_64 | vk::QueryResultFlags::WITH_AVAILABILITY,
			)
		} {
			Ok(()) | Err(vk::Result::NOT_READY) => {}
			Err(error) => return Err(error),
		}
		let available = samples[..2].iter().all(|sample| sample[1] != 0);
		if available {
			let mask = u64::MAX >> (64 - self.valid_bits);
			let elapsed = |index: usize| {
				let ticks = samples[index][0].wrapping_sub(samples[0][0]) & mask;
				ticks as f64 * self.period_ns as f64 / 1_000_000.0
			};
			let total = elapsed(1);
			self.last_ms = Some(total);
			self.last_boundary_ms = (self.boundary && samples[2][1] != 0)
				.then(|| elapsed(2))
				.filter(|value| *value <= total);
		}
		self.pending = false;
		Ok(available)
	}

	/// Start measuring commands on this device's recording command buffer.
	///
	/// # Safety
	///
	/// The command buffer must be recording outside a render pass. The previous
	/// submission using this query pool must have completed.
	pub(in crate::vulkan) unsafe fn record_begin(&self, command_buffer: vk::CommandBuffer) {
		unsafe {
			self.device.cmd_reset_query_pool(
				command_buffer,
				self.pool,
				0,
				if self.boundary { 3 } else { 2 },
			);
			self.device.cmd_write_timestamp(
				command_buffer,
				vk::PipelineStageFlags::TOP_OF_PIPE,
				self.pool,
				0,
			);
		}
	}

	/// Record the opt-in completion timestamp after shadow setup and draws.
	/// The command buffer must be recording with this pool reset by `record_begin`.
	pub(super) unsafe fn record_boundary(&self, command_buffer: vk::CommandBuffer) {
		if self.boundary {
			unsafe {
				self.device.cmd_write_timestamp(
					command_buffer,
					vk::PipelineStageFlags::BOTTOM_OF_PIPE,
					self.pool,
					2,
				)
			};
		}
	}

	/// # Safety
	///
	/// The command buffer must still be recording and have called
	/// `record_begin` for this query pool.
	pub(in crate::vulkan) unsafe fn record_end(&self, command_buffer: vk::CommandBuffer) {
		unsafe {
			self.device.cmd_write_timestamp(
				command_buffer,
				vk::PipelineStageFlags::BOTTOM_OF_PIPE,
				self.pool,
				1,
			);
		}
	}

	pub(in crate::vulkan) fn mark_submitted(&mut self) {
		self.pending = true;
	}

	pub(in crate::vulkan) fn last_ms(&self) -> Option<f64> {
		self.last_ms
	}

	pub(super) fn last_boundary_ms(&self) -> Option<f64> {
		self.last_boundary_ms
	}
}

impl Drop for GpuTimer {
	fn drop(&mut self) {
		unsafe {
			self.device.destroy_query_pool(self.pool, None);
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::vulkan::VulkanInstance;

	#[test]
	#[ignore = "requires a Vulkan 1.3 GPU and validation-layer SDK"]
	fn native_frame_split_uses_nonblocking_timestamp_reads() {
		let instance = VulkanInstance::new().unwrap();
		let device = VulkanDevice::rendering_for_test(instance.raw()).unwrap();
		let mut timer = GpuTimer::with_boundary(&device, true)
			.unwrap()
			.expect("GPU timestamp support");
		assert!(!timer.collect().unwrap());
		crate::vulkan::upload::submit(&device, (), |_, _, command| unsafe {
			timer.record_begin(command);
			timer.record_boundary(command);
			timer.record_end(command);
		})
		.unwrap();
		timer.mark_submitted();
		assert!(timer.collect().unwrap());
		let total_ms = timer.last_ms().unwrap();
		let boundary_ms = timer.last_boundary_ms().unwrap();
		assert!((0.0..=total_ms).contains(&boundary_ms));
		assert!(!timer.collect().unwrap());
	}
}
