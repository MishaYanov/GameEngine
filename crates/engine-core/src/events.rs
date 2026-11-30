//! Bounded pull-based change journal. Slow consumers receive a resync marker.
use crate::{scene_catalog::SceneId, world::WorldChange};
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, io};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BackendEventKind {
	DocumentChanged {
		changes: WorldChange,
	},
	SimulationAdvanced {
		tick: u64,
		changes: WorldChange,
		#[serde(default, skip_serializing_if = "std::ops::Not::not")]
		camera_status_changed: bool,
	},
	RuntimeSceneChanged {
		from: SceneId,
		to: SceneId,
	},
	StateChanged,
	ProjectChanged,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackendEvent {
	pub scene_id: Option<SceneId>,
	pub sequence: u64,
	pub revision: u64,
	pub scene_revision: u64,
	pub event: BackendEventKind,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChangePage {
	pub cursor: u64,
	pub resync_required: bool,
	pub events: Vec<BackendEvent>,
}

#[derive(Default)]
pub struct ChangeJournal {
	entries: VecDeque<(BackendEvent, usize)>,
	cursor: u64,
	bytes: usize,
	floor: u64,
}
impl ChangeJournal {
	pub const MAX_ENTRIES: usize = 256;
	pub const MAX_BYTES: usize = 1024 * 1024;
	pub fn cursor(&self) -> u64 {
		self.cursor
	}
	pub fn retained_bytes(&self) -> usize {
		self.bytes
	}
	pub fn publish(
		&mut self,
		revision: u64,
		scene_revision: u64,
		event: BackendEventKind,
	) -> Result<(), String> {
		self.publish_for_scene(revision, scene_revision, event, None)
	}
	pub fn publish_for_scene(
		&mut self,
		revision: u64,
		scene_revision: u64,
		event: BackendEventKind,
		scene_id: Option<SceneId>,
	) -> Result<(), String> {
		let sequence = self
			.cursor
			.checked_add(1)
			.ok_or("Backend event sequence is exhausted")?;
		let event = BackendEvent {
			scene_id,
			sequence,
			revision,
			scene_revision,
			event,
		};
		let mut size = EventSize::default();
		serde_json::to_writer(&mut size, &event).map_err(|e| e.to_string())?;
		let bytes = size.0;
		self.cursor = sequence;
		if bytes > Self::MAX_BYTES {
			self.entries.clear();
			self.bytes = 0;
			self.floor = sequence;
			return Ok(());
		}
		while self.entries.len() >= Self::MAX_ENTRIES
			|| self.bytes.saturating_add(bytes) > Self::MAX_BYTES
		{
			if let Some((old, size)) = self.entries.pop_front() {
				self.bytes -= size;
				self.floor = old.sequence;
			}
		}
		self.bytes += bytes;
		self.entries.push_back((event, bytes));
		Ok(())
	}
	pub fn since(&self, cursor: u64) -> Result<ChangePage, String> {
		if cursor > self.cursor {
			return Err("Change cursor belongs to a newer backend state".into());
		}
		let resync_required = cursor < self.floor;
		Ok(ChangePage {
			cursor: self.cursor,
			resync_required,
			events: if resync_required {
				Vec::new()
			} else {
				let start = self
					.entries
					.partition_point(|(event, _)| event.sequence <= cursor);
				self.entries
					.range(start..)
					.map(|(e, _)| e.clone())
					.collect()
			},
		})
	}
}

#[derive(Default)]
struct EventSize(usize);

impl io::Write for EventSize {
	fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
		self.0 = self
			.0
			.checked_add(bytes.len())
			.ok_or_else(|| io::Error::other("Backend event size overflow"))?;
		Ok(bytes.len())
	}

	fn flush(&mut self) -> io::Result<()> {
		Ok(())
	}
}
