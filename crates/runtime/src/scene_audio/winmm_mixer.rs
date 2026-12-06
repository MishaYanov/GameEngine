//! WinMM ownership of the reusable software mixer's stereo output blocks.

use std::{
	os::windows::io::AsRawHandle,
	ptr,
	sync::atomic::{AtomicU8, Ordering},
	time::{Duration, Instant},
};

use windows_sys_audio::Win32::{
	Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
	Media::{
		Audio::{
			CALLBACK_FUNCTION, HWAVEOUT, WAVE_MAPPER, WAVEHDR, waveOutClose, waveOutOpen,
			waveOutPause, waveOutPrepareHeader, waveOutReset, waveOutRestart,
			waveOutUnprepareHeader, waveOutWrite,
		},
		MM_WOM_DONE,
	},
	System::Threading::{SetEvent, WaitForSingleObject},
};

use super::{
	super::mixer::{BLOCK_FRAMES, BLOCK_SAMPLES, SceneMixer},
	CompletionEvent, FORMAT, HEADER_SIZE, WinmmError, check,
};
use engine_core::audio_clip::AUDIO_CLIP_SAMPLE_RATE_HZ;

const OUTPUT_BLOCKS: usize = 4;
const REFILL_INTERVAL: Duration =
	Duration::from_micros(BLOCK_FRAMES as u64 * 500_000 / AUDIO_CLIP_SAMPLE_RATE_HZ as u64);
const RESET_TIMEOUT: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct MixerOutputStats {
	pub queued_blocks: usize,
	pub submitted_blocks: u64,
	pub completed_blocks: u64,
	pub underruns: u64,
	pub clipped_samples: u64,
	pub peak_refill_ns: u64,
}

/// One output device and four preallocated stereo PCM blocks. Use the next
/// deadline from the host event loop or wait on driver completion in a worker.
pub(crate) struct MixerOutput(OutputQueue<WaveDevice>);

impl MixerOutput {
	pub(crate) fn open() -> Result<Self, WinmmError> {
		let buffers = std::array::from_fn(|_| Some(WaveBlock::new()));
		let addresses = buffers.each_ref().map(|buffer| {
			buffer
				.as_ref()
				.expect("allocated audio block")
				.header()
				.addr()
		});
		let device = WaveDevice::open(addresses)?;
		Ok(Self(OutputQueue::prepare(device, buffers)?))
	}

	/// Fill only returned buffers. The driver callback only marks completions.
	pub(crate) fn pump(&mut self, mixer: &mut SceneMixer, now: Instant) -> Result<(), WinmmError> {
		self.0.pump(mixer, now)
	}

	pub(crate) fn set_paused(&mut self, paused: bool) -> Result<(), WinmmError> {
		self.0.set_paused(paused)
	}

	/// Return queued blocks before the caller changes authored scene ownership.
	pub(crate) fn reset(&mut self) -> Result<(), WinmmError> {
		self.0.reset()
	}

	pub(crate) fn next_refill(&self) -> Option<Instant> {
		self.0.next_refill
	}

	pub(crate) fn stats(&self) -> MixerOutputStats {
		self.0.stats
	}

	/// Return and unprepare all slots before retiring the native device.
	pub(crate) fn close(mut self) -> Result<(), WinmmError> {
		self.0.release()?;
		self.0.device.close()
	}

	/// Drive the device fixture without an event-loop deadline.
	#[cfg(test)]
	fn wait_for_completion(&self, timeout: Duration) -> Result<bool, WinmmError> {
		if self.0.paused || self.0.stats.queued_blocks == 0 {
			return Ok(false);
		}
		self.0.ensure_healthy()?;
		self.0.device.wait(timeout.min(RESET_TIMEOUT))
	}
}

