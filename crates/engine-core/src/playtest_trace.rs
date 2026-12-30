//! Portable, bounded gameplay input and route evidence for deterministic playtests.

mod recorder;
mod summary;

use crate::{
	EntityKey,
	camera_input::CameraIntent,
	input::{InputButton, Key, PhysicalGamepadSample},
	project::ProjectData,
	scene_catalog::{SceneDescriptor, SceneId},
};
use serde::{
	Deserialize, Deserializer, Serialize, Serializer,
	de::{Error, SeqAccess, Visitor},
};
use std::{fmt, marker::PhantomData, sync::Arc};

pub use recorder::{PlaytestRecordStatus, PlaytestRecorder, PlaytestScope};
pub use summary::{PlaytestCheckpoint, PlaytestComparison, PlaytestRouteSummary, PlaytestScene};

pub const PLAYTEST_TRACE_VERSION: u32 = 1;
pub const MAX_PLAYTEST_BYTES: usize = 1024 * 1024;
pub const MAX_PLAYTEST_RECORDS: usize = 4096;
pub const MAX_PLAYTEST_TICKS: u32 = 100_000;
pub const MAX_PLAYTEST_HELD_BUTTONS: usize = 16;
pub const PLAYTEST_POSITION_CADENCE_TICKS: u32 = 12;
pub const PLAYTEST_CHECKPOINT_BINDING_PREFIX: &str = "playtest_checkpoint_";
const MAX_CHECKPOINT_NAME_BYTES: usize = 64;
const MAX_ACTOR_KEY_BYTES: usize = 256;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlaytestTrace {
	pub schema_version: u32,
	pub identity: PlaytestIdentity,
	pub end: PlaytestEnd,
	#[serde(deserialize_with = "deserialize_records")]
	pub records: Vec<PlaytestRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlaytestIdentity {
	pub entry_scene_id: SceneId,
	pub entry_scene_path: String,
	pub playable_fingerprint: PlaytestFingerprint,
	pub fixed_hz: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PlaytestFingerprint(pub [u8; 32]);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaytestEnd {
	Complete,
	LimitReached,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum PlaytestRecord {
	/// Normalized game x, y and recorded aspect ratio, or a cursor exit.
	Pointer {
		sample: Option<[f32; 3]>,
	},
	Buttons {
		#[serde(deserialize_with = "deserialize_buttons")]
		held: Vec<InputButton>,
	},
	Look {
		yaw_delta: f64,
		pitch_delta: f64,
		log_distance_delta: f64,
	},
	Controller {
		left_x: i16,
		left_y: i16,
		right_x: i16,
		right_y: i16,
		face_buttons: [bool; 4],
	},
	Pause {
		paused: bool,
	},
	/// Number of committed fixed steps in the active scene.
	Tick {
		count: u32,
	},
	/// Boundary after the ordinary game has committed the recorded destination.
	Transition {
		scene_id: SceneId,
		scene_generation: u64,
		tick: u32,
	},
	Position {
		tick: u32,
		actor: EntityKey,
		position: [f32; 3],
	},
	Checkpoint {
		tick: u32,
		name: String,
	},
}

/// An observation produced inside an accepted fixed step. The step is local to the active scene.
#[derive(Debug, Clone, PartialEq)]
pub enum PlaytestObservation {
	Position {
		scene_tick: u64,
		actor: EntityKey,
		position: [f32; 3],
	},
	Checkpoint {
		scene_tick: u64,
		name: String,
	},
}

impl PlaytestObservation {
	pub fn scene_tick(&self) -> u64 {
		match self {
			Self::Position { scene_tick, .. } | Self::Checkpoint { scene_tick, .. } => *scene_tick,
		}
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaytestRecordingStatus {
	Idle,
	Armed,
	Recording,
	LimitReached,
	Ready,
	Interrupted,
}

#[derive(Clone)]
struct TraceCursor {
	scene_id: Arc<SceneId>,
	scene_generation: u64,
	scene_entry_tick: u32,
	tick: u32,
	paused: bool,
	last_position_tick: Option<u32>,
}

impl PlaytestTrace {
	/// Parse and validate an entire replay before a host changes its Play state.
	pub fn from_json(source: &str) -> Result<Self, String> {
		if source.len() > MAX_PLAYTEST_BYTES {
			return Err("Playtest trace exceeds 1 MiB".into());
		}
		let trace: Self = serde_json::from_str(source).map_err(|error| error.to_string())?;
		trace.validate_records()?;
		Ok(trace)
	}

	pub fn to_json(&self) -> Result<String, String> {
		self.validate_records()?;
		let source = serde_json::to_string(self).map_err(|error| error.to_string())?;
		if source.len() > MAX_PLAYTEST_BYTES {
			return Err("Playtest trace exceeds 1 MiB".into());
		}
		Ok(source)
	}

	pub fn validate(&self) -> Result<(), String> {
		self.to_json().map(|_| ())
	}

	pub fn verify_identity(&self, actual: &PlaytestIdentity) -> Result<(), String> {
		if self.identity != *actual {
			return Err(format!(
				"Playtest project, entry scene, or fixed rate changed (recorded {}, current {})",
				self.identity.playable_fingerprint, actual.playable_fingerprint,
			));
		}
		Ok(())
	}

	/// Ensure every recorded scene can be opened by an ordinary full-scene Play transition.
	pub fn validate_project_scenes(&self, project: &ProjectData) -> Result<(), String> {
		if project.fixed_hz != self.identity.fixed_hz
			|| project.scene_path(&self.identity.entry_scene_id)? != self.identity.entry_scene_path
		{
			return Err("Playtest entry scene path or fixed rate has changed".into());
		}
		let check = |scene: &SceneId| {
			project.scene_path(scene)?;
			if project
				.world_regions
				.iter()
				.any(|region| &region.scene == scene)
			{
				return Err(format!(
					"Playtest scene {} is a streamed cell",
					scene.as_str()
				));
			}
			Ok(())
		};
		check(&self.identity.entry_scene_id)?;
		for record in &self.records {
			if let PlaytestRecord::Transition { scene_id, .. } = record {
				check(scene_id)?;
			}
		}
		Ok(())
	}

	fn validate_records(&self) -> Result<TraceCursor, String> {
		if self.schema_version != PLAYTEST_TRACE_VERSION {
			return Err("Unsupported playtest trace version".into());
		}
		if self.records.len() > MAX_PLAYTEST_RECORDS {
			return Err("Playtest trace exceeds 4,096 records".into());
		}
		self.identity.validate()?;
		let mut cursor = TraceCursor::new(&self.identity);
		for (index, record) in self.records.iter().enumerate() {
			cursor
				.accept(record)
				.map_err(|error| format!("Playtest record {}: {error}", index + 1))?;
		}
		Ok(cursor)
	}
}

impl PlaytestIdentity {
	pub fn validate(&self) -> Result<(), String> {
		SceneDescriptor::new(self.entry_scene_id.clone(), self.entry_scene_path.as_str())?;
		if !(1..=1000).contains(&self.fixed_hz) {
			return Err("Playtest fixed rate must be from 1 to 1,000 ticks per second".into());
		}
		Ok(())
	}
}

impl fmt::Display for PlaytestFingerprint {
	fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
		for byte in &self.0 {
			write!(output, "{byte:02x}")?;
		}
		Ok(())
	}
}

impl Serialize for PlaytestFingerprint {
	fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
		serializer.collect_str(self)
	}
}

impl<'de> Deserialize<'de> for PlaytestFingerprint {
	fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
		let encoded = String::deserialize(deserializer)?;
		if encoded.len() != 64
			|| !encoded
				.bytes()
				.all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
		{
			return Err(D::Error::custom(
				"Playtest fingerprint needs 64 lowercase hexadecimal digits",
			));
		}
		let mut fingerprint = [0; 32];
		for (index, byte) in fingerprint.iter_mut().enumerate() {
			*byte = u8::from_str_radix(&encoded[index * 2..index * 2 + 2], 16)
				.map_err(D::Error::custom)?;
		}
		Ok(Self(fingerprint))
	}
}

impl PlaytestRecord {
	pub fn look(&self) -> Option<CameraIntent> {
		match self {
			Self::Look {
				yaw_delta,
				pitch_delta,
				log_distance_delta,
			} => Some(CameraIntent {
				yaw_delta: *yaw_delta,
				pitch_delta: *pitch_delta,
				log_distance_delta: *log_distance_delta,
			}),
			_ => None,
		}
	}

	pub fn controller(&self) -> Option<PhysicalGamepadSample> {
		match self {
			Self::Controller {
				left_x,
				left_y,
				right_x,
				right_y,
				face_buttons,
			} => Some(PhysicalGamepadSample {
				left_x: *left_x,
				left_y: *left_y,
				right_x: *right_x,
				right_y: *right_y,
				face_buttons: *face_buttons,
				..Default::default()
			}),
			_ => None,
		}
	}
}

/// Validate normalized Game content coordinates and their recorded projection aspect.
pub fn validate_pointer(sample: Option<[f32; 3]>) -> Result<(), String> {
	if let Some([x, y, a]) = sample
		&& (!(0.0..=1.).contains(&x)
			|| !(0.0..=1.).contains(&y)
			|| !a.is_finite()
			|| a <= 0.
			|| a > crate::game_camera::MAX_GAME_ASPECT as f32)
	{
		return Err("Invalid playtest pointer sample".into());
	}
	Ok(())
}

impl TraceCursor {
	fn new(identity: &PlaytestIdentity) -> Self {
		Self {
			scene_id: Arc::new(identity.entry_scene_id.clone()),
			scene_generation: 0,
			scene_entry_tick: 0,
			tick: 0,
			paused: false,
			last_position_tick: None,
		}
	}

	fn accept(&mut self, record: &PlaytestRecord) -> Result<(), String> {
		match record {
			PlaytestRecord::Buttons { held } => {
				self.require_running()?;
				validate_buttons(held)?;
			}
			PlaytestRecord::Pointer { sample } => {
				self.require_running()?;
				validate_pointer(*sample)?;
			}
			PlaytestRecord::Look { .. } => {
				self.require_running()?;
				record.look().ok_or("Missing look input")?.validate()?;
			}
			PlaytestRecord::Controller { .. } => self.require_running()?,
			PlaytestRecord::Pause { paused } => {
				if self.paused == *paused {
					return Err("Playtest pause records must change the current pause state".into());
				}
				self.paused = *paused;
			}
			PlaytestRecord::Tick { count } => {
				self.require_running()?;
				self.tick = self
					.tick
					.checked_add(*count)
					.filter(|tick| *count > 0 && *tick <= MAX_PLAYTEST_TICKS)
					.ok_or("Playtest needs a positive tick count within its 100,000-tick limit")?;
			}
			PlaytestRecord::Transition {
				scene_id,
				scene_generation,
				tick,
			} => {
				if *tick != self.tick
					|| *scene_generation != self.scene_generation + 1
					|| (scene_id == self.scene_id.as_ref() && *tick == self.scene_entry_tick)
				{
					return Err("Playtest transition must advance scene generation after its committed tick".into());
				}
				self.scene_id = Arc::new(scene_id.clone());
				self.scene_generation = *scene_generation;
				self.scene_entry_tick = *tick;
				self.last_position_tick = None;
			}
			PlaytestRecord::Position {
				tick,
				actor,
				position,
			} => {
				if *tick != self.tick
					|| !(tick - self.scene_entry_tick)
						.is_multiple_of(PLAYTEST_POSITION_CADENCE_TICKS)
					|| self.last_position_tick.is_some_and(|previous| {
						tick.saturating_sub(previous) < PLAYTEST_POSITION_CADENCE_TICKS
					}) {
					return Err(
						"Playtest position samples must follow the committed tick cadence".into(),
					);
				}
				if !position.iter().all(|coordinate| coordinate.is_finite()) {
					return Err("Playtest position requires finite coordinates".into());
				}
				validate_actor(actor)?;
				self.last_position_tick = Some(*tick);
			}
			PlaytestRecord::Checkpoint { tick, name } => {
				if *tick == 0 || *tick != self.tick {
					return Err(
						"Playtest checkpoint must be observed after its committed tick".into(),
					);
				}
				if !valid_checkpoint_name(name) {
					return Err("Playtest checkpoints need 1–64 ASCII letters, digits, underscores or hyphens".into());
				}
			}
		}
		Ok(())
	}

	fn require_running(&self) -> Result<(), String> {
		if self.paused {
			Err("Paused playtests cannot record gameplay input or fixed steps".into())
		} else {
			Ok(())
		}
	}
}

/// Checkpoint binding suffix shared by recording and validation.
pub fn valid_checkpoint_name(name: &str) -> bool {
	(1..=MAX_CHECKPOINT_NAME_BYTES).contains(&name.len())
		&& name
			.bytes()
			.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

/// A checkpoint is an ordinary scene binding with a validated observation name.
pub fn playtest_checkpoint_name(binding: &str) -> Option<&str> {
	binding
		.strip_prefix(PLAYTEST_CHECKPOINT_BINDING_PREFIX)
		.filter(|name| valid_checkpoint_name(name))
}

fn validate_actor(actor: &EntityKey) -> Result<(), String> {
	actor.validate()?;
	if actor.as_str().len() > MAX_ACTOR_KEY_BYTES || actor.as_str().chars().any(char::is_control) {
		return Err("Playtest actor identity exceeds its length or character limits".into());
	}
	Ok(())
}

fn validate_buttons(held: &[InputButton]) -> Result<(), String> {
	if held.len() > MAX_PLAYTEST_HELD_BUTTONS {
		return Err("Playtests allow up to 16 held gameplay buttons".into());
	}
	for (index, button) in held.iter().enumerate() {
		let allowed = match button {
			InputButton::Key(key) => !matches!(key, Key::Escape | Key::Unidentified(_)),
			InputButton::Mouse(button) => button.input_code().is_some(),
		};
		if !allowed || held[..index].contains(button) {
			return Err("Playtest buttons must be distinct portable gameplay controls".into());
		}
	}
	Ok(())
}

fn deserialize_records<'de, D: Deserializer<'de>>(
	deserializer: D,
) -> Result<Vec<PlaytestRecord>, D::Error> {
	deserialize_bounded::<_, _, MAX_PLAYTEST_RECORDS>(deserializer)
}

fn deserialize_buttons<'de, D: Deserializer<'de>>(
	deserializer: D,
) -> Result<Vec<InputButton>, D::Error> {
	deserialize_bounded::<_, _, MAX_PLAYTEST_HELD_BUTTONS>(deserializer)
}

fn deserialize_bounded<'de, D: Deserializer<'de>, T: Deserialize<'de>, const MAX: usize>(
	deserializer: D,
) -> Result<Vec<T>, D::Error> {
	struct Bounded<T, const MAX: usize>(PhantomData<T>);
	impl<'de, T: Deserialize<'de>, const MAX: usize> Visitor<'de> for Bounded<T, MAX> {
		type Value = Vec<T>;

		fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
			write!(formatter, "a list of at most {MAX} items")
		}

		fn visit_seq<A: SeqAccess<'de>>(self, mut entries: A) -> Result<Self::Value, A::Error> {
			let mut output = Vec::new();
			while output.len() < MAX {
				let Some(item) = entries.next_element()? else {
					return Ok(output);
				};
				output.push(item);
			}
			if entries.next_element::<serde::de::IgnoredAny>()?.is_some() {
				return Err(A::Error::custom(format!(
					"Playtest list cannot exceed {MAX} items"
				)));
			}
			Ok(output)
		}
	}
	deserializer.deserialize_seq(Bounded::<T, MAX>(PhantomData))
}

