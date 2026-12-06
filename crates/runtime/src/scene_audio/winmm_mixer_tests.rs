use std::{
	cell::{Cell, RefCell},
	path::Path,
	rc::Rc,
	sync::Arc,
};

use bridge::audio_clip::read_external;
use engine_core::{
	EntityKey,
	asset_catalog::AssetId,
	components::{AudioSourceBus, AudioSourceSpatial, ComponentId},
	scene_audio::{SceneAudioOwner, SceneAudioVoice},
};

use super::*;
use crate::scene_audio::{SceneAudioMix, mixer::VoiceAcoustics};

#[derive(Default)]
struct FakeState {
	operations: RefCell<Vec<&'static str>>,
	completed: Cell<u8>,
	submitted: Cell<u8>,
	fail_prepare: Cell<Option<usize>>,
	fail_unprepare: Cell<Option<usize>>,
	fail_write: Cell<Option<usize>>,
	fail_restart: Cell<bool>,
	fail_reset: Cell<bool>,
	retained_context: Cell<bool>,
}

#[derive(Default)]
struct FakeDevice(Rc<FakeState>);

impl FakeDevice {
	fn call(&self, operation: &'static str, fail_at: Option<usize>) -> Result<(), WinmmError> {
		let mut operations = self.0.operations.borrow_mut();
		operations.push(operation);
		if fail_at
			== Some(
				operations
					.iter()
					.filter(|&&value| value == operation)
					.count(),
			) {
			return Err(WinmmError {
				operation,
				status: u32::MAX,
			});
		}
		Ok(())
	}
}

impl OutputDevice for FakeDevice {
	unsafe fn prepare(&mut self, _header: *mut WAVEHDR) -> Result<(), WinmmError> {
		self.call("prepare", self.0.fail_prepare.get())
	}

	unsafe fn unprepare(&mut self, _header: *mut WAVEHDR) -> Result<(), WinmmError> {
		self.call("unprepare", self.0.fail_unprepare.get())
	}

	unsafe fn write(&mut self, _header: *mut WAVEHDR) -> Result<(), WinmmError> {
		self.call("write", self.0.fail_write.get())?;
		self.0.submitted.set(self.0.submitted.get() + 1);
		Ok(())
	}

	fn pause(&mut self) -> Result<(), WinmmError> {
		self.call("pause", None)
	}

	fn restart(&mut self) -> Result<(), WinmmError> {
		self.call("restart", self.0.fail_restart.get().then_some(1))
	}

	fn reset(&mut self) -> Result<(), WinmmError> {
		self.call("reset", self.0.fail_reset.get().then_some(1))?;
		self.0.completed.set((1 << self.0.submitted.replace(0)) - 1);
		Ok(())
	}

	fn take_completed(&self) -> u8 {
		self.0.completed.replace(0)
	}

	fn wait(&self, _timeout: Duration) -> Result<bool, WinmmError> {
		Ok(self.0.completed.get() != 0)
	}

	fn retain_callback_context(&mut self) {
		self.0.retained_context.set(true);
	}
}

fn silent_loop(voices: usize) -> SceneMixer {
	let mut mixer = SceneMixer::default();
	let owner = SceneAudioOwner {
		run_id: "native-mixer-fixture".into(),
		scene_generation: 1,
	};
	let spec = SceneAudioVoice {
		entity: EntityKey::new("fixture-audio").unwrap(),
		component: ComponentId::new("source").unwrap(),
		clip: AssetId::generate(),
		gain: 0.0,
		looping: true,
		occlusion: false,
		bus: AudioSourceBus::Effects,
		spatial: AudioSourceSpatial::TwoD,
	};
	let root = Path::new(env!("CARGO_MANIFEST_DIR"))
		.join("../..")
		.canonicalize()
		.unwrap();
	let source = root.join("projects/cinder-oath/assets/audio/blade-hit.wav");
	mixer.replace_owner(Some(owner.clone()));
	mixer.set_mix(SceneAudioMix {
		master_percent: 0,
		..SceneAudioMix::default()
	});
	let clip = Arc::new(read_external(&source).unwrap());
	for _ in 0..voices {
		mixer
			.start(&owner, Arc::clone(&clip), &spec, VoiceAcoustics::default())
			.unwrap();
	}
	mixer
}

fn buffers() -> [Option<WaveBlock>; OUTPUT_BLOCKS] {
	std::array::from_fn(|_| Some(WaveBlock::new()))
}

#[test]
fn partial_preparation_unprepares_every_attempt_before_releasing_its_header() {
	let device = FakeDevice::default();
	let state = Rc::clone(&device.0);
	state.fail_prepare.set(Some(3));
	assert!(OutputQueue::prepare(device, buffers()).is_err());
	assert_eq!(
		&*state.operations.borrow(),
		&[
			"pause",
			"prepare",
			"prepare",
			"prepare",
			"unprepare",
			"unprepare",
			"unprepare"
		]
	);
}

#[test]
fn partial_priming_never_restarts_and_returns_queued_blocks_before_teardown() {
	let device = FakeDevice::default();
	let state = Rc::clone(&device.0);
	state.fail_write.set(Some(3));
	let mut queue = OutputQueue::prepare(device, buffers()).unwrap();
	let mut mixer = silent_loop(1);
	let error = queue.pump(&mut mixer, Instant::now()).unwrap_err();
	assert_eq!(error.operation, "write");
	assert_eq!(queue.stats.submitted_blocks, 2);
	assert_eq!(queue.stats.queued_blocks, 0);
	assert!(queue.next_refill.is_none());
	assert!(queue.pump(&mut mixer, Instant::now()).is_err());
	drop(queue);
	assert_eq!(
		&state.operations.borrow()[5..],
		&[
			"write",
			"write",
			"write",
			"reset",
			"unprepare",
			"unprepare",
			"unprepare",
			"unprepare"
		],
	);
}

