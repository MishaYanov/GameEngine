//! Native right-click menu over the live Vulkan child surface.

use serde::Deserialize;
use tauri::{State, WebviewWindow};

use crate::state::EditorState;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SceneMenuItem {
	Action {
		id: u16,
		label: String,
		disabled: bool,
	},
	Submenu {
		label: String,
		children: Vec<Self>,
	},
	Separator,
}

#[tauri::command]
pub async fn editor_open_scene_menu(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	client_x: f64,
	client_y: f64,
	items: Vec<SceneMenuItem>,
) -> Result<Option<u16>, String> {
	super::trusted_window(&window)?;
	#[cfg(windows)]
	{
		if items.is_empty() || !client_x.is_finite() || !client_y.is_finite() {
			return Ok(None);
		}
		let scene = state.editor.lock().ok().and_then(|workspace| {
			workspace.as_ref().map(|workspace| {
				(
					workspace.generation,
					workspace.backend.session().active_scene_id().clone(),
				)
			})
		});
		let (sender, mut receiver) = tauri::async_runtime::channel(1);
		let parent = window.clone();
		window
			.run_on_main_thread(move || {
				let result = windows::show(&parent, client_x, client_y, &items);
				let _ = sender.try_send(result);
			})
			.map_err(|error| error.to_string())?;
		let result = receiver
			.recv()
			.await
			.ok_or_else(|| "Scene context menu closed before returning".to_owned())??;
		if let Some(scene) = scene.filter(|_| result.restores_scene_focus()) {
			if let Ok(viewport) = state.viewport.lock() {
				viewport.restore_scene_keyboard_focus(scene);
			}
		}
		Ok(result.selection())
	}
	#[cfg(not(windows))]
	{
		let _ = (state, client_x, client_y, items);
		Err("The native Scene context menu is only available on Windows".into())
	}
}

#[cfg(windows)]
mod windows {
	use super::*;
	use std::{
		cell::Cell,
		ptr::{null, null_mut},
	};
	use windows_sys::Win32::{
		Foundation::{HWND, LPARAM, LRESULT, WPARAM},
		UI::{
			Input::KeyboardAndMouse::VK_ESCAPE,
			WindowsAndMessaging::{
				AppendMenuW, CallNextHookEx, CreatePopupMenu, DestroyMenu, GetForegroundWindow,
				GetWindowThreadProcessId, PostMessageW, SetWindowsHookExW, TrackPopupMenuEx,
				UnhookWindowsHookEx, HHOOK, HMENU, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING,
				MSG, MSGF_MENU, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, WH_MSGFILTER,
				WM_KEYDOWN, WM_LBUTTONDOWN, WM_MBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NCMBUTTONDBLCLK,
				WM_NCPOINTERDOWN, WM_NCXBUTTONDBLCLK, WM_NCXBUTTONDOWN, WM_NULL, WM_POINTERDOWN,
				WM_SYSKEYDOWN, WM_XBUTTONDBLCLK, WM_XBUTTONDOWN,
			},
		},
	};

	const MAX_ITEMS: usize = 128;
	const MAX_LEVELS: u8 = 4;
	const MAX_LABEL_BYTES: usize = 512;

	#[derive(Clone, Copy, PartialEq, Eq)]
	enum MenuInput {
		Other,
		Escape,
	}

	impl MenuInput {
		fn after(self, message: u32, key: WPARAM) -> Self {
			match message {
				WM_KEYDOWN if key == usize::from(VK_ESCAPE) => Self::Escape,
				WM_KEYDOWN
				| WM_SYSKEYDOWN
				| WM_LBUTTONDOWN..=WM_MBUTTONDBLCLK
				| WM_XBUTTONDOWN..=WM_XBUTTONDBLCLK
				| WM_NCLBUTTONDOWN..=WM_NCMBUTTONDBLCLK
				| WM_NCXBUTTONDOWN..=WM_NCXBUTTONDBLCLK
				| WM_POINTERDOWN
				| WM_NCPOINTERDOWN => Self::Other,
				_ => self,
			}
		}
	}