/// Only a successful submission transfers PCM ownership to the driver.
/// Completion is reported as one bit per block after its final PCM access.
trait OutputDevice {
	unsafe fn prepare(&mut self, header: *mut WAVEHDR) -> Result<(), WinmmError>;
	unsafe fn unprepare(&mut self, header: *mut WAVEHDR) -> Result<(), WinmmError>;
	unsafe fn write(&mut self, header: *mut WAVEHDR) -> Result<(), WinmmError>;
	fn pause(&mut self) -> Result<(), WinmmError>;
	fn restart(&mut self) -> Result<(), WinmmError>;
	fn reset(&mut self) -> Result<(), WinmmError>;
	fn take_completed(&self) -> u8;
	fn wait(&self, timeout: Duration) -> Result<bool, WinmmError>;
	fn retain_callback_context(&mut self);
}

struct OutputQueue<D: OutputDevice> {
	device: D,
	buffers: [Option<WaveBlock>; OUTPUT_BLOCKS],
	prepared: u8,
	queued: u8,
	paused: bool,
	running: bool,
	continuous: bool,
	failed: Option<WinmmError>,
	next_refill: Option<Instant>,
	stats: MixerOutputStats,
}

impl<D: OutputDevice> OutputQueue<D> {
	fn prepare(device: D, buffers: [Option<WaveBlock>; OUTPUT_BLOCKS]) -> Result<Self, WinmmError> {
		let mut queue = Self {
			device,
			buffers,
			prepared: 0,
			queued: 0,
			paused: false,
			running: false,
			continuous: false,
			failed: None,
			next_refill: None,
			stats: MixerOutputStats::default(),
		};
		queue.device.pause()?;
		for (index, buffer) in queue.buffers.iter().enumerate() {
			let header = buffer.as_ref().expect("allocated audio block").header();
			// Unprepare is safe for an unprepared block, including a failed prepare.
			queue.prepared |= 1 << index;
			// SAFETY: Each header and its four-byte frames live in owned, stable
			// memory from before prepare until successful unprepare.
			unsafe { queue.device.prepare(header) }?;
		}
		Ok(queue)
	}

	fn pump(&mut self, mixer: &mut SceneMixer, now: Instant) -> Result<(), WinmmError> {
		self.ensure_healthy()?;
		self.collect_completed(true);
		if self.paused {
			return Ok(());
		}
		if self.queued == 0 && self.running {
			if self.continuous && mixer.has_pending_audio() {
				self.stats.underruns = self.stats.underruns.saturating_add(1);
			}
			if let Err(error) = self.device.pause() {
				return Err(self.fail(error));
			}
			self.running = false;
		}
		let started = Instant::now();
		for (index, buffer) in self.buffers.iter_mut().enumerate() {
			if !mixer.has_pending_audio() {
				break;
			}
			let bit = 1 << index;
			if self.queued & bit != 0 {
				continue;
			}
			let block = buffer.as_mut().expect("prepared audio block");
			// SAFETY: This slot has never been submitted or a completion
			// returned its full payload to the calling thread.
			let report = mixer.render(unsafe { block.samples() });
			self.queued |= bit;
			// SAFETY: The header is prepared, its PCM is fully written, and
			// both addresses outlive the entire write through completion.
			if let Err(error) = unsafe { self.device.write(block.header()) } {
				// WinMM takes ownership only on a successful write.
				self.queued &= !bit;
				return Err(self.fail(error));
			}
			self.stats.clipped_samples = self
				.stats
				.clipped_samples
				.saturating_add(report.clipped_samples as u64);
			self.stats.submitted_blocks = self.stats.submitted_blocks.saturating_add(1);
		}
		if self.queued != 0 && !self.running {
			// Start only after priming. No partially filled set is heard
			// if either writing or starting the queue fails.
			if let Err(error) = self.device.restart() {
				return Err(self.fail(error));
			}
			self.running = true;
		}
		self.continuous = mixer.has_pending_audio();
		self.stats.queued_blocks = self.queued.count_ones() as usize;
		if self.queued != 0 {
			let refill_ns = started.elapsed().as_nanos().min(u64::MAX as u128) as u64;
			self.stats.peak_refill_ns = self.stats.peak_refill_ns.max(refill_ns);
		}
		self.next_refill = (self.queued != 0).then_some(now + REFILL_INTERVAL);
		Ok(())
	}