#[test]
fn unresolved_driver_reset_retains_headers_and_callback_context() {
	let device = FakeDevice::default();
	let state = Rc::clone(&device.0);
	let mut queue = OutputQueue::prepare(device, buffers()).unwrap();
	queue.pump(&mut silent_loop(1), Instant::now()).unwrap();
	state.fail_reset.set(true);
	drop(queue);
	assert!(state.retained_context.get());
	assert_eq!(state.operations.borrow().last(), Some(&"reset"));
	assert!(!state.operations.borrow().contains(&"unprepare"));
}

#[test]
fn writes_prime_before_restart_and_only_completed_slots_become_writable() {
	let device = FakeDevice::default();
	let state = Rc::clone(&device.0);
	let mut queue = OutputQueue::prepare(device, buffers()).unwrap();
	let mut mixer = silent_loop(1);
	let now = Instant::now();
	queue.pump(&mut mixer, now).unwrap();
	assert_eq!(
		&state.operations.borrow()[5..],
		&["write", "write", "write", "write", "restart"]
	);
	assert_eq!(queue.stats.queued_blocks, 4);
	assert_eq!(queue.next_refill, Some(now + REFILL_INTERVAL));
	queue.pump(&mut mixer, now).unwrap();
	assert_eq!(queue.stats.submitted_blocks, 4);
	state.completed.set(0b0011);
	state.submitted.set(2);
	queue.pump(&mut mixer, now).unwrap();
	assert_eq!(queue.stats.completed_blocks, 2);
	assert_eq!(queue.stats.submitted_blocks, 6);
	queue.set_paused(true).unwrap();
	assert!(queue.next_refill.is_none());
	queue.pump(&mut mixer, now).unwrap();
	assert_eq!(queue.stats.submitted_blocks, 6);
	queue.set_paused(false).unwrap();
	queue.pump(&mut mixer, now).unwrap();
	assert_eq!(state.operations.borrow().last(), Some(&"restart"));
	queue.reset().unwrap();
	assert_eq!(queue.stats.queued_blocks, 0);
	assert!(queue.next_refill.is_none());
}

#[test]
fn an_empty_continuous_queue_reports_one_underrun_and_reprimes() {
	let device = FakeDevice::default();
	let state = Rc::clone(&device.0);
	let mut queue = OutputQueue::prepare(device, buffers()).unwrap();
	let mut mixer = silent_loop(1);
	queue.pump(&mut mixer, Instant::now()).unwrap();
	state.submitted.set(0);
	state.completed.set(0b1111);
	queue.pump(&mut mixer, Instant::now()).unwrap();
	assert_eq!(queue.stats.completed_blocks, 4);
	assert_eq!(queue.stats.underruns, 1);
	assert_eq!(
		&state.operations.borrow()[10..],
		&["pause", "write", "write", "write", "write", "restart"]
	);
}

#[test]
fn failed_restart_returns_primed_blocks_and_latches_the_diagnostic() {
	let device = FakeDevice::default();
	let state = Rc::clone(&device.0);
	state.fail_restart.set(true);
	let mut queue = OutputQueue::prepare(device, buffers()).unwrap();
	let mut mixer = silent_loop(1);
	assert_eq!(
		queue
			.pump(&mut mixer, Instant::now())
			.unwrap_err()
			.operation,
		"restart"
	);
	assert_eq!(queue.stats.queued_blocks, 0);
	assert_eq!(
		&state.operations.borrow()[5..],
		&["write", "write", "write", "write", "restart", "reset"]
	);
	assert_eq!(queue.set_paused(true).unwrap_err().operation, "restart");
}

#[test]
fn a_failed_unprepare_retains_only_that_buffer_until_release_succeeds() {
	let device = FakeDevice::default();
	let state = Rc::clone(&device.0);
	state.fail_unprepare.set(Some(3));
	let mut queue = OutputQueue::prepare(device, buffers()).unwrap();
	assert_eq!(queue.release().unwrap_err().operation, "unprepare");
	assert_eq!(queue.prepared, 0b0100);
	assert!(queue.buffers[2].is_some());
	queue.release().unwrap();
	assert_eq!(queue.prepared, 0);
}

#[test]
#[ignore = "requires a Windows sound device and emits only silent PCM"]
fn actual_device_recycles_four_blocks_and_resets_without_underrun() {
	let mut mixer = silent_loop(16);
	let mut output = MixerOutput::open().unwrap();
	output.pump(&mut mixer, Instant::now()).unwrap();
	assert!(output.next_refill().is_some());
	let deadline = Instant::now() + Duration::from_secs(8);
	let mut refills = Vec::new();
	while output.stats().completed_blocks < 128 && Instant::now() < deadline {
		output
			.wait_for_completion(Duration::from_millis(50))
			.unwrap();
		let started = Instant::now();
		output.pump(&mut mixer, started).unwrap();
		refills.push(started.elapsed().as_nanos());
	}
	output.set_paused(true).unwrap();
	assert!(output.next_refill().is_none());
	let stats = output.stats();
	assert!(stats.completed_blocks >= 128, "{stats:?}");
	assert_eq!(stats.queued_blocks, OUTPUT_BLOCKS, "{stats:?}");
	assert_eq!(stats.underruns, 0, "{stats:?}");
	output.reset().unwrap();
	assert_eq!(output.stats().queued_blocks, 0);
	output.close().unwrap();
	refills.sort_unstable();
	println!(
		"Silent 16-voice Windows playback: {stats:?}; refill p95 {} ns",
		refills[refills.len() * 95 / 100]
	);
}
