//! Versioned game UI data and logical viewport layout shared by both native hosts.

use crate::asset_catalog::AssetId;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const SUFFIX: &str = ".ui.json";
pub const MAX_BYTES: usize = 256 * 1024;
const MAX_WIDGETS: usize = 256;
const MAX_DEPTH: usize = 16;
const MAX_BOUND: f32 = 16_384.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiKind {
	Panel,
	Label,
	Image,
	ProgressBar,
	Button,
	Crosshair,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiAction {
	Pause,
	Resume,
	Restart,
	Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiField {
	Grounded,
	Speed,
	Health,
	Value,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UiValue {
	/// A valid dynamic slot with no item. Suppress its authored placeholder.
	Empty,
	Boolean(bool),
	Number(f32),
	Integer(i32),
	Health { current: f32, maximum: f32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiSource {
	LocalPlayer,
	Object,
	SceneBinding,
	Gameplay,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetEvent {
	Mount,
	BindingChanged,
	Activate,
	Unmount,
}

#[derive(Default)]
pub struct WidgetUpdate {
	pub opacity: Option<f32>,
	pub text: Option<String>,
	pub visible: Option<bool>,
	pub activated: bool,
}

pub trait WidgetScript: Send + Sync {
	fn run(
		&mut self,
		id: &str,
		event: WidgetEvent,
		value: Option<UiValue>,
	) -> Result<WidgetUpdate, String>;
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiBinding {
	pub source: UiSource,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub target: Option<String>,
	pub field: UiField,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiWidget {
	pub id: String,
	pub label: String,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub parent: Option<String>,
	pub kind: UiKind,
	pub anchor: [f32; 2],
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub anchor_max: Option<[f32; 2]>,
	pub pivot: [f32; 2],
	pub offset: [f32; 2],
	pub size: [f32; 2],
	pub color: [f32; 4],
	#[serde(default = "visible")]
	pub visible: bool,
	#[serde(default, skip_serializing_if = "String::is_empty")]
	pub text: String,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub image: Option<AssetId>,
	#[serde(default)]
	pub value: f32,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub binding: Option<UiBinding>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub action: Option<UiAction>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub script: Option<AssetId>,
}

impl UiWidget {
	fn validate(&self) -> Result<(), String> {
		if !valid_id(&self.id)
			|| self.label.trim().is_empty()
			|| self.label.len() > 80
			|| self.label.chars().any(char::is_control)
			|| self.text.len() > 512
			|| self.text.chars().any(|ch| ch.is_control() && ch != '\n')
		{
			return Err("Invalid widget ID, label or text".into());
		}
		let start = self.anchor;
		let end = self.anchor_max.unwrap_or(start);
		if !start
			.into_iter()
			.chain(end)
			.chain(self.pivot)
			.chain(self.color)
			.all(|v| (0.0..=1.0).contains(&v))
			|| start.into_iter().zip(end).any(|(a, b)| a > b)
			|| !self
				.offset
				.into_iter()
				.all(|v| (-MAX_BOUND..=MAX_BOUND).contains(&v))
			|| !self
				.size
				.into_iter()
				.all(|v| (0.0..=MAX_BOUND).contains(&v))
			|| !(0.0..=1.0).contains(&self.value)
		{
			return Err("Invalid widget layout, color or value".into());
		}
		if self.action.is_some() && self.kind != UiKind::Button {
			return Err("Only buttons accept UI actions".into());
		}
		if self.image.is_some() && !matches!(self.kind, UiKind::Image | UiKind::Crosshair) {
			return Err("Only an Image or Crosshair can use a texture".into());
		}
		if let Some(binding) = &self.binding {
			if (binding.source == UiSource::Gameplay) != (binding.field == UiField::Value) {
				return Err(
					"Gameplay bindings require the value field and a gameplay source".into(),
				);
			}
			match (binding.source, binding.target.as_deref()) {
				(UiSource::Gameplay, Some(key)) if crate::game_progress::valid_value_key(key) => {}
				(UiSource::LocalPlayer, None) => {}
				(UiSource::SceneBinding, Some(id)) if valid_id(id) => {}
				(UiSource::Object, Some(id))
					if id.len() <= 128 && crate::EntityKey::new(id).is_ok() => {}
				_ => return Err("Invalid UI binding target".into()),
			}
		}
		Ok(())
	}
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiDocument {
	pub schema_version: u32,
	pub reference_size: [f32; 2],
	pub widgets: Vec<UiWidget>,
}

impl UiDocument {
	pub fn from_json(source: &[u8]) -> Result<Self, String> {
		if source.len() > MAX_BYTES {
			return Err("UI document exceeds 256 KiB".into());
		}
		let document: Self = serde_json::from_slice(source).map_err(|error| error.to_string())?;
		document.validate()?;
		Ok(document)
	}

	pub fn to_json(&self) -> Result<String, String> {
		self.validate()?;
		let source = serde_json::to_string_pretty(self).map_err(|error| error.to_string())?;
		if source.len() > MAX_BYTES {
			return Err("UI document exceeds 256 KiB".into());
		}
		Ok(source)
	}

	pub fn validate(&self) -> Result<(), String> {
		self.hierarchy().map(|_| ())
	}

	/// Draw each widget before its children. Among siblings, a later entry
	/// in the document paints its entire subtree above earlier siblings.
	pub fn layout(&self, width: f32, height: f32) -> Result<Vec<UiRect>, String> {
		let children = self.hierarchy()?;
		if ![width, height]
			.into_iter()
			.all(|v| (1.0..=MAX_BOUND).contains(&v))
		{
			return Err("UI viewport dimensions are invalid".into());
		}
		let scale = (width / self.reference_size[0]).min(height / self.reference_size[1]);
		let area = [0.0, 0.0, width, height];
		let mut upcoming: Vec<_> = children[&None]
			.iter()
			.rev()
			.map(|i| (*i, area, area))
			.collect();
		let mut result = Vec::with_capacity(self.widgets.len());
		while let Some((index, parent, clip)) = upcoming.pop() {
			let widget = &self.widgets[index];
			if !widget.visible {
				continue;
			}
			let end = widget.anchor_max.unwrap_or(widget.anchor);
			let [pw, ph] = [parent[2], parent[3]];
			let w = (end[0] - widget.anchor[0]) * pw + widget.size[0] * scale;
			let h = (end[1] - widget.anchor[1]) * ph + widget.size[1] * scale;
			let x = parent[0] + widget.anchor[0] * pw + widget.offset[0] * scale
				- widget.pivot[0] * widget.size[0] * scale;
			let y = parent[1] + widget.anchor[1] * ph + widget.offset[1] * scale
				- widget.pivot[1] * widget.size[1] * scale;
			let rect = [x, y, w, h];
			let own_clip = intersect(clip, rect);
			if own_clip[2] <= 0.0 || own_clip[3] <= 0.0 {
				continue;
			}
			result.push(UiRect {
				id: widget.id.clone(),
				rect,
				clip: own_clip,
			});
			if let Some(items) = children.get(&Some(widget.id.as_str())) {
				upcoming.extend(items.iter().rev().map(|i| (*i, rect, own_clip)));
			}
		}
		Ok(result)
	}

	fn hierarchy(&self) -> Result<BTreeMap<Option<&str>, Vec<usize>>, String> {
		if self.schema_version != 1
			|| self.widgets.len() > MAX_WIDGETS
			|| !self
				.reference_size
				.into_iter()
				.all(|v| (1.0..=MAX_BOUND).contains(&v))
		{
			return Err("Invalid UI version, reference size or widget count".into());
		}
		if self
			.widgets
			.iter()
			.filter_map(|widget| widget.image.as_ref())
			.collect::<BTreeSet<_>>()
			.len() > 16
			|| self
				.widgets
				.iter()
				.filter(|widget| widget.script.is_some())
				.count() > 16
		{
			return Err("UI document exceeds 16 images or 16 widget script attachments".into());
		}
		let mut used = BTreeMap::new();
		let mut children = BTreeMap::from([(None, Vec::new())]);
		for (index, widget) in self.widgets.iter().enumerate() {
			widget
				.validate()
				.map_err(|error| format!("Widget {:?}: {error}", widget.id))?;
			if used
				.insert(widget.id.as_str(), widget.parent.as_deref())
				.is_some()
			{
				return Err(format!("Duplicate UI widget ID {:?}", widget.id));
			}
			children
				.entry(widget.parent.as_deref())
				.or_default()
				.push(index);
		}
		for widget in &self.widgets {
			let mut cursor = widget.parent.as_deref();
			for _ in 0..MAX_DEPTH {
				let Some(parent) = cursor else { break };
				cursor = *used
					.get(parent)
					.ok_or_else(|| format!("Missing UI parent {parent:?}"))?;
			}
			if cursor.is_some() {
				return Err(format!(
					"Widget {:?} has cyclic or too deep nesting",
					widget.id
				));
			}
		}
		Ok(children)
	}

	pub fn assets(&self) -> BTreeSet<&AssetId> {
		self.widgets
			.iter()
			.flat_map(|widget| widget.image.iter().chain(widget.script.iter()))
			.collect()
	}
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UiRect {
	pub id: String,
	pub rect: [f32; 4],
	pub clip: [f32; 4],
}

fn intersect(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
	let x = a[0].max(b[0]);
	let y = a[1].max(b[1]);
	[
		x,
		y,
		((a[0] + a[2]).min(b[0] + b[2]) - x).max(0.0),
		((a[1] + a[3]).min(b[1] + b[3]) - y).max(0.0),
	]
}

fn visible() -> bool {
	true
}

fn valid_id(value: &str) -> bool {
	!value.is_empty()
		&& value.len() <= 64
		&& value
			.bytes()
			.all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}

#[cfg(test)]
mod tests {
	use super::*;

	const CROSSHAIR: &[u8] = br#"{
		"schema_version":1,"reference_size":[1920,1080],
		"widgets":[{"id":"crosshair","label":"Crosshair","kind":"crosshair",
		"anchor":[0.5,0.5],"pivot":[0.5,0.5],"size":[20,20],"offset":[0,0],"color":[1,1,1,1]}]
	}"#;

	#[test]
	fn gameplay_binding_requires_a_bounded_key_and_its_own_field() {
		let mut doc = UiDocument::from_json(CROSSHAIR).unwrap();
		doc.widgets[0].binding = Some(UiBinding {
			source: UiSource::Gameplay,
			target: Some("score.total-1".into()),
			field: UiField::Value,
		});
		assert_eq!(
			UiDocument::from_json(doc.to_json().unwrap().as_bytes()).unwrap(),
			doc
		);
		for target in [
			None,
			Some("".into()),
			Some("bad key".into()),
			Some("x".repeat(65)),
		] {
			doc.widgets[0].binding.as_mut().unwrap().target = target;
			assert!(doc.validate().is_err());
		}
		for (source, field) in [
			(UiSource::Object, UiField::Value),
			(UiSource::Gameplay, UiField::Speed),
		] {
			doc.widgets[0].binding = Some(UiBinding {
				source,
				target: Some("score".into()),
				field,
			});
			assert!(doc.validate().is_err());
		}
	}

	#[test]
	fn crosshair_center_is_invariant_across_aspect_ratios() {
		let doc = UiDocument::from_json(CROSSHAIR).unwrap();
		for [width, height] in [[1920., 1080.], [1440., 1080.], [3840., 1080.], [800., 450.]] {
			let [x, y, w, h] = doc.layout(width, height).unwrap()[0].rect;
			assert_eq!(x + w * 0.5, width * 0.5);
			assert_eq!(y + h * 0.5, height * 0.5);
		}
	}
	#[test]
	fn rejects_cycles_duplicates_and_unbounded_layout() {
		let mut doc = UiDocument::from_json(CROSSHAIR).unwrap();
		assert!(doc.layout(f32::NAN, 1080.).is_err());
		doc.widgets[0].parent = Some("crosshair".into());
		assert!(doc.validate().is_err());
		doc.widgets[0].parent = None;
		doc.widgets.push(doc.widgets[0].clone());
		assert!(doc.validate().is_err());
	}
}
