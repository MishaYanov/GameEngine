use super::*;
use std::cell::Cell;
use windows_sys::Win32::{
	Foundation::{POINT, RECT},
	Graphics::Gdi::{CombineRgn, CreateRectRgn, DeleteObject, SetWindowRgn, HRGN, RGN_DIFF},
	UI::{
		Input::KeyboardAndMouse::{GetAsyncKeyState, MapVirtualKeyW, MAPVK_VSC_TO_VK_EX},
		WindowsAndMessaging::{
			ClipCursor, GetClipCursor, GetCursorPos, GetSystemMetrics, GetWindowRect,
			WindowFromPoint, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
			SM_YVIRTUALSCREEN, WM_CAPTURECHANGED, WM_LBUTTONUP, WM_MBUTTONUP, WM_RBUTTONUP,
			WM_XBUTTONUP,
		},
	},
};
use winit::platform::scancode::PhysicalKeyExtScancode;

fn window_handle(window: &Window) -> Result<HWND, String> {
	let handle = window.window_handle().map_err(|error| error.to_string())?;
	let RawWindowHandle::Win32(handle) = handle.as_raw() else {
		return Err("Native viewport window has no Win32 handle".into());
	};
	Ok(handle.hwnd.get())
}

fn show_viewport_window(window: &Window) -> Result<(), String> {
	let hwnd = window_handle(window)?;
	window.set_visible(true);
	// Win32 creates child windows below existing siblings. Wry's windowed
	// WebView2 fills the same parent, so showing the viewport is insufficient.
	// SAFETY: The worker owns the live child HWND on this thread.
	let positioned = unsafe {
		SetWindowPos(
			hwnd,
			HWND_TOP,
			0,
			0,
			0,
			0,
			SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
		)
	};
	if positioned == 0 {
		return Err(format!(
			"Could not show the Vulkan viewport above the editor WebView: {}",
			std::io::Error::last_os_error()
		));
	}
	Ok(())
}

/// Owns a GDI region until SetWindowRgn transfers it to the OS.
struct WindowRegion(HRGN);

impl WindowRegion {
	fn from_rect([left, top, right, bottom]: [i32; 4]) -> Result<Self, String> {
		// SAFETY: Pixel bounds are confined to the validated child window.
		let region = unsafe { CreateRectRgn(left, top, right, bottom) };
		if region == 0 {
			return Err("Could not allocate a native viewport clipping region".into());
		}
		Ok(Self(region))
	}
}

impl Drop for WindowRegion {
	fn drop(&mut self) {
		// SAFETY: A nonzero handle belongs solely to this wrapper.
		if self.0 != 0 {
			unsafe { DeleteObject(self.0) };
		}
	}
}

fn apply_popover_clip(
	window: &Window,
	bounds: &ViewportBoundsDto,
	dpi: f64,
	[width, height]: [u32; 2],
	previously_clipped: bool,
) -> Result<bool, String> {
	let hwnd = window_handle(window)?;
	let extent = [width as i32, height as i32];
	let origin = [(bounds.x * dpi).round(), (bounds.y * dpi).round()];
	let mut clip = None;
	if let Some(popover) = &bounds.popover {
		for rect in &popover.rectangles {
			let left = ((bounds.x + rect.x) * dpi).floor() - origin[0];
			let top = ((bounds.y + rect.y) * dpi).floor() - origin[1];
			let right = ((bounds.x + rect.x + rect.width) * dpi).ceil() - origin[0];
			let bottom = ((bounds.y + rect.y + rect.height) * dpi).ceil() - origin[1];
			let [left, top, right, bottom] = [left, top, right, bottom].map(|edge| edge as i32);
			let [left, right] = [left.clamp(0, extent[0]), right.clamp(0, extent[0])];
			let [top, bottom] = [top.clamp(0, extent[1]), bottom.clamp(0, extent[1])];
			if left >= right || top >= bottom {
				continue;
			}
			let region = match &clip {
				Some(region) => region,
				None => clip.insert(WindowRegion::from_rect([0, 0, extent[0], extent[1]])?),
			};
			let hole = WindowRegion::from_rect([left, top, right, bottom])?;
			// SAFETY: CombineRgn permits the destination to alias the first source.
			if unsafe { CombineRgn(region.0, region.0, hole.0, RGN_DIFF) } == 0 {
				return Err("Could not combine the native viewport dropdown clip".into());
			}
		}
	}
	let handle = clip.as_ref().map_or(0, |region| region.0);
	if handle != 0 || previously_clipped {
		// SAFETY: This worker owns the window. On success Windows takes ownership
		// of the region. A null handle removes the previous clipping region.
		if unsafe { SetWindowRgn(hwnd, handle, 1) } == 0 {
			return Err("Could not apply the native viewport dropdown clip".into());
		}
		if let Some(region) = clip.as_mut() {
			region.0 = 0;
		}
	}
	Ok(handle != 0)
}

