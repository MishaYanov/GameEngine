//! One game-wide hook per fixed step. Only committed state follows a scene change.
use super::{BTreeMap, PacketWriter};

pub const GAMEPLAY_VERSION: i32 = 1;

/// Implement on a stateless type. Use Game::set for rollback-safe run data.
pub trait Gameplay {
	/// Called before the new scene is installed. Only scene property changes are allowed.
	fn enter(_game: &mut Game<'_>) -> Result<(), String> {
		Ok(())
	}
	fn update(game: &mut Game<'_>) -> Result<(), String>;
}

pub struct Game<'a> {
	scene: &'a str,
	step: f32,
	state: BTreeMap<String, i32>,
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