	fn set_paused(&mut self, paused: bool) -> Result<(), WinmmError> {
		self.ensure_healthy()?;
		if self.paused != paused {
			if paused && self.running {
				if let Err(error) = self.device.pause() {
					return Err(self.fail(error));
				}
				self.running = false;
			}
			self.paused = paused;
			// The next pump either primes a fresh queue or resumes retained audio.
			self.next_refill = None;
		}
		Ok(())
	}

	fn reset(&mut self) -> Result<(), WinmmError> {
		self.ensure_healthy()?;
		if let Err(error) = self.return_buffers().and_then(|()| self.device.pause()) {
			return Err(self.fail(error));
		}
		self.running = false;
		self.continuous = false;
		self.next_refill = None;
		Ok(())
	}

	fn collect_completed(&mut self, played: bool) {
		let completed = self.device.take_completed() & self.queued;
		self.queued &= !completed;
		self.stats.queued_blocks = self.queued.count_ones() as usize;
		if played {
			self.stats.completed_blocks = self
				.stats
				.completed_blocks
				.saturating_add(u64::from(completed.count_ones()));
		}
	}

	fn return_buffers(&mut self) -> Result<(), WinmmError> {
		self.collect_completed(false);
		if self.queued == 0 {
			return Ok(());
		}
		self.device.reset()?;
		let deadline = Instant::now() + RESET_TIMEOUT;
		loop {
			// Wait for each matching callback before reusing any address
			// that could still have an outstanding reset notification.
			self.collect_completed(false);
			if self.queued == 0 {
				return Ok(());
			}
			let remaining = deadline.saturating_duration_since(Instant::now());
			if remaining.is_zero() {
				return Err(WinmmError {
					operation: "wait for returned waveOut blocks",
					status: WAIT_TIMEOUT,
				});
			}
			// The event may wake this thread just before the corresponding
			// completion bit is published. Recheck each short wait until reset's
			// deadline so the callback can make publication its final access.
			self.device.wait(remaining.min(REFILL_INTERVAL))?;
		}
	}

	fn ensure_healthy(&self) -> Result<(), WinmmError> {
		if let Some(error) = &self.failed {
			return Err(WinmmError {
				operation: error.operation,
				status: error.status,
			});
		}
		Ok(())
	}

	fn fail(&mut self, error: WinmmError) -> WinmmError {
		self.next_refill = None;
		self.failed = Some(WinmmError {
			operation: error.operation,
			status: error.status,
		});
		let _ = self.return_buffers();
		error
	}

	fn release(&mut self) -> Result<(), WinmmError> {
		let mut failure = self.return_buffers().err();
		for (index, slot) in self.buffers.iter().enumerate() {
			let bit = 1 << index;
			if self.prepared & bit == 0 || self.queued & bit != 0 {
				continue;
			}
			let buffer = slot.as_ref().expect("prepared buffer remains allocated");
			// SAFETY: Unprepare runs only after the driver has returned the
			// payload. A failed release must keep both allocations alive.
			match unsafe { self.device.unprepare(buffer.header()) } {
				Ok(()) => self.prepared &= !bit,
				Err(error) => {
					failure.get_or_insert(error);
				}
			}
		}
		failure.map_or(Ok(()), Err)
	}
}

impl<D: OutputDevice> Drop for OutputQueue<D> {
	fn drop(&mut self) {
		let _ = self.release();
		if self.queued != 0 {
			self.device.retain_callback_context();
		}
		for (index, slot) in self.buffers.iter_mut().enumerate() {
			if self.prepared & (1 << index) != 0 {
				// An uncertain driver release takes priority over freeing memory.
				std::mem::forget(slot.take().expect("unreleased audio buffer"));
			}
		}
	}
}

