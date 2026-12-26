use std::ffi::CStr;

use ash::{Instance, khr::swapchain, vk};

use super::{QueueFamilies, VulkanDevice, VulkanDeviceError, VulkanSurface};

impl VulkanDevice {
	pub(crate) fn headless_physical_device(
		instance: &Instance,
	) -> Result<vk::PhysicalDevice, VulkanDeviceError> {
		physical_devices(instance)?
			.into_iter()
			.filter(|device| find_graphics_queue_family(instance, *device).is_some())
			.max_by_key(|device| {
				let properties = unsafe { instance.get_physical_device_properties(*device) };

				score_device(&properties)
			})
			.ok_or(VulkanDeviceError::NoSuitablePhysicalDevice)
	}
}

// Some switchable graphics layers return INCOMPLETE even on a count-only call.
// Supply initialized storage directly and grow it without trusting a stale count.
// Stop after six attempts so a faulty layer cannot hang startup.
pub(super) fn enumerate_bounded<T: Default + Clone>(
	mut fill: impl FnMut(&mut u32, &mut [T]) -> vk::Result,
) -> Result<Vec<T>, vk::Result> {
	for capacity in [8, 16, 32, 64, 128, 256] {
		let mut values = vec![T::default(); capacity];
		let mut count = capacity as u32;
		match fill(&mut count, &mut values) {
			vk::Result::INCOMPLETE => continue,
			vk::Result::SUCCESS if count as usize > capacity => continue,
			vk::Result::SUCCESS => {
				values.truncate(count as usize);
				return Ok(values);
			}
			error => return Err(error),
		}
	}
	Err(vk::Result::INCOMPLETE)
}

pub(in crate::vulkan) fn physical_devices(
	instance: &Instance,
) -> Result<Vec<vk::PhysicalDevice>, vk::Result> {
	let result = enumerate_bounded(|count, devices: &mut [vk::PhysicalDevice]| {
		// SAFETY: count is the length of this live, writable output slice.
		unsafe {
			(instance.fp_v1_0().enumerate_physical_devices)(
				instance.handle(),
				count,
				devices.as_mut_ptr(),
			)
		}
	});
	if !matches!(result, Err(vk::Result::INCOMPLETE)) {
		return result;
	}

	// Vulkan 1.1+ groups include singleton devices. Try this separate entry
	// point if a layer persistently truncates ordinary device enumeration.
	engine_logger::warn!(target: "vulkan", "Incomplete GPU list, trying physical device groups");
	let groups = enumerate_bounded(
		|count, groups: &mut [vk::PhysicalDeviceGroupProperties<'_>]| {
			// SAFETY: the engine requires Vulkan 1.3, count matches the slice,
			// and Default initializes every group's sType and null pNext.
			unsafe {
				(instance.fp_v1_1().enumerate_physical_device_groups)(
					instance.handle(),
					count,
					groups.as_mut_ptr(),
				)
			}
		},
	)?;
	let mut devices = Vec::new();
	for group in groups {
		let members = group
			.physical_devices
			.get(..group.physical_device_count as usize)
			.ok_or(vk::Result::INCOMPLETE)?;
		devices.extend_from_slice(members);
	}
	Ok(devices)
}

pub(super) fn open_preferred_device(
	instance: &Instance,
	surface: &VulkanSurface,
	mut open: impl FnMut(vk::PhysicalDevice, QueueFamilies) -> Result<VulkanDevice, VulkanDeviceError>,
) -> Result<VulkanDevice, VulkanDeviceError> {
	let devices = physical_devices(instance)?;
	let mut candidates = Vec::new();
	for physical_device in devices {
		let properties = unsafe { instance.get_physical_device_properties(physical_device) };
		if properties.api_version < vk::API_VERSION_1_3 {
			continue;
		}
		let mut dynamic_rendering = vk::PhysicalDeviceDynamicRenderingFeatures::default();
		let mut features = vk::PhysicalDeviceFeatures2::default().push_next(&mut dynamic_rendering);
		unsafe { instance.get_physical_device_features2(physical_device, &mut features) };
		if let Some(score) =
			presentation_device_score(&properties, dynamic_rendering.dynamic_rendering)
		{
			candidates.push((score, physical_device));
		}
	}

	try_ranked(candidates, |physical_device| {
		if !supports_swapchain(instance, physical_device)? {
			return Ok(None);
		}
		let Some(queues) = find_queue_families(instance, surface, physical_device)? else {
			return Ok(None);
		};
		if surface.formats(physical_device)?.is_empty()
			|| surface.present_modes(physical_device)?.is_empty()
		{
			return Ok(None);
		}
		let device = open(physical_device, queues)?;
		let properties = unsafe { instance.get_physical_device_properties(physical_device) };
		engine_logger::info!(target: "vulkan", "Selected {:?} vendor={:#06x} device={:#06x}", properties.device_type, properties.vendor_id, properties.device_id);
		Ok(Some(device))
	})
}

