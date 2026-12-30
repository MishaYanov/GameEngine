use super::*;
use gameplay_catalog::project_scripts::WidgetProgram;
use runtime::{
	asset_catalog::AssetId,
	editor::command::{EditorCommandDto, EditorCommandRequest},
	game_ui::{presentation, UiAction, UiInput, UiKey, UiRun},
};

pub(super) struct UiFrame {
	pub(super) id: AssetId,
	pub(super) run: UiRun,
	pub(super) modal: bool,
}

impl UiFrame {
	pub(super) fn for_session(session: &runtime::editor::EditorSession) -> Option<Self> {
		let project = session.project();
		let screen = session.play_progress::<gameplay_catalog::project_gameplay::Progress>()
			.and_then(|progress| progress.screen());
		if screen.is_none() && project.game_hud.is_none() && project.game_pause_ui.is_none() {
			return None;
		}
		let status = session.play_status()?;
		let modal = status.paused && project.game_pause_ui.is_some();
		let id = if modal {
			project.game_pause_ui.clone()?
		} else {
			screen.or(project.game_hud.as_ref())?.clone()
		};
		Some(Self {
			id,
			run: UiRun {
				id: status.run_id,
				scene_generation: status.scene_generation,
			},
			modal,
		})
	}

	pub(super) fn prepare(
		self,
		gpu: &mut GpuState,
		rect: GameContentRect,
		generation: u64,
		shared: &Workspace,
	) -> Result<(), String> {
		let root = gpu.asset_root.as_path();
		gpu.authored_ui
			.load(&gpu.renderer, root, &self.id, generation, |script| {
				let program = WidgetProgram::load(root, script, false)?;
				Ok(Arc::new(move || Box::new(program.instantiate())))
			})?;
		let guard = shared
			.lock()
			.map_err(|_| "Editor document lock is poisoned")?;
		let Some(session) = guard
			.as_ref()
			.filter(|workspace| workspace.generation == gpu.generation)
			.map(|workspace| workspace.backend.session())
			.filter(|session| session.owns_play_scene(&self.run.id, self.run.scene_generation))
		else {
			drop(guard);
			gpu.authored_ui.hide();
			return Ok(());
		};
		let frame = presentation(gpu.authored_ui.document(), |binding| {
			session.play_ui_value(binding)
		});
		drop(guard);
		gpu.authored_ui.begin_frame(self.run, self.modal);
		gpu.authored_ui
			.prepare(&gpu.renderer, &mut gpu.assets, rect, frame)
	}
}

#[derive(Clone)]
pub(super) struct UiInputScope {
	pub(super) workspace_generation: u64,
	pub(super) run: UiRun,
	paused: bool,
}

impl UiInputScope {
	fn of(workspace: &EditorWorkspace) -> Option<Self> {
		let status = workspace.backend.session().play_status()?;
		Some(Self {
			workspace_generation: workspace.generation,
			paused: status.paused,
			run: UiRun {
				id: status.run_id,
				scene_generation: status.scene_generation,
			},
		})
	}
	fn current(&self, workspace: &EditorWorkspace) -> bool {
		self.workspace_generation == workspace.generation
			&& self.paused == workspace.backend.session().is_paused()
			&& workspace
				.backend
				.session()
				.owns_play_scene(&self.run.id, self.run.scene_generation)
	}
}

impl Worker {
	pub(super) fn cancel_authored_ui_input(&mut self) {
		if let Some(gpu) = self.gpu.as_mut() {
			gpu.authored_ui.cancel_input();
		}
	}

	pub(super) fn ui_gamepad_scope(&self) -> Option<UiInputScope> {
		if !self.can_route_authored_ui() {
			return None;
		}
		let guard = self.shared.lock().ok()?;
		let workspace = guard.as_ref()?;
		workspace
			.backend
			.session()
			.project()
			.game_pause_ui
			.as_ref()?;
		UiInputScope::of(workspace)
	}

	pub(super) fn sample_game_pointer(&self) -> Result<(), String> {
		let sample = if self.cursor_inside
			&& self.can_route_authored_ui()
			&& self.game_camera_capture.is_none()
			&& !self.bounds.popover_blocks_input()
		{
			let (point, [width, height]) = self.raw_input_surface();
			point
				.zip(GameContentRect::fit(width, height))
				.and_then(|(p, rect)| rect.pointer_sample(p))
		} else {
			None
		};
		if let Ok(mut guard) = self.shared.lock() {
			if let Some(workspace) = guard.as_mut().filter(|ws| !ws.playtest_replaying()) {
				workspace.backend.submit_play_pointer(sample)?;
			}
		}
		Ok(())
	}
	fn can_route_authored_ui(&self) -> bool {
		self.active()
			&& !self.failed
			&& !self.interaction.preview_active()
			&& self.interaction.settings.view == bridge::viewport::ViewportView::Game
	}

	fn mounted_ui_scope(&self) -> Option<UiInputScope> {
		if !self.can_route_authored_ui() {
			return None;
		}
		let gpu = self.gpu.as_ref()?;
		let guard = self.shared.lock().ok()?;
		let workspace = guard.as_ref()?;
		let scope = UiInputScope::of(workspace)?;
		let modal = scope.paused
			&& workspace
				.backend
				.session()
				.project()
				.game_pause_ui
				.is_some();
		(scope.workspace_generation == gpu.generation
			&& gpu.authored_ui.run() == Some(&scope.run)
			&& gpu.authored_ui.modal() == modal)
			.then_some(scope)
	}

