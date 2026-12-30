//! Owner-scoped UI hooks on the project Wasm runtime.
use super::{
	AssetId, AssetKind, Hook, Path, ScriptCommand, ScriptContext, ScriptModule, ScriptState,
	Setting, script_assets,
};
use engine_core::ui_document::{UiValue, WidgetScript};
pub use engine_core::ui_document::{WidgetEvent, WidgetUpdate};
use std::collections::BTreeMap;

#[derive(Clone)]
pub struct WidgetProgram(ScriptModule);

impl WidgetProgram {
	pub fn load(root: &Path, id: &AssetId, packaged: bool) -> Result<Self, String> {
		let catalog = script_assets::catalog(root)?;
		let asset = catalog
			.by_id(id)
			.filter(|asset| asset.kind == AssetKind::RustScript)
			.ok_or("Widget needs a Rust script asset from this project")?;
		let bytes = if packaged {
			script_assets::read_packaged_source(root, asset)?;
			script_assets::read_artifact(root, id)?
		} else {
			super::compile(&asset.path, &script_assets::read_source(root, asset)?)?
		};
		ScriptModule::load(&bytes)
			.map(Self)
			.map_err(|error| format!("{}: {error}", asset.path))
	}

	pub fn instantiate(&self) -> WidgetInstance {
		WidgetInstance {
			program: self.clone(),
			state: ScriptState::default(),
		}
	}
}

pub struct WidgetInstance {
	program: WidgetProgram,
	state: ScriptState,
}

impl WidgetInstance {
	pub fn run(
		&mut self,
		id: &str,
		event: WidgetEvent,
		value: Option<UiValue>,
	) -> Result<WidgetUpdate, String> {
		let hook = match event {
			WidgetEvent::Mount => Hook::WidgetMount,
			WidgetEvent::BindingChanged => Hook::WidgetBindingChanged,
			WidgetEvent::Activate => Hook::WidgetActivate,
			WidgetEvent::Unmount => Hook::WidgetUnmount,
		};
		let settings = match value {
			Some(UiValue::Boolean(value)) => {
				BTreeMap::from([("value".into(), Setting::Boolean(value))])
			}
			Some(UiValue::Number(value)) => {
				BTreeMap::from([("value".into(), Setting::Number(value))])
			}
			Some(UiValue::Integer(value)) => BTreeMap::from([
				("value".into(), Setting::Number(value as f32)),
				("value_text".into(), Setting::Text(value.to_string())),
			]),
			Some(UiValue::Health { current, maximum }) => BTreeMap::from([
				("current_hp".into(), Setting::Number(current)),
				("max_hp".into(), Setting::Number(maximum)),
			]),
			None | Some(UiValue::Empty) => BTreeMap::new(),
		};
		let context = ScriptContext {
			tick: 0,
			step_seconds: 0.0,
			owner: id,
			owner_yaw: 0.0,
			settings: &settings,
			references: &BTreeMap::new(),
		};
		let mut candidate = self.state.clone();
		let mut update = WidgetUpdate::default();
		for command in self.program.0.invoke(&mut candidate, hook, &context)? {
			match command {
				ScriptCommand::SetWidgetOpacity(value) if (0.0..=1.0).contains(&value) => {
					update.opacity = Some(value)
				}
				ScriptCommand::SetWidgetText(value)
					if !value.chars().any(|c| c.is_control() && c != '\n') =>
				{
					update.text = Some(value)
				}
				ScriptCommand::SetWidgetVisible(value) => update.visible = Some(value),
				ScriptCommand::ActivateWidgetAction if event == WidgetEvent::Activate => {
					update.activated = true
				}
				_ => {
					return Err(format!(
						"Widget {id:?} script command is not allowed for {event:?}"
					));
				}
			}
		}
		self.state = candidate;
		Ok(update)
	}
}

impl WidgetScript for WidgetInstance {
	fn run(
		&mut self,
		id: &str,
		event: WidgetEvent,
		value: Option<UiValue>,
	) -> Result<WidgetUpdate, String> {
		WidgetInstance::run(self, id, event, value)
	}
}
