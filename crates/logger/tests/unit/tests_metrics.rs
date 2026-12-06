use super::*;

fn resource(bytes: u64) -> ResourceRecord {
	ResourceRecord {
		id: 0,
		kind: "buffer".into(),
		handle: "0x1".into(),
		label: "mesh vertices".into(),
		details: "VERTEX_BUFFER".into(),
		payload_bytes: 17,
		allocation_bytes: bytes,
		memory_type: Some(0),
		memory_heap: Some(0),
		device_local: true,
		host_visible: true,
		created_ms: 0,
		released_ms: None,
	}
}

#[test]
fn allocation_totals_include_alignment_and_shared_owners_count_once() {
	let metrics = ResourceMetrics::new("test GPU").unwrap();
	let first = Arc::new(metrics.track(resource(256)));
	let clone = Arc::clone(&first);
	let second = metrics.track(resource(512));
	let snapshot = metrics.snapshot();
	assert_eq!(snapshot.totals.live_resources, 2);
	assert_eq!(snapshot.totals.payload_bytes, 34);
	assert_eq!(snapshot.totals.allocation_bytes, 768);
	assert_eq!(snapshot.totals.device_local_bytes, 768);
	assert_eq!(snapshot.totals.host_visible_bytes, 768);
	drop(clone);
	assert_eq!(metrics.snapshot().totals.live_resources, 2);
	drop(second);
	drop(first);
	metrics.close();
	let snapshot = metrics.snapshot();
	assert!(snapshot.closed);
	assert_eq!(snapshot.totals.live_resources, 0);
	assert_eq!(snapshot.totals.allocation_bytes, 0);
	assert_eq!(snapshot.totals.peak_allocation_bytes, 768);
	assert_eq!(snapshot.totals.allocated_bytes_total, 768);
	assert_eq!(snapshot.totals.released_resources, 2);
	assert!(
		snapshot
			.recent_released
			.iter()
			.all(|r| r.released_ms.is_some())
	);
}

#[test]
fn summary_preserves_frame_and_allocation_totals_without_inventory() {
	let metrics = ResourceMetrics::summary("test GPU").unwrap();
	let guard = metrics.track(resource(512));
	guard.set_label("unused");
	metrics.frame(17, 23, 75, Some(2.25));
	let live = metrics.snapshot();
	assert!(!live.inventory_available);
	assert!(!live.inventory_truncated);
	assert!(live.resources.is_empty());
	assert_eq!(live.totals.allocation_bytes, 512);
	assert_eq!(live.totals.by_kind["buffer"], 1);
	assert_eq!(live.frame.draw_calls, 17);
	assert_eq!(live.frame.gpu_time_ms, Some(2.25));
	drop(guard);
	metrics.close();
	let closed = metrics.snapshot();
	assert!(closed.closed);
	assert!(closed.recent_released.is_empty());
	assert_eq!(closed.totals.allocation_bytes, 0);
	assert_eq!(closed.totals.peak_allocation_bytes, 512);
}

#[test]
fn snapshots_without_the_inventory_flag_remain_readable() {
	let metrics = ResourceMetrics::new("test GPU").unwrap();
	let mut legacy = serde_json::to_value(metrics.snapshot()).unwrap();
	legacy
		.as_object_mut()
		.unwrap()
		.remove("inventory_available");
	let snapshot: MetricsSnapshot = serde_json::from_value(legacy).unwrap();
	assert!(snapshot.inventory_available);
	assert!(snapshot.presentation.is_none());
	metrics.close();
}

#[test]
fn optional_presentation_window_keeps_long_gaps_and_reports_eviction() {
	let metrics = ResourceMetrics::summary("test GPU").unwrap();
	assert!(metrics.snapshot().presentation.is_none());
	let first = Instant::now();
	let call = Duration::from_micros(1800);
	metrics.frame(1, 2, 3, Some(4.0));
	metrics.presentation(first, first + call);
	let start = metrics.snapshot().presentation.unwrap();
	assert_eq!(start.samples[0].gap_us, None);
	assert_eq!(start.samples[0].queue_present_us, 1800);
	assert_eq!(start.samples[0].gpu_time_ms, Some(4.0));

	let next = first + Duration::from_millis(380);
	metrics.presentation(next, next + call);
	for offset in 1..MAX_PRESENTATION_SAMPLES {
		let time = next + Duration::from_millis(offset as u64 * 15);
		metrics.presentation(time, time + call);
	}
	let filled = metrics.snapshot().presentation.unwrap();
	assert_eq!(filled.samples.len(), MAX_PRESENTATION_SAMPLES);
	assert_eq!(filled.discarded_samples, 1);
	assert_eq!(filled.samples[0].gap_us, Some(380_000));
	assert_eq!(metrics.snapshot().frame.frames, 1);
	metrics.close();
}

