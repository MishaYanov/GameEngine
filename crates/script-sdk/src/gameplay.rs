//! One game-wide hook per fixed step. Only committed state follows a scene change.
use super::{BTreeMap, PacketWriter};

pub const GAMEPLAY_VERSION: i32 = 2;

#[derive(Clone, Debug, PartialEq)]
pub struct GameplayEvent<'a> {
	pub name: &'a str,
	pub position: [f32; 3],
	pub value: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AimHit<'a> {
	pub entity: &'a str,
	pub position: [f32; 3],
	pub normal: [f32; 3],
	pub distance: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Aim<'a> {
	pub origin: [f32; 3],
	pub direction: [f32; 3],
	pub hit: Option<AimHit<'a>>,
}

/// Implement on a stateless type. Use Game::set for rollback-safe run data.
pub trait Gameplay {
	/// Called before the new scene is installed. Only scene property changes are allowed.
	fn enter(_game: &mut Game<'_>) -> Result<(), String> {
		Ok(())
	}
	fn update(game: &mut Game<'_>) -> Result<(), String>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct CharacterMotion<'a> {
	pub grounded: bool,
	pub crouched: bool,
	pub applied_delta: [f32; 3],
	pub support: Option<&'a str>,
	pub blocked_by: Option<&'a str>,
	pub stand_blocked_by: Option<&'a str>,
}
/// Per-instance parameters in the order of the engine material contract.
#[repr(u8)]
#[derive(Clone, Copy, Debug)]
pub enum MaterialParameter {
	Saturation,
	TextureContribution,
	NormalStrength,
	EmissionIntensity,
	Dissolve,
	Transparency,
	Displacement,
	Reflection,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
	Flag(bool),
	Number(f32),
	Text(String),
	Position([f32; 3]),
	Items(Vec<i32>),
}

pub struct Game<'a> {
	scene: &'a str,
	step: f32,
	state: BTreeMap<String, i32>,
	variables: BTreeMap<String, Value>,
	runtime: BTreeMap<String, i32>,
	events: Vec<GameplayEvent<'a>>,
	vectors: BTreeMap<&'a str, [f32; 2]>,
	characters: BTreeMap<&'a str, CharacterMotion<'a>>,
	pointer: Option<[f32; 2]>,
	delta: [f32; 2],
	aim: Option<Aim<'a>>,
	actions: BTreeMap<&'a str, (bool, bool)>,
	edges: Vec<(&'a str, &'a str, bool)>,
	objects: BTreeMap<&'a str, ([f32; 3], Option<[f32; 4]>)>,
	commands: PacketWriter,
	count: u32,
}

impl<'a> Game<'a> {
	pub fn scene(&self) -> &'a str {
		self.scene
	}
	pub fn step_seconds(&self) -> f32 {
		self.step
	}
	/// Previous accepted movement of a declared controller.
	pub fn character(&self, id: &str) -> Option<&CharacterMotion<'a>> {
		self.characters.get(id)
	}
	/// Normalized coordinates within the game content, top left is [0, 0].
	pub fn pointer(&self) -> Option<[f32; 2]> {
		self.pointer
	}
	/// Clockwise sector starting at twelve o'clock. Axis coordinates point right and down.
	/// The caller supplies a stick or a pointer relative to the menu center.
	pub fn radial_sector(axis: [f32; 2], count: u8, dead_zone: f32) -> Option<u8> {
		let [x, y] = axis;
		if count < 2 || !x.is_finite() || !y.is_finite() || !dead_zone.is_finite()
			|| dead_zone < 0. || x.hypot(y) <= dead_zone {
			return None;
		}
		let sector = x.atan2(-y) / std::f32::consts::TAU * f32::from(count);
		Some(((sector + 0.5).floor() as i32).rem_euclid(i32::from(count)) as u8)
	}
	pub fn pointer_delta(&self) -> [f32; 2] {
		self.delta
	}
	pub fn axis(&self, action: &str) -> [f32; 2] {
		self.vectors.get(action).copied().unwrap_or_default()
	}
	/// Ray from the active camera's near plane, when targeting is configured.
	pub fn aim(&self) -> Option<&Aim<'a>> {
		self.aim.as_ref()
	}
	/// Ordered spatial cues committed by the preceding fixed step.
	pub fn events(&self) -> &[GameplayEvent<'a>] {
		&self.events
	}
	pub fn emit(&mut self, name: &str, position: [f32; 3], value: i32) {
		if self.command(10, name) {
			self.commands.vector(position);
			self.commands.integer(value as u32);
		}
	}
	/// Run-local integers are discarded on restart and checkpoint restore.
	pub fn runtime(&self, key: &str) -> i32 {
		self.runtime.get(key).copied().unwrap_or_default()
	}
	pub fn variable(&self, id: &str) -> Option<&Value> {
		self.variables.get(id)
	}
	/// Persistence and type are declared in the project settings. Text is bounded to 256 bytes and items to 64 integers.
	pub fn set_variable(&mut self, id: &str, value: Value) {
		if !self.command(21, id) {
			return;
		}
		let w = &mut self.commands;
		match &value {
			Value::Flag(v) => {
				w.byte(0);
				w.byte((*v).into());
			}
			Value::Number(v) => {
				w.byte(1);
				w.float(*v);
			}
			Value::Text(v) => {
				w.byte(2);
				w.text(v);
			}
			Value::Position(v) => {
				w.byte(3);
				w.vector(*v);
			}
			Value::Items(v) => {
				w.byte(4);
				w.integer(v.len() as u32);
				for x in v {
					w.integer(*x as u32);
				}
			}
		}
		self.variables.insert(id.into(), value);
	}
	pub fn set_runtime(&mut self, key: &str, value: i32) {
		if self.command(11, key) {
			self.runtime.insert(key.to_owned(), value);
			self.commands.integer(value as u32);
		}
	}
	pub fn pressed(&self, id: &str) -> bool {
		self.actions.get(id).is_some_and(|a| a.0)
	}
	pub fn held(&self, id: &str) -> bool {
		self.actions.get(id).is_some_and(|a| a.1)
	}
	pub fn entered(&self, sensor: &str, actor: &str) -> bool {
		self.edges.contains(&(sensor, actor, true))
	}
	pub fn exited(&self, sensor: &str, actor: &str) -> bool {
		self.edges.contains(&(sensor, actor, false))
	}
	pub fn local_position(&self, key: &str) -> Option<[f32; 3]> {
		Some(self.objects.get(key)?.0)
	}
	pub fn color(&self, key: &str) -> Option<[f32; 4]> {
		self.objects.get(key)?.1
	}
	pub fn get(&self, key: &str) -> i32 {
		self.state.get(key).copied().unwrap_or_default()
	}
	/// Writes are visible within this invocation. Failed actions discard the entire step.
	pub fn set(&mut self, key: &str, value: i32) {
		if !self.command(0, key) {
			return;
		}
		self.state.insert(key.to_owned(), value);
		self.commands.integer(value as u32);
	}
	pub fn tint(&mut self, key: &str, rgba: [f32; 4]) {
		if self.command(1, key) {
			for v in rgba {
				self.commands.float(v);
			}
		}
	}
	pub fn visible(&mut self, key: &str, value: bool) {
		if self.command(2, key) {
			self.commands.byte(value.into());
		}
	}
	pub fn position(&mut self, key: &str, local_position: [f32; 3]) {
		if self.command(3, key) {
			self.commands.vector(local_position);
		}
	}
	pub fn light(&mut self, key: &str, enabled: bool, intensity: f32, rgb: [f32; 3]) {
		if self.command(4, key) {
			self.commands.byte(enabled.into());
			self.commands.float(intensity);
			self.commands.vector(rgb);
		}
	}
	/// Place the configured character at an authored destination marker before the first frame.
	pub fn travel_to(&mut self, scene: &str, entrance: &str) {
		if self.command(22, scene) {
			self.commands.text(entrance);
		}
	}
	pub fn travel(&mut self, scene: &str) {
		self.command(5, scene);
	}
	pub fn hud(&mut self, objective: &str, detail: &str, score: i32, completed: bool) {
		if self.command(6, objective) {
			self.commands.text(detail);
			self.commands.integer(score as u32);
			self.commands.byte(completed.into());
		}
	}
	/// Restore the last committed save, including its scene and named entrance.
	/// Issue as the only command on a step after saving or loading a checkpoint.
	pub fn retry_checkpoint(&mut self) {
		self.command(26, "");
	}
	/// Request a Player checkpoint after this step commits. Requires a configured save slot.
	pub fn save(&mut self) {
		self.command(7, "");
	}
	pub fn animate(&mut self, key: &str, parameter: &str, value: bool) {
		if self.command(8, key) {
			self.commands.text(parameter);
			self.commands.byte(value.into());
		}
	}
	pub fn collision(&mut self, key: &str, enabled: bool) {
		if self.command(9, key) {
			self.commands.byte(enabled.into());
		}
	}
	/// Request next-step movement of a character without local control.
	pub fn drive_character(&mut self, key: &str, movement_xz: [f32; 2], jump_held: bool) {
		if self.command(12, key) {
			for axis in movement_xz {
				self.commands.float(axis);
			}
			self.commands.byte(jump_held.into());
		}
	}
	/// Select a declared camera or restore the authored default.
	pub fn select_camera(&mut self, key: Option<&str>) {
		self.command(13, key.unwrap_or_default());
	}
	/// Smoothly follow a camera or the default view over 1–3600 fixed ticks.
	pub fn blend_camera(&mut self, key: Option<&str>, duration_ticks: u32) {
		if self.command(25, key.unwrap_or_default()) {
			self.commands.integer(duration_ticks);
		}
	}
	/// Follow the final view pose for this step.
	pub fn attach_to_view(&mut self, key: &str) {
		self.command(14, key);
	}
	pub fn play_animation(&mut self, key: &str, clip_index: u32, looping: bool) {
		if self.command(15, key) {
			self.commands.integer(clip_index);
			self.commands.byte(looping.into());
		}
	}
	pub fn material(
		&mut self,
		key: &str,
		parameter: MaterialParameter,
		value: f32,
		duration_ticks: u32,
	) {
		if self.command(16, key) {
			self.commands.byte(parameter as u8);
			self.commands.float(value);
			self.commands.integer(duration_ticks);
		}
	}
	pub fn yaw(&mut self, key: &str, radians: f32) {
		if self.command(17, key) {
			self.commands.float(radians);
		}
	}
	pub fn impulse(&mut self, key: &str, impulse: [f32; 3]) {
		if self.command(18, key) {
			self.commands.vector(impulse);
		}
	}
	/// Temporarily replace the gameplay HUD with a declared UI document.
	pub fn push_screen(&mut self, name: &str) {
		self.push_overlay(name, false, 1.);
	}
	/// While captured, world controls are neutral and gameplay still receives input.
	/// A scale from 0.05 through 1 changes simulation speed in the live hosts.
	pub fn push_overlay(&mut self, name: &str, capture: bool, scale: f32) {
		if self.command(19, name) {
			self.commands.byte(capture.into());
			self.commands.float(scale);
		}
	}
	/// The highest priority overlay owns controls and time scale. Ties prefer the newest.
	pub fn push_priority_overlay(&mut self, name: &str, priority: u8, capture: bool, scale: f32) {
		if self.command(23, name) {
			self.commands.byte(priority);
			self.commands.byte(capture.into());
			self.commands.float(scale);
		}
	}
	/// Release the highest priority instance of this screen, even under another overlay.
	pub fn release_overlay(&mut self, name: &str) {
		self.command(24, name);
	}
	/// Return to the previous gameplay screen, or to the default HUD.
	pub fn pop_screen(&mut self) {
		self.command(20, "");
	}
	fn command(&mut self, tag: u8, key: &str) -> bool {
		self.count = self.count.saturating_add(1);
		if self.count > super::MAX_GAME_COMMANDS {
			return false;
		}
		self.commands.byte(tag);
		self.commands.text(key);
		true
	}
}

