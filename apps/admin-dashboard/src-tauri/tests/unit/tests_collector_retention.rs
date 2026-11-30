use super::*;
use crate::{
	collector::{CAPACITY, Collector, LogFilter, RETAINED_BYTES},
	tests::record,
};
use std::path::PathBuf;

struct Fixture(PathBuf);

impl Fixture {
	fn new() -> Self {
		Self(crate::tests::test_directory("collector-retention"))
	}
	fn collector(&self) -> Collector {
		Collector::new(self.0.join("logs"), &self.0.join("data"))
	}
}

impl Drop for Fixture {
	fn drop(&mut self) {
		let _ = std::fs::remove_dir_all(&self.0);
	}
}

fn assert_accounting(collector: &Collector) {
	assert_eq!(collector.entries.len(), collector.entry_bytes.len());
	let actual: Vec<_> = collector
		.entries
		.iter()
		.map(|entry| serde_json::to_vec(entry).unwrap().len())
		.collect();
	assert_eq!(
		collector.entry_bytes.iter().copied().collect::<Vec<_>>(),
		actual
	);
	assert_eq!(collector.retained_bytes, actual.iter().sum::<usize>());
}

#[test]
fn counted_log_size_matches_escaped_unicode_and_nested_context() {
	let mut entry = record("game-123-1", 1);
	entry.message = "é\n\"\\\u{0}🦀".into();
	entry
		.attributes
		.insert("quoted\"key".into(), "value\n界".into());
	entry.correlation.operation_id = Some("operation\t1".into());
	let record = CollectedLog { cursor: 123, entry };
	assert_eq!(
		record_size(&record).unwrap(),
		serde_json::to_vec(&record).unwrap().len()
	);
}

#[test]
fn cached_lengths_follow_count_eviction_and_checkpoint_restore() {
	let fixture = Fixture::new();
	let mut collector = fixture.collector();
	for sequence in 1..=CAPACITY as u64 + 5 {
		assert!(collector.ingest(record("game-123-1", sequence)));
	}
	assert_eq!(collector.entries.front().unwrap().cursor, 6);
	assert_accounting(&collector);
	collector.persist();
	assert!(collector.health.checkpoint_error.is_none());
	let mut restored = fixture.collector();
	assert_accounting(&restored);
	assert!(!restored.ingest(record("game-123-1", CAPACITY as u64 + 5)));
	assert!(restored.ingest(record("game-123-1", CAPACITY as u64 + 6)));
	assert_eq!(restored.entries.front().unwrap().cursor, 7);
	assert_accounting(&restored);
	assert!(restored.page(0, 1, &LogFilter::default()).history_gap);
}

#[test]
fn cached_lengths_preserve_byte_limit_eviction_and_oversized_rejection() {
	let fixture = Fixture::new();
	let mut collector = fixture.collector();
	for sequence in 1..=24 {
		let mut entry = record("game-123-1", sequence);
		entry.message = "é\n\\".repeat(128 * 1024);
		assert!(collector.ingest(entry));
	}
	assert!(collector.entries.front().unwrap().cursor > 1);
	assert!(collector.retained_bytes <= RETAINED_BYTES);
	assert_accounting(&collector);
	let bytes = collector.retained_bytes;
	let lengths = collector.entry_bytes.clone();
	let mut oversized = record("game-123-1", 25);
	oversized.message = "x".repeat(RETAINED_BYTES);
	assert!(!collector.ingest(oversized));
	assert_eq!(collector.retained_bytes, bytes);
	assert_eq!(collector.entry_bytes, lengths);
	assert_eq!(collector.health.oversized_lines, 1);
	assert!(collector.ingest(record("game-123-1", 26)));
	assert_accounting(&collector);
}