#[cfg(test)]
mod tests {
	use super::*;

	fn scene(name: impl Into<String>) -> SceneId {
		SceneId::new(name).unwrap()
	}

	fn identity() -> PlaytestIdentity {
		PlaytestIdentity {
			entry_scene_id: scene("entry"),
			entry_scene_path: "scenes/entry.json".into(),
			playable_fingerprint: PlaytestFingerprint([31; 32]),
			fixed_hz: 60,
		}
	}

	fn trace(records: Vec<PlaytestRecord>) -> PlaytestTrace {
		PlaytestTrace {
			schema_version: PLAYTEST_TRACE_VERSION,
			identity: identity(),
			end: PlaytestEnd::Complete,
			records,
		}
	}

	fn position(tick: u32, x: f32) -> PlaytestRecord {
		PlaytestRecord::Position {
			tick,
			actor: EntityKey::new("player").unwrap(),
			position: [x, 0.0, 0.0],
		}
	}

	fn checkpoint(tick: u32, name: &str) -> PlaytestRecord {
		PlaytestRecord::Checkpoint {
			tick,
			name: name.into(),
		}
	}

	#[test]
	fn schema_round_trip_uses_portable_typed_controls_and_fingerprint() {
		let sample = trace(vec![
			PlaytestRecord::Pointer {
				sample: Some([0.75, 0.25, 1.5]),
			},
			PlaytestRecord::Pointer { sample: None },
			PlaytestRecord::Buttons {
				held: vec![Key::W.into(), crate::MouseButton::Left.into()],
			},
			PlaytestRecord::Look {
				yaw_delta: 0.1,
				pitch_delta: -0.2,
				log_distance_delta: 0.0,
			},
			PlaytestRecord::Controller {
				left_x: i16::MAX,
				left_y: 0,
				right_x: 0,
				right_y: -500,
				face_buttons: [false, true, false, false],
			},
			PlaytestRecord::Tick { count: 12 },
			checkpoint(12, "gate_1"),
		]);
		let encoded = sample.to_json().unwrap();
		assert!(encoded.contains(&"1f".repeat(32)));
		assert_eq!(PlaytestTrace::from_json(&encoded).unwrap(), sample);
		let mut mismatched = identity();
		mismatched.playable_fingerprint = PlaytestFingerprint([32; 32]);
		assert!(sample.verify_identity(&mismatched).is_err());
		mismatched = identity();
		mismatched.fixed_hz = 30;
		assert!(sample.verify_identity(&mismatched).is_err());
		assert!(sample.verify_identity(&identity()).is_ok());
		assert_eq!(
			playtest_checkpoint_name("playtest_checkpoint_gate-1"),
			Some("gate-1")
		);
		assert_eq!(
			playtest_checkpoint_name("playtest_checkpoint_../private"),
			None
		);
	}