/// A one-pixel Win32 clip belonging to the focused Game viewport child.
pub(super) struct GameCursorClip {
	hwnd: HWND,
	rect: RECT,
}

impl GameCursorClip {
	pub(super) fn acquire(parent: HWND, window: &Window) -> Result<Self, String> {
		let hwnd = window_handle(window)?;
		let mut bounds = RECT {
			left: 0,
			top: 0,
			right: 0,
			bottom: 0,
		};
		// SAFETY: The worker owns this live child HWND and the output RECT.
		if unsafe { GetWindowRect(hwnd, &mut bounds) } == 0 {
			return Err(std::io::Error::last_os_error().to_string());
		}
		if bounds.left >= bounds.right || bounds.top >= bounds.bottom {
			return Err("Game viewport has no screen area".into());
		}

		let mut point = POINT { x: 0, y: 0 };
		// SAFETY: Read the position on the input desktop into a valid POINT.
		let cursor_is_over_child =
			unsafe { GetCursorPos(&mut point) != 0 && WindowFromPoint(point) == hwnd };
		if !cursor_is_over_child {
			// The child is undecorated. Its center stays inside the rendered
			// Game content even when the aspect ratio adds letterboxing.
			point = POINT {
				x: bounds.left.midpoint(bounds.right),
				y: bounds.top.midpoint(bounds.bottom),
			};
		}

		// SAFETY: Read-only queries on the worker's DPI-aware thread.
		let desktop = unsafe {
			let left = GetSystemMetrics(SM_XVIRTUALSCREEN);
			let top = GetSystemMetrics(SM_YVIRTUALSCREEN);
			RECT {
				left,
				top,
				right: left + GetSystemMetrics(SM_CXVIRTUALSCREEN),
				bottom: top + GetSystemMetrics(SM_CYVIRTUALSCREEN),
			}
		};
		let baseline = cursor_clip().map_err(|error| error.to_string())?;
		if !same_rect(&baseline, &desktop) {
			return Err("The cursor is already confined".into());
		}

		// Winit compares the captured HWND with GetActiveWindow(), which
		// reports a top-level HWND. The embedded WS_CHILD owns GetFocus().
		// SAFETY: The worker owns the child and checks the foreground and
		// the topmost window at the lock point before touching the OS clip.
		if unsafe {
			GetForegroundWindow() != parent || GetFocus() != hwnd || WindowFromPoint(point) != hwnd
		} || point.x < bounds.left
			|| point.x >= bounds.right
			|| point.y < bounds.top
			|| point.y >= bounds.bottom
			|| point.x < desktop.left
			|| point.x >= desktop.right
			|| point.y < desktop.top
			|| point.y >= desktop.bottom
		{
			return Err("The Game viewport does not own the cursor point".into());
		}

		let rect = RECT {
			left: point.x,
			top: point.y,
			right: point.x + 1,
			bottom: point.y + 1,
		};
		// SAFETY: The rectangle is a nonempty, validated screen-pixel area.
		if unsafe { ClipCursor(&rect) } == 0 {
			return Err(std::io::Error::last_os_error().to_string());
		}
		Ok(Self { hwnd, rect })
	}

	pub(super) fn is_current(&self) -> bool {
		let point = POINT {
			x: self.rect.left,
			y: self.rect.top,
		};
		// SAFETY: Read-only check that the clip point still lies on the child.
		let point_owned = unsafe { WindowFromPoint(point) == self.hwnd };
		point_owned && cursor_clip().is_ok_and(|current| same_rect(&current, &self.rect))
	}
}