#[macro_export]
macro_rules! export_gameplay {
	($rules:ty) => {
		#[unsafe(no_mangle)]
		pub extern "C" fn game_engine_gameplay_version() -> i32 {
			$crate::GAMEPLAY_VERSION
		}
		#[unsafe(no_mangle)]
		pub extern "C" fn game_engine_gameplay_call() -> i32 {
			$crate::dispatch_gameplay::<$rules>()
		}
	};
}

#[cfg(target_arch = "wasm32")]
pub fn dispatch_gameplay<G: Gameplay>() -> i32 {
	super::exchange(run::<G>, super::MAX_GAME_PACKET_BYTES)
}

#[cfg(target_arch = "wasm32")]
fn run<G: Gameplay>(input: &[u8]) -> Result<PacketWriter, String> {
	let mut reader = super::PacketReader(input);
	let entry = reader.boolean()?;
	let mut game = Game {
		scene: reader.text(256)?,
		step: reader.float()?,
		state: BTreeMap::new(),
		variables: BTreeMap::new(),
		runtime: BTreeMap::new(),
		events: Vec::new(),
		vectors: BTreeMap::new(),
		characters: BTreeMap::new(),
		pointer: None,
		delta: [0.; 2],
		aim: None,
		actions: BTreeMap::new(),
		edges: Vec::new(),
		objects: BTreeMap::new(),
		commands: PacketWriter::default(),
		count: 0,
	};
	for _ in 0..reader.integer()? {
		game.state
			.insert(reader.text(64)?.to_owned(), reader.integer()? as i32);
	}
	for _ in 0..reader.integer()? {
		game.actions
			.insert(reader.text(128)?, (reader.boolean()?, reader.boolean()?));
	}
	for _ in 0..reader.integer()? {
		game.edges
			.push((reader.text(256)?, reader.text(256)?, reader.boolean()?));
	}
	for _ in 0..reader.integer()? {
		let key = reader.text(256)?;
		let position = reader.vector()?;
		let color = if reader.boolean()? {
			Some([
				reader.float()?,
				reader.float()?,
				reader.float()?,
				reader.float()?,
			])
		} else {
			None
		};
		game.objects.insert(key, (position, color));
	}
	for _ in 0..reader.integer()? {
		let id = reader.text(64)?;
		let v = match reader.byte()? {
			0 => Value::Flag(reader.boolean()?),
			1 => Value::Number(reader.float()?),
			2 => Value::Text(reader.text(256)?.to_owned()),
			3 => Value::Position(reader.vector()?),
			4 => {
				let n = reader.integer()?;
				if n > 64 {
					return Err("Too many items".into());
				}
				Value::Items(
					(0..n)
						.map(|_| reader.integer().map(|x| x as i32))
						.collect::<Result<_, _>>()?,
				)
			}
			_ => return Err("Unexpected gameplay variable".into()),
		};
		game.variables.insert(id.to_owned(), v);
	}
	for _ in 0..reader.integer()? {
		game.runtime
			.insert(reader.text(64)?.to_owned(), reader.integer()? as i32);
	}
	for _ in 0..reader.integer()? {
		game.events.push(GameplayEvent {
			name: reader.text(64)?,
			position: reader.vector()?,
			value: reader.integer()? as i32,
		});
	}
	for _ in 0..reader.integer()? {
		game.vectors
			.insert(reader.text(64)?, [reader.float()?, reader.float()?]);
	}
	for _ in 0..reader.integer()? {
		let key = reader.text(256)?;

		let motion = CharacterMotion {
			grounded: reader.boolean()?,
			crouched: reader.boolean()?,
			applied_delta: reader.vector()?,
			support: Some(reader.text(256)?).filter(|s| !s.is_empty()),
			blocked_by: Some(reader.text(256)?).filter(|s| !s.is_empty()),
			stand_blocked_by: Some(reader.text(256)?).filter(|s| !s.is_empty()),
		};
		game.characters.insert(key, motion);
	}
	if reader.boolean()? {
		game.pointer = Some([reader.float()?, reader.float()?]);
		game.delta = [reader.float()?, reader.float()?];
	}
	if reader.boolean()? {
		game.aim = Some(Aim {
			origin: reader.vector()?,
			direction: reader.vector()?,
			hit: if reader.boolean()? {
				Some(AimHit {
					entity: reader.text(256)?,
					position: reader.vector()?,
					normal: reader.vector()?,
					distance: reader.float()?,
				})
			} else {
				None
			},
		});
	}
	if !reader.0.is_empty() {
		return Err("Trailing gameplay input".into());
	}
	if entry {
		G::enter(&mut game)?;
	} else {
		G::update(&mut game)?;
	}
	if game.count > super::MAX_GAME_COMMANDS {
		return Err("Too many gameplay commands".into());
	}
	let mut output = PacketWriter::default();
	output.byte(0);
	output.integer(game.count);
	output.0.extend(game.commands.0);
	Ok(output)
}
