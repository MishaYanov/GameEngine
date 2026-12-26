use ash::vk;

use super::selection::presentation_device_score;

#[test]
fn incompatible_discrete_gpus_do_not_outrank_compatible_integrated_gpus() {
	let mut discrete = vk::PhysicalDeviceProperties {
		device_type: vk::PhysicalDeviceType::DISCRETE_GPU,
		api_version: vk::API_VERSION_1_2,
		..Default::default()
	};
	assert_eq!(presentation_device_score(&discrete, vk::TRUE), None);
	discrete.api_version = vk::API_VERSION_1_3;
	assert_eq!(presentation_device_score(&discrete, vk::FALSE), None);

	let integrated = vk::PhysicalDeviceProperties {
		device_type: vk::PhysicalDeviceType::INTEGRATED_GPU,
		api_version: vk::API_VERSION_1_3,
		..Default::default()
	};
	assert_eq!(presentation_device_score(&integrated, vk::TRUE), Some(500));
	assert_eq!(presentation_device_score(&discrete, vk::TRUE), Some(1000));
}

#[test]
fn incomplete_lists_retry_with_more_storage_and_discard_partial_results() {
	let mut calls = 0;
	let devices = super::selection::enumerate_bounded(|count, devices: &mut [u32]| {
		assert_eq!(*count as usize, devices.len());
		assert!(!devices.is_empty());
		calls += 1;
		if calls == 1 {
			devices[0] = 999;
			*count = 1;
			return vk::Result::INCOMPLETE;
		}
		assert!(devices.len() > 8);
		devices[..2].copy_from_slice(&[1, 2]);
		*count = 2;
		vk::Result::SUCCESS
	})
	.unwrap();
	assert_eq!(devices, [1, 2]);
	assert_eq!(calls, 2);
}

#[test]
fn persistent_truncation_uses_device_groups() {
	use vk::Handle;

	unsafe extern "system" fn truncated(
		_: vk::Instance,
		_: *mut u32,
		_: *mut vk::PhysicalDevice,
	) -> vk::Result {
		vk::Result::INCOMPLETE
	}

	unsafe extern "system" fn groups(
		_: vk::Instance,
		count: *mut u32,
		output: *mut vk::PhysicalDeviceGroupProperties<'_>,
	) -> vk::Result {
		// SAFETY: the test's enumerator supplies writable count and output storage.
		unsafe {
			if output.is_null() || *count < 2 {
				return vk::Result::INCOMPLETE;
			}
			*count = 2;
			for i in 0..2 {
				let group = &mut *output.add(i);
				group.physical_device_count = 1;
				group.physical_devices[0] = vk::PhysicalDevice::from_raw(i as u64 + 1);
			}
		}
		vk::Result::SUCCESS
	}
	// SAFETY: signatures match the Vulkan ABI. Only these two functions are used.
	let instance = unsafe {
		ash::Instance::load_with(
			|name| {
				match name.to_bytes() {
					b"vkEnumeratePhysicalDevices" => truncated as *const (),
					b"vkEnumeratePhysicalDeviceGroups" => groups as *const (),
					_ => std::ptr::null(),
				}
				.cast()
			},
			vk::Instance::null(),
		)
	};
	assert_eq!(
		super::selection::physical_devices(&instance).unwrap(),
		[
			vk::PhysicalDevice::from_raw(1),
			vk::PhysicalDevice::from_raw(2)
		]
	);
}

#[test]
fn discrete_first_and_failed_candidate_falls_back_to_integrated() {
	use super::selection::try_ranked;
	use vk::Handle;
	let integrated = vk::PhysicalDevice::from_raw(1);
	let discrete = vk::PhysicalDevice::from_raw(2);
	let candidates = vec![(500, integrated), (1000, discrete)];
	assert_eq!(
		try_ranked(candidates.clone(), |device| Ok(Some(device))).unwrap(),
		discrete
	);
	let mut attempted = Vec::new();
	let chosen = try_ranked(candidates, |device| {
		attempted.push(device);
		if device == discrete {
			Err(vk::Result::ERROR_INITIALIZATION_FAILED.into())
		} else {
			Ok(Some(device))
		}
	})
	.unwrap();
	assert_eq!(attempted, [discrete, integrated]);
	assert_eq!(chosen, integrated);
}