impl Drop for GameCursorClip {
	fn drop(&mut self) {
		// The cursor clip is shared by the desktop. Leave any later
		// restriction installed by another owner alone.
		if cursor_clip().is_ok_and(|current| same_rect(&current, &self.rect)) {
			// SAFETY: Passing NULL removes this still-current restriction.
			if unsafe { ClipCursor(std::ptr::null()) } == 0 {
				let error = std::io::Error::last_os_error();
				engine_logger::warn!(target: "editor_viewport", "Could not release the Game camera cursor: {error}");
			}
		}
	}
}

fn cursor_clip() -> Result<RECT, std::io::Error> {
	let mut rect = RECT {
		left: 0,
		top: 0,
		right: 0,
		bottom: 0,
	};
	// SAFETY: The OS writes the current clip into this valid RECT.
	if unsafe { GetClipCursor(&mut rect) } == 0 {
		return Err(std::io::Error::last_os_error());
	}
	Ok(rect)
}

fn same_rect(a: &RECT, b: &RECT) -> bool {
	[a.left, a.top, a.right, a.bottom] == [b.left, b.top, b.right, b.bottom]
}

pub(super) struct NativeInputHook {
	hwnd: HWND,
	_state: Box<NativeInputHookState>,
}

struct NativeInputHookState {
	control: Arc<Control>,
	button_up: Cell<bool>,
}

impl NativeInputHook {
	pub(super) fn new(window: &Window, control: Arc<Control>) -> Result<Self, String> {
		Self::attach(window_handle(window)?, control)
	}

	fn attach(hwnd: HWND, control: Arc<Control>) -> Result<Self, String> {
		let state = Box::new(NativeInputHookState {
			control,
			button_up: Cell::new(false),
		});
		// SAFETY: Installed on the child owner thread. The pointer stays valid
		// until this guard removes the hook and drops its boxed state.
		if unsafe {
			SetWindowSubclass(
				hwnd,
				Some(native_input_proc),
				0,
				&*state as *const NativeInputHookState as usize,
			)
		} == 0
		{
			return Err("Could not monitor focus and capture for the native viewport".into());
		}
		Ok(Self {
			hwnd,
			_state: state,
		})
	}
}
impl Drop for NativeInputHook {
	fn drop(&mut self) {
		// SAFETY: The worker drops its own hook on the child owner thread.
		unsafe { RemoveWindowSubclass(self.hwnd, Some(native_input_proc), 0) };
	}
}

fn pointer_capture_interrupted(hwnd: HWND, next_owner: HWND, button_up: bool) -> bool {
	next_owner != hwnd && !(next_owner == 0 && button_up)
}

unsafe extern "system" fn native_input_proc(
	hwnd: HWND,
	message: u32,
	wparam: WPARAM,
	lparam: LPARAM,
	id: usize,
	context: usize,
) -> LRESULT {
	// SAFETY: The registered hook retains this state on the child owner thread.
	let state = unsafe { &*(context as *const NativeInputHookState) };
	match message {
		WM_KILLFOCUS => {
			state
				.control
				.keyboard_blurred
				.store(true, Ordering::Release);
			state.control.wake();
		}
		WM_CAPTURECHANGED if pointer_capture_interrupted(hwnd, lparam, state.button_up.get()) => {
			state
				.control
				.pointer_capture_lost
				.store(true, Ordering::Release);
			state.control.wake();
		}
		WM_NCDESTROY => {
			// SAFETY: A destroying HWND can detach its own subclass procedure.
			unsafe { RemoveWindowSubclass(hwnd, Some(native_input_proc), id) };
		}
		_ => {}
	}
	// Winit calls ReleaseCapture during WM_*BUTTONUP, before it sends its pointer-up event.
	// The nested notification belongs to a normal release and must leave that event to commit the drag.
	let previous = matches!(
		message,
		WM_LBUTTONUP | WM_MBUTTONUP | WM_RBUTTONUP | WM_XBUTTONUP
	)
	.then(|| state.button_up.replace(true));
	// SAFETY: Forward every message through the existing subclass chain.
	let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
	if let Some(previous) = previous {
		state.button_up.set(previous);
	}
	result
}

