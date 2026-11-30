//! Exact JSON byte accounting without retaining a serialized copy of each log.
use std::io::{self, Write};

use super::CollectedLog;

struct ByteCount(usize);

impl Write for ByteCount {
	fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
		self.0 = self
			.0
			.checked_add(bytes.len())
			.ok_or_else(|| io::Error::other("Collected log size overflow"))?;
		Ok(bytes.len())
	}

	fn flush(&mut self) -> io::Result<()> {
		Ok(())
	}
}

pub(super) fn record_size(record: &CollectedLog) -> serde_json::Result<usize> {
	let mut output = ByteCount(0);
	serde_json::to_writer(&mut output, record)?;
	Ok(output.0)
}

#[cfg(test)]
#[path = "../../tests/unit/tests_collector_retention.rs"]
mod tests;