#[test]
fn frame_details_are_bounded_and_keep_the_gpu_submission_identity() {
	let metrics = ResourceMetrics::summary("test GPU").unwrap();
	let origin = Instant::now();
	for offset in 0..=MAX_PRESENTATION_DETAILS {
		let submission = metrics.frame(1, 2, 3, Some(4.0));
		let started = origin + Duration::from_millis(offset as u64 * 17);
		metrics.presentation_with_detail(
			started,
			started + Duration::from_micros(25),
			Some(PresentationDetail {
				submission,
				cpu: HostFrameTiming {
					frame_to_present_us: 1250,
					acquire_image_us: Some(816),
					..HostFrameTiming::default()
				},
				gpu: (submission > 1).then(|| GpuFrameTiming {
					submission: submission - 1,
					total_ms: 4.0,
					shadow_and_setup_ms: Some(1.0),
				}),
				previous_frame_fences: Some(FrameFenceReadiness {
					acquisition_signaled: Some(true),
					submission_signaled: Some(false),
				}),
			}),
		);
	}
	let snapshot = metrics.snapshot();
	let serialized = serde_json::to_vec(&snapshot).unwrap();
	assert!(serialized.len() < MAX_SNAPSHOT_BYTES);
	let decoded: MetricsSnapshot = serde_json::from_slice(&serialized).unwrap();
	let captured = decoded.presentation.unwrap();
	assert_eq!(captured.discarded_samples, 0);
	assert_eq!(captured.samples.len(), MAX_PRESENTATION_DETAILS + 1);
	assert!(captured.samples[0].detail.is_none());
	assert_eq!(captured.samples[1].gap_us, Some(17_000));
	let detail = captured.samples[1].detail.as_deref().unwrap();
	assert_eq!(detail.submission, 2);
	assert_eq!(detail.gpu.unwrap().submission, 1);
	assert_eq!(detail.cpu.acquire_image_us, Some(816));
	assert_eq!(
		detail.previous_frame_fences.unwrap().submission_signaled,
		Some(false)
	);
	metrics.close();
}

#[test]
fn detail_limits_do_not_change_exact_aggregate_accounting() {
	let metrics = ResourceMetrics::new("test GPU").unwrap();
	let guards: Vec<_> = (0..MAX_RESOURCES + 7)
		.map(|_| metrics.track(resource(256)))
		.collect();
	let snapshot = metrics.snapshot();
	assert!(snapshot.inventory_truncated);
	assert_eq!(snapshot.resources.len(), MAX_RESOURCES);
	assert_eq!(snapshot.totals.live_resources, (MAX_RESOURCES + 7) as u64);
	assert_eq!(
		snapshot.totals.allocation_bytes,
		(MAX_RESOURCES + 7) as u64 * 256
	);
	drop(guards);
	let snapshot = metrics.snapshot();
	assert_eq!(snapshot.totals.allocation_bytes, 0);
	assert_eq!(snapshot.totals.live_resources, 0);
	assert_eq!(snapshot.recent_released.len(), MAX_RELEASED);
	metrics.close();
}

#[test]
fn owned_metric_names_are_strict_and_text_and_frame_samples_are_bounded() {
	assert!(owned_file("vulkan-metrics-1.json"));
	assert!(owned_file("vulkan-metrics-123.tmp"));
	for name in [
		"vulkan-metrics-.json",
		"vulkan-metrics-../other.json",
		"other.json",
		"vulkan-metrics-1.json.bak",
	] {
		assert!(!owned_file(name));
	}
	let metrics = ResourceMetrics::new(&"🎮".repeat(200)).unwrap();
	let guard = metrics.track(resource(256));
	guard.set_label(&"é".repeat(200));
	metrics.frame(3, 6, 9, Some(f64::NAN));
	let snapshot = metrics.snapshot();
	assert!(snapshot.gpu_name.len() <= 256);
	assert!(snapshot.resources[0].label.len() <= 256);
	assert_eq!(snapshot.frame.gpu_time_ms, None);
	assert_eq!(snapshot.frame.frames, 1);
	drop(guard);
	metrics.close();
}
