use super::*;

fn transitions(count: usize) -> MaterialInstances {
	MaterialInstances(Arc::new(
		(0..count)
			.map(|index| {
				(
					EntityKey::new(format!("mesh-{index:04}")).unwrap(),
					Transition {
						generation: 0,
						start_tick: 0,
						duration_ticks: 2048,
						from: 0.,
						to: 1.,
					},
				)
			})
			.collect(),
	))
}

#[test]
fn stable_keys_reuse_two_snapshots_and_preserve_delayed_readers() {
	let mut state = MaterialState::default();
	state.commit(transitions(100), 0);
	let mut retained = Arc::clone(state.snapshot());
	let first = Arc::as_ptr(&retained);
	state.commit(state.stage(), 1);
	let second = Arc::as_ptr(state.snapshot());
	assert_ne!(first, second);
	assert!(retained.values().all(|v| *v == 0.));
	retained.clone_from(state.snapshot());
	let delayed = Arc::clone(&retained);
	state.commit(state.stage(), 2);
	assert_eq!(Arc::as_ptr(state.snapshot()), first);
	retained.clone_from(state.snapshot());
	state.commit(state.stage(), 3);
	assert!(delayed.values().all(|v| *v == 1. / 2048.));
	assert!(retained.values().all(|v| *v == 2. / 2048.));
	assert!(state.snapshot().values().all(|v| *v == 3. / 2048.));
}

#[test]
fn replacing_one_key_never_reuses_an_obsolete_snapshot_layout() {
	let mut state = MaterialState::default();
	state.commit(transitions(2), 0);
	state.commit(state.stage(), 1);
	let mut staged = transitions(3);
	let removed = EntityKey::new("mesh-0000").unwrap();
	let added = EntityKey::new("mesh-0002").unwrap();
	staged.remove(&HashSet::from([removed.clone()]));
	assert!(state.commit(staged, 2));
	assert!(state.commit(state.stage(), 3));
	assert!(!state.snapshot().contains_key(&removed));
	assert_eq!(state.snapshot()[&added], 3. / 2048.);
	state.remove(&HashSet::from([added.clone()]), 3);
	assert!(!state.snapshot().contains_key(&added));
}

#[test]
#[ignore = "local CPU benchmark; run in release with --ignored --nocapture"]
fn measure_retained_material_snapshot() {
	use std::{hint::black_box, time::Instant};
	// A drawn scene holds the last snapshot until the next one is ready.
	// Include release of the outgoing frame, but exclude initial construction.
	let mut state = MaterialState::default();
	state.commit(transitions(1000), 0);
	let mut retained = Arc::clone(state.snapshot());
	let mut samples = Vec::with_capacity(1000);
	for tick in 1..=1064 {
		let start = Instant::now();
		let changed = state.commit(state.stage(), black_box(tick));
		retained.clone_from(state.snapshot());
		black_box(&retained);
		let elapsed = start.elapsed().as_secs_f64() * 1.0e6;
		assert!(changed);
		if tick > 64 {
			samples.push(elapsed);
		}
	}
	assert_eq!(retained.len(), 1000);
	assert!(retained.values().all(|v| *v == 1064. / 2048.));
	samples.sort_by(f64::total_cmp);
	println!(
		"1000 animated floats, previous frame retained, 1000 commits (us) p50={:.3} p95={:.3} max={:.3}",
		samples[499], samples[949], samples[999],
	);
}