	#[test]
	fn validation_is_fail_closed_for_order_paths_and_nonplay_input() {
		for records in [
			vec![PlaytestRecord::Tick { count: 0 }],
			vec![PlaytestRecord::Tick {
				count: MAX_PLAYTEST_TICKS + 1,
			}],
			vec![PlaytestRecord::Buttons {
				held: vec![Key::Escape.into()],
			}],
			vec![PlaytestRecord::Buttons {
				held: vec![Key::W.into(), Key::W.into()],
			}],
			vec![PlaytestRecord::Buttons {
				held: vec![crate::MouseButton::Other(6).into()],
			}],
			vec![PlaytestRecord::Look {
				yaw_delta: f64::INFINITY,
				pitch_delta: 0.0,
				log_distance_delta: 0.0,
			}],
			vec![
				PlaytestRecord::Pause { paused: true },
				PlaytestRecord::Tick { count: 1 },
			],
			vec![PlaytestRecord::Pause { paused: false }],
			vec![
				position(0, 0.0),
				PlaytestRecord::Tick { count: 1 },
				position(1, 0.0),
			],
			vec![position(0, f32::NAN)],
			vec![checkpoint(1, "unreached")],
			vec![PlaytestRecord::Transition {
				scene_id: scene("other"),
				scene_generation: 2,
				tick: 0,
			}],
		] {
			assert!(trace(records).validate().is_err());
		}
		let mut bad = trace(vec![]);
		bad.identity.entry_scene_path = "../entry.json".into();
		assert!(bad.validate().is_err());
		let valid = trace(vec![PlaytestRecord::Pause { paused: true }])
			.to_json()
			.unwrap();
		assert!(
			PlaytestTrace::from_json(&valid.replace(
				"\"paused\":true",
				"\"paused\":true,\"keyboard_text\":\"hello\""
			))
			.is_err()
		);
		assert!(PlaytestTrace::from_json(&valid.replace("1f", "1F")).is_err());
		assert!(PlaytestTrace::from_json(&" ".repeat(MAX_PLAYTEST_BYTES + 1)).is_err());
	}

