use super::*;

fn transitions(count: usize) -> MaterialInstances {
	MaterialInstances(Arc::new(
		(0..count)
			.map(|index| {
				(
					EntityKey::new(format!("mesh-{index:04}")).unwrap(),
					MaterialInstance {
						saturation: Some(Transition {
							start_tick: 0,
							duration_ticks: 2048,
							from: 0.,
							to: 1.,
						}),
						..Default::default()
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
	assert!(retained.values().all(|v| v.saturation == Some(0.)));
	retained.clone_from(state.snapshot());
	let delayed = Arc::clone(&retained);
	state.commit(state.stage(), 2);
	assert_eq!(Arc::as_ptr(state.snapshot()), first);
	retained.clone_from(state.snapshot());
	state.commit(state.stage(), 3);
	assert!(delayed.values().all(|v| v.saturation == Some(1. / 2048.)));
	assert!(retained.values().all(|v| v.saturation == Some(2. / 2048.)));
	assert!(
		state
			.snapshot()
			.values()
			.all(|v| v.saturation == Some(3. / 2048.))
	);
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
	assert_eq!(state.snapshot()[&added].saturation, Some(3. / 2048.));
	state.remove(&HashSet::from([added.clone()]), 3);
	assert!(!state.snapshot().contains_key(&added));
}

#[test]
fn scalar_clear_reuses_the_remaining_channel_and_replacement_generations_start_clean() {
	let key = EntityKey::new("mesh").unwrap();
	let entity = EntityData::new(key.clone(), "Mesh", "mesh.glb");
	let handle = |generation| RuntimeEntityHandle {
		world_id: "test".into(),
		key: key.clone(),
		generation,
	};
	let mut state = MaterialState::default();
	let update = |staged: &mut MaterialInstances, generation, parameter, value, duration, tick| {
		staged
			.set(
				&entity,
				&MaterialLibrary::default(),
				handle(generation),
				parameter,
				value,
				duration,
				tick,
			)
			.unwrap();
	};
	let mut staged = state.stage();
	update(&mut staged, 1, MaterialFloat::Saturation, 0., 4, 1);
	update(&mut staged, 1, MaterialFloat::Dissolve, 0.75, 0, 1);
	assert!(state.commit(staged, 1));
	let mut staged = state.stage();
	update(&mut staged, 1, MaterialFloat::Saturation, 0., 4, 2);
	update(&mut staged, 1, MaterialFloat::Dissolve, 0.75, 0, 2);
	assert!(Arc::ptr_eq(&state.instances.0, &staged.0));
	update(&mut staged, 1, MaterialFloat::Dissolve, 0., 0, 2);
	assert!(state.commit(staged, 2));
	assert!(state.commit(state.stage(), 3));
	assert_eq!(state.snapshot()[&key].saturation, Some(0.5));
	assert_eq!(state.snapshot()[&key].dissolve, None);
	let mut staged = state.stage();
	update(&mut staged, 2, MaterialFloat::Transparency, 0.5, 0, 4);
	assert!(state.commit(staged, 4));
	assert_eq!(state.snapshot()[&key].saturation, None);
	assert_eq!(state.snapshot()[&key].transparency, Some(0.5));
	assert!(!state.needs_tick());
	let mut staged = state.stage();
	update(&mut staged, 2, MaterialFloat::Transparency, 0., 0, 5);
	assert!(state.commit(staged, 5));
	assert!(state.snapshot().is_empty());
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
	assert!(
		retained
			.values()
			.all(|v| v.saturation == Some(1064. / 2048.))
	);
	samples.sort_by(f64::total_cmp);
	println!(
		"1000 animated floats, previous frame retained, 1000 commits (us) p50={:.3} p95={:.3} max={:.3}",
		samples[499], samples[949], samples[999],
	);
}
