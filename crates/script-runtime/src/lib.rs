//! Run Rust-authored WebAssembly with bounded hook execution and explicit state.

use std::{collections::BTreeMap, sync::Arc};

pub use engine_script_sdk::ObjectTransform;
use engine_script_sdk::{
	ABI_VERSION, EXCLUDE_PARTICLES_IN_BOX_COMMAND, MAX_COMMANDS, MAX_PACKET_BYTES, MAX_STATE_BYTES,
	PacketReader, PacketWriter, SET_LOCAL_POSITION_COMMAND, SET_SATURATION_COMMAND,
};
use wasmi::{
	Caller, Config, Engine, Extern, Instance, Linker, Module, Store, StoreLimits,
	StoreLimitsBuilder,
};

pub const SDK_SOURCE: &str = include_str!("../../script-sdk/src/lib.rs");
pub const GAMEPLAY_SDK_SOURCE: &str = include_str!("../../script-sdk/src/gameplay.rs");
/// The complete script SDK staged by both the object and gameplay compilers.
pub const SDK_FILES: &[(&str, &str)] = &[
	("sdk.rs", SDK_SOURCE),
	("gameplay.rs", GAMEPLAY_SDK_SOURCE),
	(
		"behavior.rs",
		include_str!("../../script-sdk/src/behavior.rs"),
	),
];
pub use engine_script_sdk::{
	MAX_GAME_COMMANDS, PacketReader as GameReader, PacketWriter as GameWriter,
};
const MAX_MODULE_BYTES: usize = 8 * 1024 * 1024;
const MAX_MEMORY_BYTES: usize = 4 * 1024 * 1024;
const MAX_FUEL: u64 = 1_000_000;

pub enum Hook<'a> {
	Start,
	FixedUpdate,
	Action {
		id: &'a str,
		pressed: bool,
	},
	Hit {
		position: [f32; 3],
		normal: [f32; 3],
		target: &'a str,
	},
	Destroy,
	WidgetMount,
	WidgetBindingChanged,
	WidgetActivate,
	WidgetUnmount,
}

#[derive(Clone, Debug)]
pub enum Setting {
	Boolean(bool),
	Number(f32),
	Text(String),
}

pub struct ScriptContext<'a> {
	pub tick: u64,
	pub step_seconds: f32,
	pub owner: &'a str,
	pub owner_yaw: f32,
	pub settings: &'a BTreeMap<String, Setting>,
	pub references: &'a BTreeMap<String, ObjectTransform>,
}

#[derive(Debug, PartialEq)]
pub enum ScriptCommand {
	SetLocalYaw(f32),
	SetSaturation {
		value: f32,
		duration_ticks: u32,
	},
	SetAnimatorBool {
		parameter: String,
		value: bool,
	},
	EmitParticleBurst {
		effect: String,
		position: [f32; 3],
	},
	DestroyOwner,
	SetLocalPosition([f32; 3]),
	SetWidgetOpacity(f32),
	SetWidgetText(String),
	SetWidgetVisible(bool),
	ActivateWidgetAction,
	ExcludeParticlesInBox {
		center: [f32; 3],
		half_extents: [f32; 3],
	},
}

#[derive(Clone, Default)]
pub struct ScriptState(Vec<u8>);

#[derive(Clone)]
pub struct ScriptModule(Arc<Program>);

struct Program {
	version: i32,
	packet_limit: usize,
	fuel: u64,
	engine: Engine,
	module: Module,
	linker: Linker<Exchange>,
}

impl ScriptModule {
	pub fn load(wasm: &[u8]) -> Result<Self, String> {
		Program::load(
			wasm,
			"game_engine_script_version",
			"game_engine_script_call",
			ABI_VERSION,
		)
		.map(Self)
	}

	pub fn invoke(
		&self,
		state: &mut ScriptState,
		hook: Hook<'_>,
		context: &ScriptContext<'_>,
	) -> Result<Vec<ScriptCommand>, String> {
		let output = self
			.0
			.call(request(state, hook, context)?, "game_engine_script_call")?;
		response(state, &output)
	}
}