pub(super) fn try_ranked<T>(
	mut candidates: Vec<(u32, vk::PhysicalDevice)>,
	mut probe: impl FnMut(vk::PhysicalDevice) -> Result<Option<T>, VulkanDeviceError>,
) -> Result<T, VulkanDeviceError> {
	candidates.sort_by_key(|candidate| std::cmp::Reverse(candidate.0));
	let mut first_error = None;
	for (_, device) in candidates {
		match probe(device) {
			Ok(Some(result)) => return Ok(result),
			Ok(None) => continue,
			Err(error) => {
				engine_logger::warn!(target: "vulkan", "Skipping GPU after presentation initialization failed: {error}");
				first_error.get_or_insert(error);
			}
		}
	}
	Err(first_error.unwrap_or(VulkanDeviceError::NoSuitablePhysicalDevice))
}

fn find_queue_families(
	instance: &Instance,
	surface: &VulkanSurface,
	physical_device: vk::PhysicalDevice,
) -> Result<Option<QueueFamilies>, VulkanDeviceError> {
	let properties =
		unsafe { instance.get_physical_device_queue_family_properties(physical_device) };

	let mut graphics = None;
	let mut present = None;

	for (index, queue_family) in properties.iter().enumerate() {
		let index = index as u32;

		if queue_family.queue_count == 0 {
			continue;
		}

		if queue_family.queue_flags.contains(vk::QueueFlags::GRAPHICS) {
			graphics = Some(index);
		}

		if surface.supports_presentation(physical_device, index)? {
			present = Some(index);
		}

		if graphics.is_some() && present.is_some() {
			break;
		}
	}

	Ok(match (graphics, present) {
		(Some(graphics), Some(present)) => Some(QueueFamilies { graphics, present }),

		_ => None,
	})
}

fn supports_swapchain(
	instance: &Instance,
	physical_device: vk::PhysicalDevice,
) -> Result<bool, VulkanDeviceError> {
	let extensions = unsafe { instance.enumerate_device_extension_properties(physical_device)? };

	Ok(extensions.iter().any(|extension| {
		let name = unsafe { CStr::from_ptr(extension.extension_name.as_ptr()) };

		name == swapchain::NAME
	}))
}

fn score_device(properties: &vk::PhysicalDeviceProperties) -> u32 {
	match properties.device_type {
		vk::PhysicalDeviceType::DISCRETE_GPU => 1000,

		vk::PhysicalDeviceType::INTEGRATED_GPU => 500,

		vk::PhysicalDeviceType::VIRTUAL_GPU => 250,

		vk::PhysicalDeviceType::CPU => 100,

		_ => 0,
	}
}

pub(super) fn presentation_device_score(
	properties: &vk::PhysicalDeviceProperties,
	dynamic_rendering: vk::Bool32,
) -> Option<u32> {
	(properties.api_version >= vk::API_VERSION_1_3 && dynamic_rendering == vk::TRUE)
		.then(|| score_device(properties))
}

pub(super) fn find_graphics_queue_family(
	instance: &Instance,
	physical_device: vk::PhysicalDevice,
) -> Option<u32> {
	let queue_families =
		unsafe { instance.get_physical_device_queue_family_properties(physical_device) };

	queue_families
		.iter()
		.enumerate()
		.find(|(_, family)| {
			family.queue_count > 0 && family.queue_flags.contains(vk::QueueFlags::GRAPHICS)
		})
		.map(|(index, _)| index as u32)
}