	#[test]
	fn decoder_caps_record_and_button_lists_before_accepting_the_trace() {
		let long_buttons = trace(vec![PlaytestRecord::Buttons {
			held: (0..17).map(|index| Key::ALL[index].into()).collect(),
		}]);
		assert!(PlaytestTrace::from_json(&serde_json::to_string(&long_buttons).unwrap()).is_err());
		let many_records = trace(vec![
			PlaytestRecord::Tick { count: 1 };
			MAX_PLAYTEST_RECORDS + 1
		]);
		assert!(PlaytestTrace::from_json(&serde_json::to_string(&many_records).unwrap()).is_err());
	}

	#[test]
	fn recorder_fences_stale_scope_and_coalesces_without_losing_tick_precision() {
		let mut recorder = PlaytestRecorder::new(identity(), "run").unwrap();
		let initial = PlaytestScope {
			run_id: "run",
			scene_generation: 0,
		};
		let next = PlaytestScope {
			run_id: "run",
			scene_generation: 1,
		};
		let stale = PlaytestScope {
			run_id: "old-run",
			scene_generation: 0,
		};
		let tick = PlaytestRecord::Tick { count: 1 };
		assert_eq!(
			recorder.record(stale, tick.clone()).unwrap(),
			PlaytestRecordStatus::StaleScope
		);
		for _ in 0..13 {
			assert_eq!(
				recorder.record(initial, tick.clone()).unwrap(),
				PlaytestRecordStatus::Accepted
			);
		}
		assert_eq!(recorder.tick(), 13);
		let transition = PlaytestRecord::Transition {
			scene_id: scene("destination"),
			scene_generation: 1,
			tick: 13,
		};
		assert_eq!(
			recorder.record(initial, transition.clone()).unwrap(),
			PlaytestRecordStatus::StaleScope
		);
		assert_eq!(
			recorder.record(next, transition).unwrap(),
			PlaytestRecordStatus::Accepted
		);
		assert_eq!(
			recorder.record(initial, tick).unwrap(),
			PlaytestRecordStatus::StaleScope
		);
		assert_eq!(recorder.scene_generation(), 1);
		assert_eq!(
			recorder
				.record(
					next,
					PlaytestRecord::Tick {
						count: MAX_PLAYTEST_TICKS - 13
					}
				)
				.unwrap(),
			PlaytestRecordStatus::Accepted
		);
		assert_eq!(
			recorder
				.record(next, PlaytestRecord::Tick { count: 1 })
				.unwrap(),
			PlaytestRecordStatus::LimitReached
		);
		let trace = recorder.finish();
		assert_eq!(trace.end, PlaytestEnd::LimitReached);
		assert_eq!(trace.records[0], PlaytestRecord::Tick { count: 13 });
		assert_eq!(trace.summary().unwrap().elapsed_ticks, MAX_PLAYTEST_TICKS);
	}