#[derive(Clone)]
pub struct GameplayModule(Arc<Program>);

impl GameplayModule {
	const CALL: &'static str = "game_engine_gameplay_call";
	pub fn load(wasm: &[u8]) -> Result<Self, String> {
		Program::load(
			wasm,
			"game_engine_gameplay_version",
			Self::CALL,
			engine_script_sdk::GAMEPLAY_VERSION,
		)
		.map(Self)
	}

	pub fn version(&self) -> i32 {
		self.0.version
	}

	/// Report Wasm fuel consumed and the configured ceiling to an authoring host.
	pub fn invoke_metered(&self, input: GameWriter) -> Result<(Vec<u8>, u64, u64), String> {
		self.0.call_metered(input.0, Self::CALL)
	}
	pub fn invoke(&self, input: GameWriter) -> Result<Vec<u8>, String> {
		self.0.call(input.0, Self::CALL)
	}
}

impl Program {
	fn load(
		wasm: &[u8],
		version_export: &str,
		call_export: &str,
		expected: i32,
	) -> Result<Arc<Self>, String> {
		if wasm.len() > MAX_MODULE_BYTES {
			return Err("Script module exceeds 8 MiB".into());
		}
		let mut settings = Config::default();
		settings.consume_fuel(true);
		let engine = Engine::new(&settings);
		let module = Module::new(&engine, wasm).map_err(message)?;
		let mut linker = Linker::new(&engine);
		linker
			.func_wrap("game_engine", "read_input", read_input)
			.map_err(message)?;
		linker
			.func_wrap("game_engine", "write_output", write_output)
			.map_err(message)?;
		let gameplay = call_export == GameplayModule::CALL;
		let mut program = Program {
			version: expected,
			packet_limit: if gameplay {
				engine_script_sdk::MAX_GAME_PACKET_BYTES
			} else {
				MAX_PACKET_BYTES
			},
			// Scene-wide hooks deserialize up to 1024 object records into an ordered map.
			fuel: if gameplay { 48 * MAX_FUEL } else { MAX_FUEL },
			engine,
			module,
			linker,
		};
		let (mut store, instance) = program.instantiate(Vec::new())?;
		let version = instance
			.get_typed_func::<(), i32>(&store, version_export)
			.map_err(message)?;
		instance
			.get_typed_func::<(), i32>(&store, call_export)
			.map_err(message)?;
		program.version = version.call(&mut store, ()).map_err(message)?;
		if program.version != expected && !(gameplay && program.version == 1) {
			return Err("Script was built for a different engine scripting API".into());
		}
		Ok(Arc::new(program))
	}

	fn call(&self, input: Vec<u8>, call_export: &str) -> Result<Vec<u8>, String> {
		self.call_metered(input, call_export)
			.map(|(output, _, _)| output)
	}
	fn call_metered(
		&self,
		input: Vec<u8>,
		call_export: &str,
	) -> Result<(Vec<u8>, u64, u64), String> {
		if input.len() > self.packet_limit {
			return Err("Script input exceeds its byte budget".into());
		}
		let (mut store, instance) = self.instantiate(input)?;
		let run = instance
			.get_typed_func::<(), i32>(&store, call_export)
			.map_err(message)?;
		if run.call(&mut store, ()).map_err(message)? != 0 {
			return Err("Script hook returned an invalid response".into());
		}
		let used = self.fuel.saturating_sub(store.get_fuel().map_err(message)?);
		let output = store
			.data_mut()
			.output
			.take()
			.ok_or("Script hook did not return a response")?;
		Ok((output, used, self.fuel))
	}
}