impl Worker {
	pub(super) fn update_window_visibility(&mut self) {
		if let Some(window) = self.window.as_ref() {
			if self.active() && !self.failed {
				if self.focus_hook.is_none() {
					match NativeInputHook::new(window, Arc::clone(&self.control)) {
						Ok(hook) => self.focus_hook = Some(hook),
						Err(error) => {
							self.fail("window_input_hook", error);
							return;
						}
					}
				}
				match apply_popover_clip(
					window,
					&self.bounds,
					self.dpi,
					self.extent(),
					self.popover_clip_applied,
				) {
					Ok(applied) => self.popover_clip_applied = applied,
					Err(error) => {
						self.fail("window_popover_clip", error);
						return;
					}
				}
				if let Err(error) = show_viewport_window(window) {
					self.fail("window_z_order", error);
				}
			} else {
				window.set_visible(false);
			}
		}
	}
	pub(super) fn native_keyboard_focused(&self) -> bool {
		// SAFETY: Read-only queries for the worker's own input queue.
		self.focus_hook.as_ref().is_some_and(|hook| unsafe {
			GetForegroundWindow() == self.hwnd && GetFocus() == hook.hwnd
		})
	}
	pub(super) fn note_keyboard_focus(&mut self, focused: bool) {
		if !focused {
			self.cancel_authored_ui_input();
			self.release_game_camera();
			self.modifiers = ModifiersState::empty();
			self.pending_motion = None;
			self.pending_fly_motion = [0.0; 2];
			if let Some(navigation) = &mut self.prop_navigation {
				self.dirty |= navigation.captured();
				navigation.cancel();
				self.update_capture();
			}
		}
		if self.interaction.keyboard_focused() != focused {
			let event = if focused { "focused" } else { "blurred" };
			self.process_input(event, None, None, false, None);
			self.emit_input(event, None, None, false, None);
		}
	}
	pub(super) fn drain_native_input_loss(&mut self) {
		if self.control.keyboard_blurred.swap(false, Ordering::AcqRel) {
			self.note_keyboard_focus(false);
		}
		if !self
			.control
			.pointer_capture_lost
			.swap(false, Ordering::AcqRel)
		{
			return;
		}
		let mut cancelled = false;
		if let Some(navigation) = &mut self.prop_navigation {
			cancelled = navigation.captured();
			navigation.cancel();
		} else if let Ok(mut slot) = self.shared.lock() {
			if let Some(workspace) = slot.as_mut() {
				match self.interaction.cancel_pointer_gesture(workspace) {
					Ok(interrupted) => cancelled = interrupted,
					Err(error) => self.interaction.report(error),
				}
			}
		}
		if cancelled {
			self.pending_motion = None;
			self.pending_fly_motion = [0.0; 2];
			self.dirty = true;
			self.update_capture();
			self.publish_editor(true);
		}
	}
	pub(super) fn focus_keyboard(&mut self) {
		let Some(hook) = self.focus_hook.as_ref() else {
			return;
		};
		// SAFETY: SetFocus targets our child on its owning thread, and only
		// while the editor is the foreground window.
		if self.active()
			&& !self.failed
			&& !self.bounds.popover_blocks_input()
			&& unsafe { GetForegroundWindow() == self.hwnd }
		{
			unsafe { SetFocus(hook.hwnd) };
			self.note_keyboard_focus(self.native_keyboard_focused());
		}
	}
	pub(super) fn seed_scene_fly_keys(&mut self) {
		if !self.active()
			|| self.failed
			|| self.bounds.popover_blocks_input()
			|| !self.interaction.is_flying()
			|| !self.native_keyboard_focused()
		{
			return;
		}
		use KeyCode::{KeyA, KeyD, KeyE, KeyQ, KeyS, KeyW, ShiftLeft, ShiftRight};
		let held = [KeyW, KeyA, KeyS, KeyD, KeyQ, KeyE, ShiftLeft, ShiftRight]
			.into_iter()
			.filter(|key| {
				key.to_scancode().is_some_and(|scan| {
					// SAFETY: Read-only queries on the foreground viewport thread.
					// The sign bit describes the current key state.
					unsafe {
						let virtual_key = MapVirtualKeyW(scan, MAPVK_VSC_TO_VK_EX);
						virtual_key != 0 && GetAsyncKeyState(virtual_key as i32) < 0
					}
				})
			})
			.map(|key| format!("{key:?}"));
		self.interaction.seed_fly_keys(held);
	}