struct WaveBlock {
	pcm: *mut [i16; BLOCK_SAMPLES],
	header: *mut WAVEHDR,
}

impl WaveBlock {
	fn new() -> Self {
		// Own the allocations through raw pointers while native code can alias them.
		let pcm = Box::into_raw(Box::new([0; BLOCK_SAMPLES]));
		let header = Box::into_raw(Box::new(WAVEHDR {
			lpData: pcm.cast(),
			dwBufferLength: (BLOCK_SAMPLES * size_of::<i16>()) as u32,
			..WAVEHDR::default()
		}));
		Self { pcm, header }
	}

	fn header(&self) -> *mut WAVEHDR {
		self.header
	}

	/// The caller must have exclusive ownership of the complete PCM payload.
	unsafe fn samples(&mut self) -> &mut [i16; BLOCK_SAMPLES] {
		// SAFETY: The caller owns the payload from creation or completion
		// through the next submission. The allocation stays fixed after preparation.
		unsafe { &mut *self.pcm }
	}
}

impl Drop for WaveBlock {
	fn drop(&mut self) {
		// SAFETY: These are the original Box allocations. The queue retains the
		// entire block if WinMM may still hold either address.
		unsafe {
			drop(Box::from_raw(self.header));
			drop(Box::from_raw(self.pcm));
		}
	}
}

struct WaveDevice {
	handle: HWAVEOUT,
	context: *mut CallbackContext,
	retain_context: bool,
}

impl WaveDevice {
	fn open(headers: [usize; OUTPUT_BLOCKS]) -> Result<Self, WinmmError> {
		let context = Box::into_raw(Box::new(CallbackContext {
			headers,
			completed: AtomicU8::new(0),
			event: CompletionEvent::new()?,
		}));
		let mut handle = ptr::null_mut();
		let mut format = FORMAT;
		format.nChannels = 2;
		format.nSamplesPerSec = AUDIO_CLIP_SAMPLE_RATE_HZ;
		format.nBlockAlign = (2 * size_of::<i16>()) as u16;
		format.nAvgBytesPerSec = AUDIO_CLIP_SAMPLE_RATE_HZ * u32::from(format.nBlockAlign);
		// SAFETY: The argument addresses are valid during open. The boxed
		// instance and its event stay live until a successful waveOutClose.
		let result = check("waveOutOpen mixer", unsafe {
			waveOutOpen(
				&mut handle,
				WAVE_MAPPER,
				&format,
				on_wave_message as *const () as usize,
				context.expose_provenance(),
				CALLBACK_FUNCTION,
			)
		});
		if let Err(error) = result {
			// SAFETY: A failed open establishes no device callback ownership.
			unsafe { drop(Box::from_raw(context)) };
			return Err(error);
		}
		Ok(Self {
			handle,
			context,
			retain_context: false,
		})
	}

	fn context(&self) -> &CallbackContext {
		// SAFETY: The device owns this allocation. Context contents are shared
		// with the callback through immutable fields and atomics.
		unsafe { &*self.context }
	}

	fn close(&mut self) -> Result<(), WinmmError> {
		if !self.handle.is_null() {
			// SAFETY: The context and any uncertain buffers remain allocated
			// until close returns. The caller disables this handle on success.
			check("waveOutClose mixer", unsafe { waveOutClose(self.handle) })?;
			self.handle = ptr::null_mut();
		}
		Ok(())
	}
}

impl OutputDevice for WaveDevice {
	unsafe fn prepare(&mut self, header: *mut WAVEHDR) -> Result<(), WinmmError> {
		// SAFETY: The caller supplies a live pinned header with a live PCM pointer.
		check("waveOutPrepareHeader mixer", unsafe {
			waveOutPrepareHeader(self.handle, header, HEADER_SIZE)
		})
	}