impl Program {
	fn instantiate(&self, input: Vec<u8>) -> Result<(Store<Exchange>, Instance), String> {
		let limits = StoreLimitsBuilder::new()
			.memory_size(MAX_MEMORY_BYTES)
			.table_elements(4096)
			.instances(1)
			.memories(1)
			.tables(1)
			.trap_on_grow_failure(true)
			.build();
		let mut store = Store::new(
			&self.engine,
			Exchange {
				packet_limit: self.packet_limit,
				input,
				output: None,
				limits,
			},
		);
		store.limiter(|exchange| &mut exchange.limits);
		store.set_fuel(self.fuel).map_err(message)?;
		let instance = self
			.linker
			.instantiate_and_start(&mut store, &self.module)
			.map_err(message)?;
		Ok((store, instance))
	}
}

struct Exchange {
	packet_limit: usize,
	input: Vec<u8>,
	output: Option<Vec<u8>>,
	limits: StoreLimits,
}

fn read_input(mut caller: Caller<'_, Exchange>, destination: i32, capacity: i32) -> i32 {
	let size = caller.data().input.len();
	if destination == 0 && capacity == 0 {
		return size as i32;
	}
	let Some(Extern::Memory(memory)) = caller.get_export("memory") else {
		return -1;
	};
	let Ok(capacity) = usize::try_from(capacity) else {
		return -1;
	};
	if size > capacity {
		return -1;
	}
	let input = std::mem::take(&mut caller.data_mut().input);
	let result = memory.write(&mut caller, destination as u32 as usize, &input);
	caller.data_mut().input = input;
	if result.is_ok() { size as i32 } else { -1 }
}

fn write_output(mut caller: Caller<'_, Exchange>, source: i32, length: i32) -> i32 {
	let Some(Extern::Memory(memory)) = caller.get_export("memory") else {
		return -1;
	};
	let Ok(length) = usize::try_from(length) else {
		return -1;
	};
	if length > caller.data().packet_limit || caller.data().output.is_some() {
		return -1;
	}
	let start = source as u32 as usize;
	let Some(end) = start.checked_add(length) else {
		return -1;
	};
	let Some(output) = memory.data(&caller).get(start..end) else {
		return -1;
	};
	caller.data_mut().output = Some(output.to_vec());
	0
}

fn request(
	state: &ScriptState,
	hook: Hook<'_>,
	context: &ScriptContext<'_>,
) -> Result<Vec<u8>, String> {
	if context.settings.len() > 32 || context.references.len() > 32 {
		return Err("Script context exceeds its settings or reference budget".into());
	}
	let mut data = PacketWriter::default();
	data.byte(match &hook {
		Hook::Start => 0,
		Hook::FixedUpdate => 1,
		Hook::Action { .. } => 2,
		Hook::Hit { .. } => 3,
		Hook::Destroy => 4,
		Hook::WidgetMount => 5,
		Hook::WidgetBindingChanged => 6,
		Hook::WidgetActivate => 7,
		Hook::WidgetUnmount => 8,
	});
	data.long(context.tick);
	data.float(context.step_seconds);
	data.text(context.owner);
	data.float(context.owner_yaw);
	data.integer(context.settings.len() as u32);
	for (key, setting) in context.settings {
		data.text(key);
		match setting {
			Setting::Boolean(value) => {
				data.byte(0);
				data.byte(u8::from(*value));
			}
			Setting::Number(value) => {
				data.byte(1);
				data.float(*value);
			}
			Setting::Text(value) => {
				data.byte(2);
				data.text(value);
			}
		}
	}
	data.integer(context.references.len() as u32);
	for (key, transform) in context.references {
		data.text(key);
		data.vector(transform.position);
		data.vector(transform.rotation);
		data.vector(transform.scale);
	}
	data.bytes(&state.0);
	match hook {
		Hook::Action { id, pressed } => {
			data.text(id);
			data.byte(u8::from(pressed));
		}
		Hook::Hit {
			position,
			normal,
			target,
		} => {
			data.vector(position);
			data.vector(normal);
			data.text(target);
		}
		_ => {}
	}
	if data.0.len() > MAX_PACKET_BYTES {
		return Err("Script hook input exceeds its byte budget".into());
	}
	Ok(data.0)
}

