//! Opt-in host spans collected on the native render thread.

use engine_logger::metrics::{FrameFenceReadiness, HostFrameTiming};
use std::{cell::Cell, marker::PhantomData, rc::Rc, sync::OnceLock, time::Instant};

thread_local! {
	static ACTIVE: Cell<Option<FrameSample>> = const { Cell::new(None) };
}

#[derive(Clone, Copy)]
struct FrameSample {
	started: Instant,
	timing: HostFrameTiming,
	previous_frame_fences: Option<FrameFenceReadiness>,
}

/// An outer frame normally starts in the Editor or Player. Direct renderer
/// callers start a capture at draw. Nested scopes keep the existing sample.
#[must_use]
pub struct FrameProfileScope {
	owned: bool,
	_thread: PhantomData<Rc<()>>,
}

#[must_use]
pub struct FramePhaseScope {
	measuring: Option<(Instant, Instant)>,
	phase: Phase,
	_thread: PhantomData<Rc<()>>,
}

#[derive(Clone, Copy)]
pub(crate) enum Phase {
	PlayerUpdate,
	ScenePrepare,
	RendererPrepare,
	FramePrepare,
	FrameFenceWait,
	MeshFenceWait,
	ResourceFenceWait,
	DeviceIdleWait,
	AcquireImage,
	RecordCommands,
	QueueSubmit,
}

/// The same switch enables presentation capture and its phase detail.
pub fn frame_profile_enabled() -> bool {
	static ENABLED: OnceLock<bool> = OnceLock::new();
	*ENABLED.get_or_init(|| std::env::var("ENGINE_FRAME_PACING").as_deref() == Ok("1"))
}

/// Start timing a native redraw callback up to the successful present. The
/// Editor may supply accumulated update work from separate event-loop callbacks.
pub fn profile_frame(prior_editor_update_us: Option<u64>) -> FrameProfileScope {
	let owned = frame_profile_enabled()
		&& ACTIVE.with(|active| {
			if active.get().is_some() {
				return false;
			}
			active.set(Some(FrameSample {
				started: Instant::now(),
				timing: HostFrameTiming {
					prior_editor_update_us,
					..HostFrameTiming::default()
				},
				previous_frame_fences: None,
			}));
			true
		});
	FrameProfileScope {
		owned,
		_thread: PhantomData,
	}
}

pub fn profile_player_update() -> FramePhaseScope {
	phase(Phase::PlayerUpdate)
}

pub fn profile_scene_preparation() -> FramePhaseScope {
	phase(Phase::ScenePrepare)
}

pub(crate) fn phase(phase: Phase) -> FramePhaseScope {
	let measuring = if frame_profile_enabled() {
		ACTIVE.with(|active| active.get().map(|frame| (frame.started, Instant::now())))
	} else {
		None
	};
	FramePhaseScope {
		measuring,
		phase,
		_thread: PhantomData,
	}
}

pub(crate) fn record_previous_frame_fences(sample: impl FnOnce() -> FrameFenceReadiness) {
	if frame_profile_enabled() {
		ACTIVE.with(|active| {
			if let Some(mut frame) = active.get()
				&& frame.previous_frame_fences.is_none()
			{
				frame.previous_frame_fences = Some(sample());
				active.set(Some(frame));
			}
		});
	}
}

pub(crate) fn snapshot(
	completed: Instant,
) -> Option<(HostFrameTiming, Option<FrameFenceReadiness>)> {
	ACTIVE.with(|active| {
		let mut frame = active.get()?;
		frame.timing.frame_to_present_us = micros(completed, frame.started);
		Some((frame.timing, frame.previous_frame_fences))
	})
}

impl Drop for FrameProfileScope {
	fn drop(&mut self) {
		if self.owned {
			ACTIVE.with(|active| active.set(None));
		}
	}
}

impl Drop for FramePhaseScope {
	fn drop(&mut self) {
		let Some((frame_started, phase_started)) = self.measuring else {
			return;
		};
		ACTIVE.with(|active| {
			let Some(mut frame) = active
				.get()
				.filter(|sample| sample.started == frame_started)
			else {
				return;
			};
			let recorded = self.phase.record(&mut frame.timing);
			*recorded = Some(
				recorded
					.unwrap_or(0)
					.saturating_add(micros(Instant::now(), phase_started)),
			);
			active.set(Some(frame));
		});
	}
}

impl Phase {
	fn record(self, timing: &mut HostFrameTiming) -> &mut Option<u64> {
		match self {
			Self::PlayerUpdate => &mut timing.player_update_us,
			Self::ScenePrepare => &mut timing.scene_prepare_us,
			Self::RendererPrepare => &mut timing.renderer_prepare_us,
			Self::FramePrepare => &mut timing.frame_prepare_us,
			Self::FrameFenceWait => &mut timing.frame_fence_wait_us,
			Self::MeshFenceWait => &mut timing.mesh_fence_wait_us,
			Self::ResourceFenceWait => &mut timing.resource_fence_wait_us,
			Self::DeviceIdleWait => &mut timing.device_idle_wait_us,
			Self::AcquireImage => &mut timing.acquire_image_us,
			Self::RecordCommands => &mut timing.record_commands_us,
			Self::QueueSubmit => &mut timing.queue_submit_us,
		}
	}
}

fn micros(end: Instant, start: Instant) -> u64 {
	u64::try_from(end.saturating_duration_since(start).as_micros()).unwrap_or(u64::MAX)
}
