//! Native right-click menu over the live Vulkan child surface.

use serde::Deserialize;
use tauri::WebviewWindow;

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
		let (sender, mut receiver) = tauri::async_runtime::channel(1);
		let parent = window.clone();
		window
			.run_on_main_thread(move || {
				let result = windows::show(&parent, client_x, client_y, &items);
				let _ = sender.try_send(result);
			})
			.map_err(|error| error.to_string())?;
		receiver
			.recv()
			.await
			.ok_or_else(|| "Scene context menu closed before returning".to_owned())?
	}
	#[cfg(not(windows))]
	{
		let _ = (client_x, client_y, items);
		Err("The native Scene context menu is only available on Windows".into())
	}
}

#[cfg(windows)]
mod windows {
	use super::*;
	use std::{cell::Cell, ptr::null};
	use windows_sys::Win32::UI::WindowsAndMessaging::{
		AppendMenuW, CreatePopupMenu, DestroyMenu, GetForegroundWindow, PostMessageW,
		TrackPopupMenuEx, HMENU, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, TPM_NONOTIFY,
		TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_NULL,
	};

	const MAX_ITEMS: usize = 128;
	const MAX_LEVELS: u8 = 4;
	const MAX_LABEL_BYTES: usize = 512;

	thread_local! { static MENU_OPEN: Cell<bool> = const { Cell::new(false) }; }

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
	) -> Result<Option<u16>, String> {
		let hwnd = window.hwnd().map_err(|error| error.to_string())?.0 as isize;
		let scale = window.scale_factor().map_err(|error| error.to_string())?;
		let origin = window.inner_position().map_err(|error| error.to_string())?;
		let size = window.inner_size().map_err(|error| error.to_string())?;
		if !(0.0..f64::from(size.width)).contains(&(client_x * scale))
			|| !(0.0..f64::from(size.height)).contains(&(client_y * scale))
		{
			return Ok(None);
		}
		// SAFETY: This runs on the Editor window's UI thread. Only open a popup over this Editor.
		if unsafe { GetForegroundWindow() } != hwnd || MENU_OPEN.get() {
			return Ok(None);
		}
		let menu = NativeMenu::build(items, &mut { MAX_ITEMS }, MAX_LEVELS)?;
		let x = origin.x.saturating_add((client_x * scale).round() as i32);
		let y = origin.y.saturating_add((client_y * scale).round() as i32);
		MENU_OPEN.set(true);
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
		MENU_OPEN.set(false);
		// Complete Win32's popup dismissal without passing its event to the Scene.
		unsafe { PostMessageW(hwnd, WM_NULL, 0, 0) };
		Ok(u16::try_from(selection).ok().filter(|id| *id != 0))
	}
}