	unsafe fn unprepare(&mut self, header: *mut WAVEHDR) -> Result<(), WinmmError> {
		// SAFETY: The caller has received the associated completion or has never queued it.
		check("waveOutUnprepareHeader mixer", unsafe {
			waveOutUnprepareHeader(self.handle, header, HEADER_SIZE)
		})
	}

	unsafe fn write(&mut self, header: *mut WAVEHDR) -> Result<(), WinmmError> {
		// SAFETY: The prepare, ownership and lifetime checks belong to OutputQueue.
		check("waveOutWrite mixer", unsafe {
			waveOutWrite(self.handle, header, HEADER_SIZE)
		})
	}

	fn pause(&mut self) -> Result<(), WinmmError> {
		// SAFETY: The device exclusively owns the live output handle.
		check("waveOutPause mixer", unsafe { waveOutPause(self.handle) })
	}

	fn restart(&mut self) -> Result<(), WinmmError> {
		// SAFETY: The device exclusively owns the live output handle.
		check("waveOutRestart mixer", unsafe {
			waveOutRestart(self.handle)
		})
	}

	fn reset(&mut self) -> Result<(), WinmmError> {
		// SAFETY: The device and queued PCM live for the entire reset call.
		check("waveOutReset mixer", unsafe { waveOutReset(self.handle) })
	}

	fn take_completed(&self) -> u8 {
		self.context().completed.swap(0, Ordering::AcqRel)
	}

	fn wait(&self, timeout: Duration) -> Result<bool, WinmmError> {
		let context = self.context();
		if context.completed.load(Ordering::Acquire) != 0 {
			return Ok(true);
		}
		let millis = timeout
			.as_nanos()
			.div_ceil(1_000_000)
			.min(u128::from(u32::MAX - 1)) as u32;
		// SAFETY: The context owns the event and cannot close it during this call.
		match unsafe { WaitForSingleObject(context.event.0.as_raw_handle(), millis) } {
			WAIT_OBJECT_0 => Ok(true),
			WAIT_TIMEOUT => Ok(context.completed.load(Ordering::Acquire) != 0),
			_ => Err(CompletionEvent::last_error("WaitForSingleObject mixer")),
		}
	}

	fn retain_callback_context(&mut self) {
		self.retain_context = true;
	}
}

impl Drop for WaveDevice {
	fn drop(&mut self) {
		// A failed close or an unconfirmed completion can leave callbacks active.
		if self.close().is_ok() && !self.retain_context {
			// SAFETY: The queue received every buffer's final publication and the
			// handle is closed. Other WinMM messages never dereference the context.
			unsafe { drop(Box::from_raw(self.context)) };
		}
	}
}

struct CallbackContext {
	headers: [usize; OUTPUT_BLOCKS],
	completed: AtomicU8,
	event: CompletionEvent,
}

unsafe extern "system" fn on_wave_message(
	_handle: HWAVEOUT,
	message: u32,
	instance: usize,
	header: usize,
	_reserved: usize,
) {
	if message != MM_WOM_DONE || instance == 0 {
		return;
	}
	// SAFETY: The callback instance points to the stable context supplied at
	// waveOutOpen. Only this context's immutably published addresses and atomic
	// completion bits are read here. It outlives every callback.
	let context = unsafe { &*ptr::with_exposed_provenance::<CallbackContext>(instance) };
	if let Some(index) = context
		.headers
		.iter()
		.position(|&address| address == header)
	{
		// SAFETY: The callback context retains a live event. SetEvent is an
		// approved WinMM callback operation and does not touch the mixer's state.
		unsafe { SetEvent(context.event.0.as_raw_handle()) };
		// Publish only after the last event access. The owner can free the
		// context once every submitted block has published and close succeeds.
		context.completed.fetch_or(1 << index, Ordering::Release);
	}
}

#[cfg(test)]
#[path = "winmm_mixer_tests.rs"]
mod tests;