	pub(super) fn authored_ui_pointer(&mut self, button: MouseButton, state: ElementState) -> bool {
		let Some(scope) = self
			.mounted_ui_scope()
			.filter(|_| self.game_camera_capture.is_none())
		else {
			return false;
		};
		let (point, extent) = self.raw_input_surface();
		let Some(gpu) = self.gpu.as_mut() else {
			return false;
		};
		if button != MouseButton::Left {
			return gpu.authored_ui.modal();
		}
		let pressed = state == ElementState::Pressed;
		let result = gpu
			.authored_ui
			.pointer(if extent.contains(&0) { None } else { point }, pressed);
		if pressed && !matches!(&result, UiInput::PassThrough) {
			self.focus_keyboard();
		}
		self.consume_ui_input(result, &scope)
	}

	pub(super) fn authored_ui_key(
		&mut self,
		key: PhysicalKey,
		state: ElementState,
		repeat: bool,
	) -> bool {
		let pressed = state == ElementState::Pressed;
		if key == PhysicalKey::Code(KeyCode::Escape) && self.can_route_authored_ui() {
			let proposed = self.shared.lock().ok().and_then(|guard| {
				let workspace = guard.as_ref()?;
				let session = workspace.backend.session();
				session.project().game_pause_ui.as_ref()?;
				let action = if session.is_paused() {
					UiAction::Resume
				} else {
					UiAction::Pause
				};
				Some((UiInputScope::of(workspace)?, action))
			});
			if let Some((scope, action)) = proposed {
				if pressed && !repeat {
					self.consume_ui_input(UiInput::Activate(action), &scope);
				}
				return true;
			}
		}
		let Some(scope) = self
			.mounted_ui_scope()
			.filter(|_| self.game_camera_capture.is_none())
		else {
			return false;
		};
		let Some(gpu) = self.gpu.as_mut() else {
			return false;
		};
		let modal = gpu.authored_ui.modal();
		let mapped = match key {
			PhysicalKey::Code(KeyCode::Tab) if self.modifiers.shift_key() => Some(UiKey::Previous),
			PhysicalKey::Code(KeyCode::Tab) => Some(UiKey::Next),
			PhysicalKey::Code(KeyCode::ArrowDown | KeyCode::ArrowRight) if modal => {
				Some(UiKey::Next)
			}
			PhysicalKey::Code(KeyCode::ArrowUp | KeyCode::ArrowLeft) if modal => {
				Some(UiKey::Previous)
			}
			PhysicalKey::Code(KeyCode::Enter | KeyCode::NumpadEnter) => Some(UiKey::Activate),
			PhysicalKey::Code(KeyCode::Space) if modal => Some(UiKey::Activate),
			PhysicalKey::Code(KeyCode::Escape) => Some(UiKey::Cancel),
			_ => None,
		};
		let result = mapped.map_or(UiInput::PassThrough, |key| {
			gpu.authored_ui.key(key, pressed, repeat)
		});
		self.consume_ui_input(result, &scope) || modal
	}

	pub(super) fn consume_ui_input(&mut self, result: UiInput, scope: &UiInputScope) -> bool {
		match result {
			UiInput::PassThrough => return false,
			UiInput::Activate(action) => match self.apply_ui_action(action, scope) {
				Ok(true) => {
					self.release_game_camera();
					self.clear_play_input();
					self.cancel_authored_ui_input();
				}
				Ok(false) => {}
				Err(error) => self.interaction.report(error),
			},
			UiInput::Consumed | UiInput::Widget(_, _) => {}
		}
		self.dirty = true;
		true
	}

	fn apply_ui_action(&mut self, action: UiAction, scope: &UiInputScope) -> Result<bool, String> {
		let mut guard = self
			.shared
			.lock()
			.map_err(|_| "Editor document lock is poisoned")?;
		let Some(workspace) = guard.as_mut().filter(|workspace| scope.current(workspace)) else {
			return Ok(false);
		};
		if workspace.playtest_replaying() {
			return Ok(false);
		}
		let session = workspace.backend.session();
		let expected_revision = session.revision();
		let command = match action {
			UiAction::Pause => EditorCommandDto::SetPaused { paused: true },
			UiAction::Resume => EditorCommandDto::SetPaused { paused: false },
			UiAction::Quit => EditorCommandDto::StopPlay,
			UiAction::Restart => {
				let status = session.play_status().ok_or("Play is not active")?;
				let request = ActionRequest {
					action: ViewportActionDto::RestartRun {
						run_id: status.run_id,
						expected_revision,
					},
					workspace_generation: workspace.generation,
					reply: mpsc::sync_channel(1).0,
					deadline: Instant::now() + Duration::from_secs(20),
				};
				drop(guard);
				return self.restart_run(&request).map(|()| true);
			}
		};
		let receipt = workspace
			.execute_receipt(EditorCommandRequest {
				expected_revision,
				command,
			})
			.map_err(|error| error.to_string())?;
		self.interaction.sync_game_status(workspace);
		drop(guard);
		// This native input did not go through the WebView command queue.
		if receipt.state_changed {
			let _ = self
				.parent
				.emit("editor://changes-ready", receipt.change_cursor);
		}
		Ok(true)
	}
}