	#[test]
	fn recorder_marks_record_and_byte_limits_and_keeps_the_valid_prefix() {
		let mut recorder = PlaytestRecorder::new(identity(), "run").unwrap();
		let scope = PlaytestScope {
			run_id: "run",
			scene_generation: 0,
		};
		for index in 0..MAX_PLAYTEST_RECORDS {
			let status = recorder
				.record(
					scope,
					PlaytestRecord::Pause {
						paused: index % 2 == 0,
					},
				)
				.unwrap();
			assert_eq!(status, PlaytestRecordStatus::Accepted);
		}
		assert_eq!(
			recorder
				.record(scope, PlaytestRecord::Pause { paused: true })
				.unwrap(),
			PlaytestRecordStatus::LimitReached
		);
		let prefix = recorder.finish();
		assert_eq!(prefix.records.len(), MAX_PLAYTEST_RECORDS);
		prefix.validate().unwrap();

		let mut recorder = PlaytestRecorder::new(identity(), "run").unwrap();
		let mut accepted = 0;
		for generation in 1..=MAX_PLAYTEST_RECORDS as u64 {
			let scope = PlaytestScope {
				run_id: "run",
				scene_generation: generation,
			};
			let destination = scene(format!("{generation:04}{}", "x".repeat(252)));
			match recorder
				.record(
					scope,
					PlaytestRecord::Transition {
						scene_id: destination,
						scene_generation: generation,
						tick: 0,
					},
				)
				.unwrap()
			{
				PlaytestRecordStatus::Accepted => accepted += 1,
				PlaytestRecordStatus::LimitReached => break,
				PlaytestRecordStatus::StaleScope => panic!("valid scope should not be stale"),
			}
		}
		let prefix = recorder.finish();
		assert!(accepted > 2000 && accepted < MAX_PLAYTEST_RECORDS);
		assert_eq!(prefix.records.len(), accepted);
		assert_eq!(prefix.end, PlaytestEnd::LimitReached);
		assert!(prefix.to_json().unwrap().len() <= MAX_PLAYTEST_BYTES);
	}