	thread_local! { static MENU_INPUT: Cell<Option<MenuInput>> = const { Cell::new(None) }; }

	pub(super) enum MenuResult {
		Selected(u16),
		Escape,
		Other,
	}

	impl MenuResult {
		fn from_selection(selection: i32, input: MenuInput) -> Self {
			match u16::try_from(selection).ok().filter(|id| *id != 0) {
				Some(id) => Self::Selected(id),
				None if input == MenuInput::Escape => Self::Escape,
				None => Self::Other,
			}
		}

		pub(super) fn selection(&self) -> Option<u16> {
			match self {
				Self::Selected(id) => Some(*id),
				Self::Escape | Self::Other => None,
			}
		}

		pub(super) fn restores_scene_focus(&self) -> bool {
			matches!(self, Self::Selected(_) | Self::Escape)
		}
	}

	struct MenuTracking(HHOOK);

	impl MenuTracking {
		fn begin(hwnd: HWND) -> Self {
			MENU_INPUT.set(Some(MenuInput::Other));
			// SAFETY: This window is owned by the current UI thread. Never install a global hook.
			let thread = unsafe { GetWindowThreadProcessId(hwnd, null_mut()) };
			let hook = if thread != 0 {
				unsafe { SetWindowsHookExW(WH_MSGFILTER, Some(track_menu_input), 0, thread) }
			} else {
				0
			};
			Self(hook)
		}
	}

	impl Drop for MenuTracking {
		fn drop(&mut self) {
			if self.0 != 0 {
				// SAFETY: This guard owns the hook on the thread which installed it.
				unsafe { UnhookWindowsHookEx(self.0) };
			}
			MENU_INPUT.set(None);
		}
	}

	unsafe extern "system" fn track_menu_input(
		code: i32,
		wparam: WPARAM,
		lparam: LPARAM,
	) -> LRESULT {
		if code == MSGF_MENU as i32 && lparam != 0 {
			// SAFETY: For MSGF_MENU, Win32 passes a valid MSG for this callback.
			let message = unsafe { &*(lparam as *const MSG) };
			MENU_INPUT.set(
				MENU_INPUT
					.get()
					.map(|input| input.after(message.message, message.wParam)),
			);
		}
		// SAFETY: Forward the unmodified Win32 hook arguments through the chain.
		unsafe { CallNextHookEx(0, code, wparam, lparam) }
	}

	struct NativeMenu(HMENU);

	impl NativeMenu {
		fn build(
			items: &[SceneMenuItem],
			remaining: &mut usize,
			level: u8,
		) -> Result<Self, String> {
			if level == 0 || items.len() > *remaining {
				return Err("Scene context menu exceeds its size limit".into());
			}
			*remaining -= items.len();
			// SAFETY: The allocated menu is owned by this guard until adopted by a parent menu.
			let menu = Self(unsafe { CreatePopupMenu() });
			if menu.0 == 0 {
				return Err("Could not allocate the Scene context menu".into());
			}
			for item in items {
				match item {
					SceneMenuItem::Separator => menu.append(MF_SEPARATOR, 0, null())?,
					SceneMenuItem::Action {
						id,
						label,
						disabled,
					} => {
						if !(1..=MAX_ITEMS).contains(&usize::from(*id)) {
							return Err("Scene menu action ID is out of range".into());
						}
						let label = menu_label(label)?;
						let flags = if *disabled {
							MF_STRING | MF_GRAYED
						} else {
							MF_STRING
						};
						menu.append(flags, usize::from(*id), label.as_ptr())?;
					}
					SceneMenuItem::Submenu { label, children } => {
						let label = menu_label(label)?;
						let child = Self::build(children, remaining, level - 1)?;
						menu.append(MF_POPUP, child.0 as usize, label.as_ptr())?;
						// DestroyMenu now recursively releases the adopted submenu.
						std::mem::forget(child);
					}
				}
			}
			Ok(menu)
		}

