use super::*;
use gameplay_catalog::project_scripts::WidgetProgram;
use runtime::game_ui::{GameUi, UiAction, UiInput, UiKey, UiRun, presentation};
use winit::keyboard::KeyCode;

impl GameApp {
	pub(super) fn prepare_authored_ui(
		input: &mut GameUi,
		editor: &SceneEditor,
		renderer: &WindowRenderer,
		assets: Option<&mut AssetManager>,
		rect: Option<GameContentRect>,
		hidden: bool,
	) -> Result<(), String> {
		let Some((rect, assets, project, status)) = rect
			.zip(assets)
			.zip(editor.project())
			.zip(editor.play_status())
			.map(|(((rect, assets), project), status)| (rect, assets, project, status))
			.filter(|_| !hidden)
		else {
			input.hide();
			return Ok(());
		};
		let modal = status.paused && project.game_pause_ui.is_some();
		let id = if modal {
			project.game_pause_ui.as_ref()
		} else {
			editor.play_progress::<engine_gameplay_catalog::project_gameplay::Progress>()
				.and_then(|progress| progress.screen())
				.or(project.game_hud.as_ref())
		};
		let Some(id) = id else {
			input.hide();
			return Ok(());
		};
		input.begin_frame(
			UiRun {
				id: status.run_id,
				scene_generation: status.scene_generation,
			},
			modal,
		);
		let root = assets.root().to_path_buf();
		input.load(renderer, &root, id, 0, |script| {
			let program = WidgetProgram::load(&root, script, true)?;
			Ok(Arc::new(move || Box::new(program.instantiate())))
		})?;
		let frame = presentation(input.document(), |binding| editor.play_ui_value(binding));
		input.prepare(renderer, assets, rect, frame)
	}

	pub(super) fn ui_has_pause_screen(&self) -> bool {
		self.editor
			.project()
			.is_some_and(|project| project.game_pause_ui.is_some())
	}

	fn authored_ui_current(&self) -> bool {
		self.authored_ui
			.run()
			.is_some_and(|run| self.editor.owns_play_scene(&run.id, run.scene_generation))
	}

	pub(super) fn authored_ui_pointer(&mut self, button: MouseButton, state: ElementState) -> bool {
		if !self.authored_ui_current() || self.mouse_captured || self.player_controls.is_open() {
			return false;
		}
		if button != MouseButton::Left {
			return self.authored_ui.modal();
		}
		let result = self
			.authored_ui
			.pointer(self.cursor_position, state == ElementState::Pressed);
		self.consume_ui_input(result)
	}

	pub(super) fn authored_ui_key(
		&mut self,
		key: PhysicalKey,
		state: ElementState,
		repeat: bool,
	) -> bool {
		if !self.editor.is_playing() || self.player_controls.is_open() {
			return false;
		}
		let pressed = state == ElementState::Pressed;
		if self.ui_has_pause_screen() && key == PhysicalKey::Code(KeyCode::Escape) {
			if pressed && !repeat {
				let action = if self.editor.simulation_paused() {
					UiAction::Resume
				} else {
					UiAction::Pause
				};
				self.consume_ui_input(UiInput::Activate(action));
			}
			return true;
		}
		if !self.authored_ui_current() || self.mouse_captured {
			return false;
		}
		let mapped = match key {
			PhysicalKey::Code(KeyCode::Tab) => Some(UiKey::Next),
			PhysicalKey::Code(KeyCode::ArrowDown | KeyCode::ArrowRight)
				if self.authored_ui.modal() =>
			{
				Some(UiKey::Next)
			}
			PhysicalKey::Code(KeyCode::ArrowUp | KeyCode::ArrowLeft)
				if self.authored_ui.modal() =>
			{
				Some(UiKey::Previous)
			}
			PhysicalKey::Code(KeyCode::Enter | KeyCode::NumpadEnter) => Some(UiKey::Activate),
			PhysicalKey::Code(KeyCode::Space) if self.authored_ui.modal() => Some(UiKey::Activate),
			PhysicalKey::Code(KeyCode::Escape) => Some(UiKey::Cancel),
			_ => None,
		};
		let result = mapped.map_or(UiInput::PassThrough, |key| {
			self.authored_ui.key(key, pressed, repeat)
		});
		self.consume_ui_input(result) || self.authored_ui.modal()
	}

	pub(super) fn consume_ui_input(&mut self, input: UiInput) -> bool {
		match input {
			UiInput::PassThrough => return false,
			UiInput::Activate(action) => {
				self.set_mouse_capture(false);
				self.input.suppress_held();
				self.clear_game_controls();
				self.authored_ui.cancel_input();
				self.clock.reset();
				let result = match action {
					UiAction::Pause if !self.ui_has_pause_screen() => {
						self.player_controls_key(Key::Escape);
						Ok(())
					}
					UiAction::Pause => self.editor.set_play_paused(true),
					UiAction::Resume => self.editor.set_play_paused(false),
					UiAction::Restart if self.recording_gameplay() => {
						Err("Stop recording before restarting the game".to_string())
					}
					UiAction::Restart => self.restart_player_game(),
					UiAction::Quit => {
						self.ui_quit_requested = true;
						Ok(())
					}
				};
				if let Err(error) = result {
					self.report_editor_error(error);
				}
			}
			UiInput::Consumed | UiInput::Widget(_, _) => {}
		}
		self.request_input_frame();
		true
	}
}