	#[test]
	fn summaries_compare_checkpoints_and_count_idle_only_within_the_same_scene() {
		let records = vec![
			position(0, 0.0),
			PlaytestRecord::Tick { count: 12 },
			position(12, 0.0),
			checkpoint(12, "gate-1"),
			PlaytestRecord::Transition {
				scene_id: scene("outdoors"),
				scene_generation: 1,
				tick: 12,
			},
			position(12, 0.0),
			PlaytestRecord::Tick { count: 12 },
			position(24, 10.0),
			checkpoint(24, "gate-2"),
		];
		let sample = trace(records);
		let summary = sample.summary().unwrap();
		assert_eq!(summary.elapsed_ticks, 24);
		assert_eq!(summary.sampled_ticks, 24);
		assert_eq!(summary.idle_ticks, 12);
		assert_eq!(summary.position_samples, 4);
		assert_eq!(summary.checkpoints[1].scene_id, scene("outdoors"));
		let mut revision = sample;
		revision.identity.playable_fingerprint = PlaytestFingerprint([2; 32]);
		revision.records.push(PlaytestRecord::Tick { count: 6 });
		let comparison = summary.compare(revision.summary().unwrap());
		assert!(!comparison.same_identity);
		assert!(comparison.same_checkpoint_order);
		assert!((comparison.elapsed_seconds_delta - 0.1).abs() < f64::EPSILON);
	}
}