fn response(state: &mut ScriptState, output: &[u8]) -> Result<Vec<ScriptCommand>, String> {
	let mut output = PacketReader(output);
	if output.byte()? != 0 {
		return Err(output.text(4096)?.to_owned());
	}
	let candidate = output.bytes(MAX_STATE_BYTES)?;
	let count = output.integer()?;
	if count > MAX_COMMANDS {
		return Err("Script command count exceeds its limit".into());
	}
	let mut commands = Vec::with_capacity(count as usize);
	for _ in 0..count {
		commands.push(match output.byte()? {
			0 => ScriptCommand::SetLocalYaw(output.float()?),
			1 => ScriptCommand::SetAnimatorBool {
				parameter: output.text(64)?.to_owned(),
				value: output.boolean()?,
			},
			2 => ScriptCommand::EmitParticleBurst {
				effect: output.text(64)?.to_owned(),
				position: output.vector()?,
			},
			3 => ScriptCommand::DestroyOwner,
			SET_LOCAL_POSITION_COMMAND => ScriptCommand::SetLocalPosition(output.vector()?),
			EXCLUDE_PARTICLES_IN_BOX_COMMAND => ScriptCommand::ExcludeParticlesInBox {
				center: output.vector()?,
				half_extents: output.vector()?,
			},
			6 => ScriptCommand::SetWidgetOpacity(output.float()?),
			7 => ScriptCommand::SetWidgetText(output.text(512)?.to_owned()),
			8 => ScriptCommand::SetWidgetVisible(output.boolean()?),
			9 => ScriptCommand::ActivateWidgetAction,
			SET_SATURATION_COMMAND => ScriptCommand::SetSaturation {
				value: output.float()?,
				duration_ticks: output.integer()?,
			},
			_ => return Err("Unknown script command".into()),
		});
	}
	if !output.0.is_empty() {
		return Err("Script response contains trailing bytes".into());
	}
	state.0.clear();
	state.0.extend_from_slice(candidate);
	Ok(commands)
}

fn message(error: impl std::fmt::Display) -> String {
	format!("WebAssembly script: {error}")
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn saturation_packets_preserve_ticks_and_reject_invalid_payloads_atomically() {
		let mut state = ScriptState(vec![7]);
		for value in [f32::NAN, 0.25] {
			let mut packet = PacketWriter::default();
			packet.byte(0);
			packet.bytes(&[42]);
			packet.integer(1);
			packet.byte(SET_SATURATION_COMMAND);
			packet.float(value);
			assert!(response(&mut state, &packet.0).is_err());
			assert_eq!(state.0, [7]);
			packet.integer(1_000_000);
			if value.is_nan() {
				assert!(response(&mut state, &packet.0).is_err());
				assert_eq!(state.0, [7]);
			} else {
				assert_eq!(
					response(&mut state, &packet.0).unwrap(),
					[ScriptCommand::SetSaturation {
						value,
						duration_ticks: 1_000_000
					}]
				);
				assert_eq!(state.0, [42]);
			}
		}
	}

	#[test]
	fn local_position_command_decodes_all_three_axes() {
		let mut packet = PacketWriter::default();
		packet.byte(0);
		packet.bytes(&[42]);
		packet.integer(1);
		packet.byte(SET_LOCAL_POSITION_COMMAND);
		packet.vector([-2.5, 18.0, 0.75]);

		let mut state = ScriptState::default();
		assert_eq!(
			response(&mut state, &packet.0).unwrap(),
			[ScriptCommand::SetLocalPosition([-2.5, 18.0, 0.75])]
		);
		assert_eq!(state.0, [42]);
	}

	#[test]
	fn nonfinite_local_position_leaves_previous_script_state_unchanged() {
		let mut packet = PacketWriter::default();
		packet.byte(0);
		packet.bytes(&[42]);
		packet.integer(1);
		packet.byte(SET_LOCAL_POSITION_COMMAND);
		packet.vector([4.0, f32::INFINITY, -5.0]);

		let mut state = ScriptState(vec![7]);
		assert_eq!(
			response(&mut state, &packet.0).unwrap_err(),
			"Script requires a finite number"
		);
		assert_eq!(state.0, [7]);
	}
}