	pub(super) fn release_keyboard_focus(&mut self) {
		let was_focused = self.interaction.keyboard_focused();
		self.note_keyboard_focus(false);
		let Some(hook) = self.focus_hook.as_ref() else {
			return;
		};
		// SAFETY: Clear focus only when our own child still owns it.
		if unsafe { GetFocus() } != hook.hwnd {
			return;
		}
		unsafe { SetFocus(0) };
		if !was_focused {
			// Escape already updated interaction state before releasing the HWND.
			self.emit_input("blurred", None, None, false, None);
		}
		let parent = self.parent.clone();
		let hwnd = self.hwnd;
		let _ = self.parent.run_on_main_thread(move || {
			// An intervening click or dialog owns its own focus. Wry's
			// programmatic WebView focus restores the prior HTML element.
			let (foreground, focused) = unsafe { (GetForegroundWindow(), GetFocus()) };
			if foreground == hwnd && (focused == 0 || focused == hwnd) {
				let _ = parent.as_ref().set_focus();
			}
		});
	}
	pub(super) fn refresh_game_keyboard_focus(&mut self) {
		let game_active = self.interaction.game_keyboard_active();
		if game_active != self.game_keyboard_active {
			self.game_keyboard_active = game_active;
			self.game_focus_pending = game_active;
			if !game_active {
				self.release_keyboard_focus();
			}
		}
		if self.game_focus_pending
			&& self.active()
			&& !self.failed
			&& self.focus_hook.is_some()
			&& !self.bounds.popover_blocks_input()
		{
			// This is a one-shot request on entering Play/Game. Escape, blur,
			// and restoring a hidden surface must not reacquire it.
			self.game_focus_pending = false;
			self.focus_keyboard();
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use windows_sys::Win32::UI::WindowsAndMessaging::{
		CreateWindowExW, DestroyWindow, SendMessageW, HWND_MESSAGE,
	};

	struct MessageWindow(HWND);

	impl Drop for MessageWindow {
		fn drop(&mut self) {
			// SAFETY: The fixture creates and destroys its window on the test thread.
			unsafe { DestroyWindow(self.0) };
		}
	}

	unsafe extern "system" fn release_during_button_up(
		hwnd: HWND,
		message: u32,
		wparam: WPARAM,
		lparam: LPARAM,
		id: usize,
		_: usize,
	) -> LRESULT {
		if message == WM_LBUTTONUP {
			// SAFETY: Simulate the nested ReleaseCapture notification on this test window.
			unsafe { SendMessageW(hwnd, WM_CAPTURECHANGED, 0, 0) };
		} else if message == WM_NCDESTROY {
			unsafe { RemoveWindowSubclass(hwnd, Some(release_during_button_up), id) };
		}
		unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
	}

	#[test]
	fn viewport_capture_loss_ignores_only_retained_capture_and_normal_release() {
		let child = 4;
		assert!(!pointer_capture_interrupted(child, child, false));
		assert!(!pointer_capture_interrupted(child, 0, true));
		assert!(pointer_capture_interrupted(child, 0, false));
		assert!(pointer_capture_interrupted(child, 8, false));
		assert!(pointer_capture_interrupted(child, 8, true));
	}

	#[test]
	fn viewport_native_subclass_signals_unexpected_capture_loss() {
		let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
		// SAFETY: The built-in STATIC class and a message-only parent require no visible desktop window.
		let window = MessageWindow(unsafe {
			CreateWindowExW(
				0,
				class.as_ptr(),
				std::ptr::null(),
				0,
				0,
				0,
				0,
				0,
				HWND_MESSAGE,
				0,
				0,
				std::ptr::null(),
			)
		});
		assert_ne!(window.0, 0);
		assert_ne!(
			unsafe { SetWindowSubclass(window.0, Some(release_during_button_up), 0, 0) },
			0
		);
		let control = Arc::new(
			Control::new(
				ViewportBoundsDto {
					x: 0.0,
					y: 0.0,
					width: 1.0,
					height: 1.0,
					visible: false,
					popover: None,
				},
				1.0,
			)
			.unwrap(),
		);
		let _hook = NativeInputHook::attach(window.0, Arc::clone(&control)).unwrap();
		// SAFETY: Send synchronous messages to this fixture's own inert window.
		unsafe { SendMessageW(window.0, WM_LBUTTONUP, 0, 0) };
		assert!(!control.pointer_capture_lost.load(Ordering::Acquire));
		unsafe { SendMessageW(window.0, WM_CAPTURECHANGED, 0, 0) };
		assert!(control.pointer_capture_lost.load(Ordering::Acquire));
	}
}
