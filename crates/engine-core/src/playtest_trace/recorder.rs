//! Scoped append-only capture with exact encoded byte accounting.

use super::{
	MAX_PLAYTEST_BYTES, MAX_PLAYTEST_RECORDS, MAX_PLAYTEST_TICKS, PLAYTEST_TRACE_VERSION,
	PlaytestEnd, PlaytestIdentity, PlaytestRecord, PlaytestTrace, TraceCursor,
};
use serde::Serialize;
use std::io::{Result as IoResult, Write};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaytestScope<'a> {
	pub run_id: &'a str,
	pub scene_generation: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaytestRecordStatus {
	Accepted,
	StaleScope,
	LimitReached,
}

pub struct PlaytestRecorder {
	run_id: String,
	trace: PlaytestTrace,
	cursor: TraceCursor,
	/// Reserve the longer end marker so an accepted prefix never exceeds its limit.
	reserved_bytes: usize,
}

impl PlaytestRecorder {
	pub fn new(identity: PlaytestIdentity, run_id: impl Into<String>) -> Result<Self, String> {
		identity.validate()?;
		let run_id = run_id.into();
		if run_id.is_empty() || run_id.len() > 256 {
			return Err("Playtest recorder needs a bounded active run identity".into());
		}
		let cursor = TraceCursor::new(&identity);
		let mut trace = PlaytestTrace {
			schema_version: PLAYTEST_TRACE_VERSION,
			identity,
			end: PlaytestEnd::LimitReached,
			records: Vec::new(),
		};
		let reserved_bytes = encoded_len(&trace)?;
		trace.end = PlaytestEnd::Complete;
		Ok(Self {
			run_id,
			trace,
			cursor,
			reserved_bytes,
		})
	}

	pub fn tick(&self) -> u32 {
		self.cursor.tick
	}

	pub fn scene_generation(&self) -> u64 {
		self.cursor.scene_generation
	}

	pub fn is_full(&self) -> bool {
		self.trace.end == PlaytestEnd::LimitReached
	}

	pub(crate) fn reach_limit(&mut self) {
		self.trace.end = PlaytestEnd::LimitReached;
	}

	pub fn record(
		&mut self,
		scope: PlaytestScope<'_>,
		record: PlaytestRecord,
	) -> Result<PlaytestRecordStatus, String> {
		let generation = if matches!(&record, PlaytestRecord::Transition { .. }) {
			self.cursor.scene_generation + 1
		} else {
			self.cursor.scene_generation
		};
		if scope.run_id != self.run_id || scope.scene_generation != generation {
			return Ok(PlaytestRecordStatus::StaleScope);
		}
		if self.is_full() {
			return Ok(PlaytestRecordStatus::LimitReached);
		}
		if matches!(&record, PlaytestRecord::Tick { count } if *count > MAX_PLAYTEST_TICKS - self.cursor.tick)
		{
			return Ok(self.stop_at_limit());
		}
		let mut cursor = self.cursor.clone();
		cursor.accept(&record)?;
		if let (Some(PlaytestRecord::Tick { count: previous }), PlaytestRecord::Tick { count }) =
			(self.trace.records.last_mut(), &record)
		{
			let coalesced = *previous + count;
			let reserved_bytes =
				self.reserved_bytes + (coalesced.ilog10() - previous.ilog10()) as usize;
			if reserved_bytes > MAX_PLAYTEST_BYTES {
				return Ok(self.stop_at_limit());
			}
			*previous = coalesced;
			self.reserved_bytes = reserved_bytes;
			self.cursor = cursor;
			return Ok(PlaytestRecordStatus::Accepted);
		}
		if self.trace.records.len() == MAX_PLAYTEST_RECORDS {
			return Ok(self.stop_at_limit());
		}
		let reserved_bytes = self.reserved_bytes
			+ encoded_len(&record)?
			+ usize::from(!self.trace.records.is_empty());
		if reserved_bytes > MAX_PLAYTEST_BYTES {
			return Ok(self.stop_at_limit());
		}
		self.cursor = cursor;
		self.reserved_bytes = reserved_bytes;
		self.trace.records.push(record);
		Ok(PlaytestRecordStatus::Accepted)
	}

	pub fn finish(self) -> PlaytestTrace {
		self.trace
	}

	fn stop_at_limit(&mut self) -> PlaytestRecordStatus {
		self.reach_limit();
		PlaytestRecordStatus::LimitReached
	}
}

fn encoded_len(value: &impl Serialize) -> Result<usize, String> {
	struct Count(usize);

	impl Write for Count {
		fn write(&mut self, bytes: &[u8]) -> IoResult<usize> {
			self.0 += bytes.len();
			Ok(bytes.len())
		}

		fn flush(&mut self) -> IoResult<()> {
			Ok(())
		}
	}

	let mut count = Count(0);
	serde_json::to_writer(&mut count, value).map_err(|error| error.to_string())?;
	Ok(count.0)
}
