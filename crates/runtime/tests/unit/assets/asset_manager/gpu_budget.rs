use super::*;

#[test]
fn conservative_budget_skips_sweeps_until_pressure_and_rejects_oversized_requests() {
	let mut assets = GpuBudget::default();
	assets.allocations.push(GpuAllocation {
		resource: GpuReference::Mesh(Weak::new()),
		bytes: 4,
	});
	assets.bytes = 4;
	assets.admit(4, 1).unwrap();
	assert_eq!(
		assets.allocations.len(),
		1,
		"ordinary upload must not sweep allocations"
	);
	assets.admit(GpuBudget::MAX_BYTES, 1).unwrap();
	assert!(assets.allocations.is_empty());
	assert_eq!(assets.bytes, 0);
	assert!(assets.admit(usize::MAX, 1).is_err());
	assert!(assets.admit(0, GpuBudget::MAX_RESOURCES + 1).is_err());
}

#[test]
fn streaming_gpu_limit_rejects_before_upload_and_restores_normal_admission() {
	let mut assets = GpuBudget::default();
	assets.set_limits(120, 4).unwrap();
	assets.begin_streaming_admission(Some(80));
	assert!(assets.admit(80, 1).is_ok());
	assert!(assets.admit(81, 1).is_err());
	let exceeded = assets.finish_streaming_admission().unwrap();
	assert_eq!(
		exceeded.kind,
		crate::world_streaming::ResidencyBudgetKind::GpuBytes
	);
	assert_eq!((exceeded.required, exceeded.limit), (81, 80));
	assert!(assets.admit(120, 1).is_ok());
	assert!(assets.admit(121, 1).is_err());
}