		fn append(&self, flags: u32, value: usize, label: *const u16) -> Result<(), String> {
			// SAFETY: The menu is live, and a non-null label is terminated and copied by Win32.
			if unsafe { AppendMenuW(self.0, flags, value, label) } == 0 {
				return Err("Could not add a Scene context menu item".into());
			}
			Ok(())
		}
	}

	impl Drop for NativeMenu {
		fn drop(&mut self) {
			if self.0 != 0 {
				// SAFETY: The guard owns this menu and any submenus adopted by it.
				unsafe { DestroyMenu(self.0) };
			}
		}
	}

	fn menu_label(label: &str) -> Result<Vec<u16>, String> {
		if label.trim().is_empty()
			|| label.len() > MAX_LABEL_BYTES
			|| label.chars().any(char::is_control)
		{
			return Err("Scene menu label is invalid".into());
		}
		// Ampersands in names are literal, not menu accelerator instructions.
		Ok(label.replace('&', "&&").encode_utf16().chain([0]).collect())
	}

	pub(super) fn show(
		window: &WebviewWindow,
		client_x: f64,
		client_y: f64,
		items: &[SceneMenuItem],
	) -> Result<MenuResult, String> {
		let hwnd = window.hwnd().map_err(|error| error.to_string())?.0 as isize;
		let scale = window.scale_factor().map_err(|error| error.to_string())?;
		let origin = window.inner_position().map_err(|error| error.to_string())?;
		let size = window.inner_size().map_err(|error| error.to_string())?;
		if !(0.0..f64::from(size.width)).contains(&(client_x * scale))
			|| !(0.0..f64::from(size.height)).contains(&(client_y * scale))
		{
			return Ok(MenuResult::Other);
		}
		// SAFETY: This runs on the Editor window's UI thread. Only open a popup over this Editor.
		if unsafe { GetForegroundWindow() } != hwnd || MENU_INPUT.get().is_some() {
			return Ok(MenuResult::Other);
		}
		let menu = NativeMenu::build(items, &mut { MAX_ITEMS }, MAX_LEVELS)?;
		let x = origin.x.saturating_add((client_x * scale).round() as i32);
		let y = origin.y.saturating_add((client_y * scale).round() as i32);
		let tracking = MenuTracking::begin(hwnd);
		// SAFETY: HWND and HMENU are live on the UI thread. Win32 owns the nested menu event loop.
		let selection = unsafe {
			TrackPopupMenuEx(
				menu.0,
				TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
				x,
				y,
				hwnd,
				null(),
			)
		};
		let input = MENU_INPUT.get().unwrap_or(MenuInput::Other);
		drop(tracking);
		// Complete Win32's popup dismissal without passing its event to the Scene.
		unsafe { PostMessageW(hwnd, WM_NULL, 0, 0) };
		Ok(MenuResult::from_selection(selection, input))
	}

	#[cfg(test)]
	mod tests {
		use super::*;
		use windows_sys::Win32::UI::WindowsAndMessaging::{WM_KEYUP, WM_MOUSEMOVE};

		#[test]
		fn viewport_scene_menu_restores_focus_only_after_escape_or_a_selection() {
			let escape = usize::from(VK_ESCAPE);
			let input = MenuInput::Other
				.after(WM_KEYDOWN, escape)
				.after(WM_KEYUP, escape)
				.after(WM_MOUSEMOVE, 0);
			let dismissed = MenuResult::from_selection(0, input);
			assert!(dismissed.restores_scene_focus());
			assert_eq!(dismissed.selection(), None);
			// Escape may have backed out of a submenu before this outside click.
			let clicked_outside = MenuResult::from_selection(0, input.after(WM_LBUTTONDOWN, 0));
			assert!(!clicked_outside.restores_scene_focus());
			let selected = MenuResult::from_selection(3, MenuInput::Other);
			assert!(selected.restores_scene_focus());
			assert_eq!(selected.selection(), Some(3));
		}
	}
}
