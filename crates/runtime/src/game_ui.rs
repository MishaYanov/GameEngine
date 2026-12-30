//! Screen-space presentation and input for authored game UI.

use std::{
	collections::HashMap,
	path::{Path, PathBuf},
	sync::Arc,
};

use engine_core::{
	asset_catalog::AssetId,
	ui_document::{
		UiBinding, UiDocument, UiKind, UiValue, WidgetEvent, WidgetScript, WidgetUpdate,
	},
};
use renderer::{WindowRenderer, vulkan::RenderObject};

use crate::{GameContentRect, assets::AssetManager, input::PhysicalGamepadSample};

mod draw;

use draw::{DrawResources, build_frame};
pub use engine_core::ui_document::UiAction;

#[derive(Clone, Debug, Default, PartialEq)]
struct WidgetPresentation {
	value: Option<f32>,
	visible: Option<bool>,
	text: Option<String>,
	opacity: Option<f32>,
	source: Option<UiValue>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiPresentation {
	widgets: HashMap<String, WidgetPresentation>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UiRun {
	pub id: String,
	pub scene_generation: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct UiSourceKey {
	root: PathBuf,
	id: AssetId,
	generation: u64,
}

pub type WidgetFactory = Arc<dyn Fn() -> Box<dyn WidgetScript> + Send + Sync>;

struct UiAsset {
	key: UiSourceKey,
	document: UiDocument,
	programs: HashMap<AssetId, WidgetFactory>,
}

struct ScriptState {
	instance: Box<dyn WidgetScript>,
	value: Option<UiValue>,
	visual: WidgetPresentation,
	failed: bool,
}

impl ScriptState {
	fn run(&mut self, id: &str, event: WidgetEvent) -> Result<WidgetUpdate, String> {
		let update = match self.instance.run(id, event, self.value) {
			Ok(update) => update,
			Err(error) => {
				self.failed = true;
				engine_logger::error!(target: "game_ui", "Widget {:?} {:?} failed: {error}", id, event);
				return Err(error);
			}
		};
		if let Some(opacity) = update.opacity {
			self.visual.opacity = Some(opacity);
		}
		if let Some(text) = &update.text {
			self.visual.text = Some(text.clone());
		}
		if let Some(visible) = update.visible {
			self.visual.visible = Some(visible);
		}
		Ok(update)
	}
}

#[derive(Clone, Debug)]
struct HitTarget {
	id: String,
	rect: [f32; 4],
	action: UiAction,
}

impl HitTarget {
	fn contains(&self, [x, y]: [f64; 2]) -> bool {
		let [left, top, width, height] = self.rect.map(f64::from);
		x >= left && x < left + width && y >= top && y < top + height
	}
}

#[derive(Debug)]
pub enum UiInput {
	PassThrough,
	Consumed,
	Activate(UiAction),
	Widget(String, UiAction),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiKey {
	Next,
	Previous,
	Activate,
	Cancel,
}

#[derive(Default)]
struct UiInteraction {
	targets: Vec<HitTarget>,
	focus: Option<String>,
	pointer_pressed: Option<String>,
	focus_key_pressed: bool,
	previous_gamepad: Option<PhysicalGamepadSample>,
}

impl UiInteraction {
	fn reset(&mut self) {
		self.focus = None;
		self.pointer_pressed = None;
		self.focus_key_pressed = false;
		self.previous_gamepad = None;
	}

	fn replace(&mut self, targets: Vec<HitTarget>) {
		if self
			.focus
			.as_ref()
			.is_some_and(|id| !targets.iter().any(|target| &target.id == id))
		{
			self.focus = None;
		}
		// Keep an owned press until release even if its widget just became hidden.
		self.targets = targets;
	}

	fn pointer(&mut self, point: Option<[f64; 2]>, pressed: bool) -> UiInput {
		let hit = point.and_then(|point| {
			self.targets
				.iter()
				.rev()
				.find(|target| target.contains(point))
		});
		if pressed {
			let Some(hit) = hit else {
				return UiInput::PassThrough;
			};
			self.focus = Some(hit.id.clone());
			self.pointer_pressed = Some(hit.id.clone());
			return UiInput::Consumed;
		}
		let Some(owner) = self.pointer_pressed.take() else {
			return UiInput::PassThrough;
		};
		if let Some(hit) = hit.filter(|hit| hit.id == owner) {
			return UiInput::Widget(hit.id.clone(), hit.action);
		}
		UiInput::Consumed
	}

	fn key(&mut self, key: UiKey, pressed: bool, repeat: bool) -> UiInput {
		if self.targets.is_empty() {
			return UiInput::PassThrough;
		}
		let index = self
			.focus
			.as_ref()
			.and_then(|id| self.targets.iter().position(|target| target.id == *id));
		match key {
			UiKey::Next | UiKey::Previous => {
				if pressed && !repeat {
					let next = match (index, key) {
						(Some(index), UiKey::Previous) => {
							(index + self.targets.len() - 1) % self.targets.len()
						}
						(Some(index), _) => (index + 1) % self.targets.len(),
						(None, UiKey::Previous) => self.targets.len() - 1,
						(None, _) => 0,
					};
					self.focus = Some(self.targets[next].id.clone());
				}
				UiInput::Consumed
			}
			UiKey::Activate => {
				if let Some(index) = index {
					if pressed && !repeat {
						self.focus_key_pressed = true;
						return UiInput::Widget(
							self.targets[index].id.clone(),
							self.targets[index].action,
						);
					}
					if pressed || std::mem::take(&mut self.focus_key_pressed) {
						return UiInput::Consumed;
					}
				}
				if !pressed && std::mem::take(&mut self.focus_key_pressed) {
					return UiInput::Consumed;
				}
				UiInput::PassThrough
			}
			UiKey::Cancel if pressed && self.focus.is_some() => {
				self.focus = None;
				UiInput::Consumed
			}
			UiKey::Cancel => UiInput::PassThrough,
		}
	}
}

#[derive(Default)]
pub struct GameUi {
	run: Option<UiRun>,
	modal: bool,
	asset: Option<Arc<UiAsset>>,
	cached: Vec<Arc<UiAsset>>,
	failed_source: Option<(UiSourceKey, String)>,
	last_error: Option<String>,
	draw: Option<DrawResources>,
	scripts: HashMap<String, ScriptState>,
	interaction: UiInteraction,
	viewport: Option<GameContentRect>,
	last_presentation: UiPresentation,
	text_scale: Option<f32>,
	dirty: bool,
}

impl GameUi {
	/// Use the player's saved accessibility scale for authored HUD and menu text.
	/// Widget bounds and input targets stay in the document's layout coordinates.
	pub fn set_text_scale(&mut self, scale: f32) -> Result<(), String> {
		if !(1.0..=1.5).contains(&scale) {
			return Err("Game UI text scale must be from 1.0 to 1.5".into());
		}
		let preference = (scale != 1.0).then_some(scale);
		if self.text_scale != preference {
			self.text_scale = preference;
			self.dirty = true;
		}
		Ok(())
	}

	/// Refresh a project's document only when its ID, root, or asset generation changes.
	pub fn load(
		&mut self,
		renderer: &WindowRenderer,
		root: &Path,
		id: &AssetId,
		generation: u64,
		mut factory: impl FnMut(&AssetId) -> Result<WidgetFactory, String>,
	) -> Result<(), String> {
		if self.asset.as_ref().is_some_and(|asset| {
			asset.key.root == root && &asset.key.id == id && asset.key.generation == generation
		}) {
			return Ok(());
		}
		self.hide();
		if let Some((_, message)) = self
			.failed_source
			.as_ref()
			.filter(|(key, _)| key.root == root && &key.id == id && key.generation == generation)
		{
			return Err(message.clone());
		}
		let same_source =
			|asset: &UiAsset| asset.key.root == root && asset.key.generation == generation;
		if self.asset.as_ref().is_some_and(|asset| !same_source(asset)) {
			renderer.wait_idle()?;
			self.cached.clear();
			if let Some(draw) = &mut self.draw {
				draw.clear_images();
			}
		}
		if let Some(asset) = self
			.cached
			.iter()
			.find(|asset| same_source(asset) && &asset.key.id == id)
		{
			self.asset = Some(Arc::clone(asset));
			return Ok(());
		}
		let loaded = (|| -> Result<_, String> {
			let (_, document) = bridge::ui_document::load_project(root, id)?;
			let mut programs = HashMap::new();
			for widget in &document.widgets {
				if let Some(script) = &widget.script
					&& !programs.contains_key(script)
				{
					let program = if let Some(existing) = self
						.cached
						.iter()
						.find_map(|asset| asset.programs.get(script))
					{
						Arc::clone(existing)
					} else {
						factory(script)?
					};
					programs.insert(script.clone(), program);
				}
			}
			Ok((document, programs))
		})();
		let key = UiSourceKey {
			root: root.to_path_buf(),
			id: id.clone(),
			generation,
		};
		let (document, programs) = match loaded {
			Ok(loaded) => loaded,
			Err(error) => {
				self.failed_source = Some((key, error.clone()));
				return Err(error);
			}
		};
		if self.cached.len() >= 2 {
			self.cached.remove(0);
		}
		let asset = Arc::new(UiAsset {
			key,
			document,
			programs,
		});
		self.cached.push(Arc::clone(&asset));
		self.asset = Some(asset);
		self.cancel_input();
		self.dirty = true;
		Ok(())
	}

	pub fn begin_frame(&mut self, run: UiRun, modal: bool) {
		if self.run.as_ref() != Some(&run) || self.modal != modal {
			self.hide();
			self.cancel_input();
			self.run = Some(run);
			self.modal = modal;
		}
	}

	pub fn run(&self) -> Option<&UiRun> {
		self.viewport.and(self.run.as_ref())
	}

	/// Reset stale hit regions before processing controller input for another run.
	pub fn fence_input(&mut self, run: &UiRun) {
		if self.run.as_ref() != Some(run) {
			self.begin_frame(run.clone(), false);
		}
	}

	pub fn report_error(&mut self, error: String) -> bool {
		self.hide();
		if self.last_error.as_ref() == Some(&error) {
			return false;
		}
		engine_logger::error!(target: "game_ui", "Could not present game UI: {error}");
		self.last_error = Some(error);
		true
	}

	pub fn last_error(&self) -> Option<&str> {
		self.last_error.as_deref()
	}

	pub fn modal(&self) -> bool {
		self.viewport.is_some() && self.modal
	}

	pub fn document(&self) -> Option<&UiDocument> {
		self.asset.as_ref().map(|asset| &asset.document)
	}

	/// Keep reusable mesh/atlas allocations alive until the renderer retires.
	pub fn hide(&mut self) {
		self.unmount_scripts();
		if self.viewport.take().is_some() {
			self.interaction = UiInteraction::default();
			self.dirty = true;
		}
	}

	pub fn cancel_input(&mut self) {
		self.interaction.reset();
		self.dirty = true;
	}

	pub fn pointer(&mut self, point: Option<[f64; 2]>, pressed: bool) -> UiInput {
		let point = self
			.viewport
			.and_then(|viewport| point.and_then(|point| viewport.local_pointer(point)));
		let result = self.interaction.pointer(point, pressed);
		let result = self.finish_input(result);
		let result = self.consume_modal(result);
		self.dirty |= !matches!(result, UiInput::PassThrough);
		result
	}

	pub fn key(&mut self, key: UiKey, pressed: bool, repeat: bool) -> UiInput {
		if key == UiKey::Cancel && pressed && !repeat && self.modal() {
			return UiInput::Activate(UiAction::Resume);
		}
		let result = self.interaction.key(key, pressed, repeat);
		let result = self.finish_input(result);
		let result = self.consume_modal(result);
		self.dirty |= !matches!(result, UiInput::PassThrough);
		result
	}

	pub fn gamepad(
		&mut self,
		sample: Option<PhysicalGamepadSample>,
		pause_available: bool,
	) -> UiInput {
		let previous = self.interaction.previous_gamepad.take();
		let Some(sample) = sample else {
			return self.consume_modal(UiInput::PassThrough);
		};
		if previous.is_some() || sample.is_neutral() {
			self.interaction.previous_gamepad = Some(sample);
		}
		let Some(previous) = previous else {
			return self.consume_modal(UiInput::PassThrough);
		};
		if sample.menu.open && !previous.menu.open && pause_available {
			return UiInput::Activate(if self.modal() {
				UiAction::Resume
			} else {
				UiAction::Pause
			});
		}
		if self.modal() {
			let key = match () {
				() if sample.face_buttons[1] && !previous.face_buttons[1] => Some(UiKey::Cancel),
				() if sample.face_buttons[0] && !previous.face_buttons[0] => Some(UiKey::Activate),
				() if sample.menu.up && !previous.menu.up => Some(UiKey::Previous),
				() if sample.menu.down && !previous.menu.down => Some(UiKey::Next),
				_ => None,
			};
			if let Some(key) = key {
				if key == UiKey::Activate && self.interaction.focus.is_none() {
					self.key(UiKey::Next, true, false);
				}
				let result = self.key(key, true, false);
				self.key(key, false, false);
				return result;
			}
		}
		self.consume_modal(UiInput::PassThrough)
	}

	fn finish_input(&mut self, result: UiInput) -> UiInput {
		let UiInput::Widget(id, action) = result else {
			return result;
		};
		let Some(state) = self.scripts.get_mut(&id) else {
			return UiInput::Activate(action);
		};
		if !state.failed
			&& state
				.run(&id, WidgetEvent::Activate)
				.is_ok_and(|update| update.activated)
		{
			UiInput::Activate(action)
		} else {
			UiInput::Consumed
		}
	}

	fn unmount_scripts(&mut self) {
		for (id, mut state) in self.scripts.drain() {
			if !state.failed {
				let _ = state.run(&id, WidgetEvent::Unmount);
			}
		}
	}

	fn update_scripts(&mut self, presentation: &mut UiPresentation) {
		let Some(asset) = &self.asset else { return };
		for widget in &asset.document.widgets {
			let Some(program) = widget.script.as_ref().and_then(|id| asset.programs.get(id)) else {
				continue;
			};
			let visual = presentation.widgets.entry(widget.id.clone()).or_default();
			let value = visual.source;
			let state = match self.scripts.entry(widget.id.clone()) {
				std::collections::hash_map::Entry::Occupied(entry) => {
					let state = entry.into_mut();
					if !state.failed && state.value != value {
						state.value = value;
						let _ = state.run(&widget.id, WidgetEvent::BindingChanged);
					}
					state
				}
				std::collections::hash_map::Entry::Vacant(entry) => {
					let mut state = ScriptState {
						instance: program(),
						value,
						visual: WidgetPresentation::default(),
						failed: false,
					};
					let _ = state.run(&widget.id, WidgetEvent::Mount);
					entry.insert(state)
				}
			};
			visual.opacity = state.visual.opacity.or(visual.opacity);
			visual.visible = state.visual.visible.or(visual.visible);
			visual.text = state.visual.text.clone().or_else(|| visual.text.take());
		}
	}

	fn consume_modal(&self, result: UiInput) -> UiInput {
		match result {
			UiInput::PassThrough if self.modal() => UiInput::Consumed,
			result => result,
		}
	}

	pub fn prepare(
		&mut self,
		renderer: &WindowRenderer,
		assets: &mut AssetManager,
		viewport: GameContentRect,
		mut presentation: UiPresentation,
	) -> Result<(), String> {
		self.update_scripts(&mut presentation);
		let Some(asset) = &self.asset else {
			return Ok(());
		};
		if !self.dirty && self.viewport == Some(viewport) && self.last_presentation == presentation
		{
			return Ok(());
		}
		let extent = viewport.extent().map(|value| value as f32);
		let rectangles = asset.document.layout(extent[0], extent[1])?;
		let (canvas, frame, targets) = build_frame(
			&asset.document,
			&rectangles,
			&presentation,
			self.interaction.focus.as_deref(),
			extent,
			self.text_scale.unwrap_or(1.0),
		)?;
		let newly_focused = self.modal && self.interaction.focus.is_none() && !targets.is_empty();
		if newly_focused {
			self.interaction.focus = targets.first().map(|target| target.id.clone());
		}
		if self.draw.is_none() {
			self.draw = Some(DrawResources::new(renderer)?);
		}
		let draw = self
			.draw
			.as_mut()
			.ok_or("Game UI renderer was not initialized")?;
		draw.prepare(renderer, assets, canvas, frame, asset.key.generation)?;
		self.interaction.replace(targets);
		self.last_presentation = presentation;
		self.viewport = Some(viewport);
		self.last_error = None;
		self.dirty = newly_focused;
		Ok(())
	}

	pub fn objects(&self) -> impl Iterator<Item = RenderObject<'_>> {
		self.draw
			.iter()
			.filter(|_| self.viewport.is_some())
			.flat_map(DrawResources::objects)
	}
}

pub fn presentation(
	document: Option<&UiDocument>,
	mut read: impl FnMut(&UiBinding) -> Option<UiValue>,
) -> UiPresentation {
	let mut frame = UiPresentation::default();
	for widget in document.into_iter().flat_map(|document| &document.widgets) {
		let Some(value) = widget.binding.as_ref().and_then(&mut read) else {
			continue;
		};
		let mut visual = WidgetPresentation {
			source: Some(value),
			..Default::default()
		};
		match value {
			UiValue::Empty => visual.visible = Some(false),
			UiValue::Boolean(value) => {
				visual.value = Some(f32::from(u8::from(value)));
				visual.text = Some(if value { "Grounded" } else { "In air" }.into());
				if matches!(
					widget.kind,
					UiKind::Image | UiKind::Crosshair | UiKind::Panel
				) {
					visual.visible = Some(value);
				}
			}
			UiValue::Number(value) if value.is_finite() => {
				visual.value = Some(value.clamp(0.0, 1.0));
				visual.text = Some(format!("{value:.1}"));
			}
			UiValue::Integer(value) => {
				visual.value = Some(value.clamp(0, 1) as f32);
				visual.text = Some(value.to_string());
			}
			UiValue::Health { current, maximum }
				if current.is_finite() && maximum.is_finite() && maximum > 0.0 =>
			{
				visual.value = Some((current / maximum).clamp(0.0, 1.0));
				visual.text = Some(format!(
					"{:.0} / {:.0}",
					current.clamp(0.0, maximum),
					maximum
				));
			}
			_ => continue,
		}
		frame.widgets.insert(widget.id.clone(), visual);
	}
	frame
}

impl Drop for GameUi {
	fn drop(&mut self) {
		self.unmount_scripts();
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	pub(super) const FIXTURE: &[u8] = br#"{
		"schema_version":1,"reference_size":[100,100],
		"widgets":[
			{"id":"crosshair","label":"Crosshair","kind":"crosshair","anchor":[0.5,0.5],
			 "pivot":[0.5,0.5],"offset":[0,0],"size":[20,20],"color":[1,1,1,0.5]},
			{"id":"panel","label":"Panel","kind":"panel","anchor":[0,0],
			 "pivot":[0,0],"offset":[0,0],"size":[30,30],"color":[0,0,0,0.6]},
			{"id":"button","parent":"panel","label":"Retry","kind":"button","anchor":[0,0],
			 "pivot":[0,0],"offset":[20,20],"size":[30,30],"color":[1,1,1,1],"action":"restart"},
			{"id":"health","label":"HP","kind":"progress_bar","anchor":[0,0],
			 "pivot":[0,0],"offset":[0,90],"size":[90,10],"color":[1,0,0,1],
			 "binding":{"source":"local_player","field":"health"}}
		]
	}"#;

	#[test]
	fn last_painted_sibling_button_receives_overlapping_clicks() {
		let mut document = UiDocument::from_json(FIXTURE).unwrap();
		let mut front = document.widgets[2].clone();
		front.color = [1., 0., 1., 1.];
		front.id = "front".into();
		front.action = Some(UiAction::Quit);
		document.widgets.push(front);

		let mut interaction = UiInteraction::default();
		for (id, action) in [("front", UiAction::Quit), ("button", UiAction::Restart)] {
			let layout = document.layout(100., 100.).unwrap();
			let (_, _, targets) = build_frame(
				&document,
				&layout,
				&UiPresentation::default(),
				None,
				[100.; 2],
				1.0,
			)
			.unwrap();
			assert_eq!(targets.last().unwrap().id, id);
			interaction.replace(targets);
			assert!(matches!(
				interaction.pointer(Some([25., 25.]), true),
				UiInput::Consumed
			));
			assert!(matches!(
				interaction.pointer(Some([25., 25.]), false),
				UiInput::Widget(ref widget, result) if widget == id && result == action
			));
			document.widgets.swap(2, 4);
		}
	}

	#[test]
	fn pressed_widget_owns_release_even_if_clipped_or_hidden() {
		let mut interaction = UiInteraction::default();
		interaction.replace(vec![HitTarget {
			id: "retry".to_string(),
			rect: [10., 10., 40., 20.],
			action: UiAction::Restart,
		}]);
		assert!(matches!(
			interaction.pointer(Some([18., 18.]), false),
			UiInput::PassThrough
		));
		assert!(matches!(
			interaction.pointer(Some([18., 18.]), true),
			UiInput::Consumed
		));
		assert!(matches!(
			interaction.pointer(None, false),
			UiInput::Consumed
		));
		assert!(matches!(
			interaction.pointer(Some([18., 18.]), true),
			UiInput::Consumed
		));
		assert!(matches!(
			interaction.pointer(Some([18., 18.]), false),
			UiInput::Widget(_, UiAction::Restart)
		));
		assert!(matches!(
			interaction.pointer(Some([18., 18.]), true),
			UiInput::Consumed
		));
		interaction.replace(Vec::new());
		assert!(matches!(
			interaction.pointer(Some([18., 18.]), false),
			UiInput::Consumed
		));
	}

	#[test]
	fn gameplay_label_preserves_integer_precision_and_missing_values_keep_fallback() {
		let document = UiDocument::from_json(FIXTURE).unwrap();
		let ui = presentation(Some(&document), |_| Some(UiValue::Integer(i32::MAX)));
		assert_eq!(ui.widgets["health"].text.as_deref(), Some("2147483647"));
		assert!(presentation(Some(&document), |_| None).widgets.is_empty());
	}

	#[test]
	fn health_is_clamped_and_missing_health_leaves_the_document_fallback() {
		let document = UiDocument::from_json(FIXTURE).unwrap();
		for (input, expected) in [(75.0, 0.75), (-1.0, 0.0), (201.0, 1.0)] {
			let state = presentation(Some(&document), |_| {
				Some(UiValue::Health {
					current: input,
					maximum: 100.,
				})
			});
			assert_eq!(state.widgets["health"].value, Some(expected));
		}
		let state = presentation(Some(&document), |_| {
			Some(UiValue::Health {
				current: 15.,
				maximum: 0.,
			})
		});
		assert!(!state.widgets.contains_key("health"));
	}

	#[test]
	fn modal_controller_requires_a_neutral_sample_before_an_action() {
		let mut ui = GameUi::default();
		ui.begin_frame(
			UiRun {
				id: "play".into(),
				scene_generation: 1,
			},
			true,
		);
		ui.viewport = GameContentRect::fit(100, 100);
		let mut held = PhysicalGamepadSample::default();
		held.menu.open = true;
		assert!(matches!(ui.gamepad(Some(held), true), UiInput::Consumed));
		assert!(matches!(
			ui.gamepad(Some(PhysicalGamepadSample::default()), true),
			UiInput::Consumed
		));
		assert!(matches!(
			ui.gamepad(Some(held), true),
			UiInput::Activate(UiAction::Resume)
		));
		ui.cancel_input();
		assert!(matches!(ui.gamepad(Some(held), true), UiInput::Consumed));
	}
}
