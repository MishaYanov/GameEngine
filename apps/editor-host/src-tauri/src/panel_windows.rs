use crate::commands::editor::trusted_window;
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::ipc::Invoke;
use tauri::webview::NewWindowResponse;
use tauri::{App, AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, Wry};

const PREFIX: &str = "editor-panel-";
const MAX_PANELS: usize = 3;
static NEXT_PANEL: AtomicU64 = AtomicU64::new(0);

// Only the original Angular application owns a workspace and can dispatch host
// commands. A panel carries DOM nodes and their original main-window listeners.
pub fn main_only(
	handler: impl Fn(Invoke<Wry>) -> bool + Send + Sync + 'static,
) -> impl Fn(Invoke<Wry>) -> bool + Send + Sync + 'static {
	move |invoke| {
		if invoke.message.webview_ref().label() != "main" {
			invoke
				.resolver
				.reject("Commands require the main editor window");
			return true;
		}
		handler(invoke)
	}
}

pub fn create_main(app: &App) -> Result<WebviewWindow, Box<dyn std::error::Error>> {
	let config = app
		.config()
		.app
		.windows
		.iter()
		.find(|window| window.label == "main")
		.ok_or("Missing main editor window configuration")?;
	let handle = app.handle().clone();
	Ok(WebviewWindowBuilder::from_config(app, config)?
		.on_new_window(move |url, features| {
			if !panel_url(url.as_str())
				|| !handle
					.get_webview_window("main")
					.is_some_and(|parent| trusted_window(&parent).is_ok())
			{
				return NewWindowResponse::Deny;
			}
			if handle
				.webview_windows()
				.keys()
				.filter(|name| name.starts_with(PREFIX))
				.count() >= MAX_PANELS
			{
				return NewWindowResponse::Deny;
			}
			// A delayed close receipt must never destroy a newly opened replacement.
			let label = format!("{PREFIX}{}", NEXT_PANEL.fetch_add(1, Ordering::Relaxed));
			let result = WebviewWindowBuilder::new(&handle, label, WebviewUrl::External(url))
				.window_features(features)
				.initialization_script(include_str!("panel_window.js"))
				.title("Game Engine")
				.min_inner_size(300., 300.)
				.disable_drag_drop_handler()
				.on_navigation(|url| panel_url(url.as_str()))
				.on_new_window(|_, _| NewWindowResponse::Deny)
				.on_document_title_changed(|window, title| {
					let _ = window.set_title(&title);
				})
				.build();
			match result {
				Ok(window) => NewWindowResponse::Create { window },
				Err(error) => {
					engine_logger::error!("Unable to open editor panel: {error}");
					NewWindowResponse::Deny
				}
			}
		})
		.build()?)
}

fn panel_url(url: &str) -> bool {
	url == "about:blank"
}

pub fn close(app: &AppHandle, label: &str) -> Result<(), String> {
	if !label.starts_with(PREFIX) {
		return Err("Expected a detached panel window".into());
	}
	if let Some(window) = app.get_webview_window(label) {
		window.destroy().map_err(|error| error.to_string())?;
	}
	Ok(())
}

pub fn close_all(app: &AppHandle) {
	for (label, window) in app.webview_windows() {
		if label.starts_with(PREFIX) {
			let _ = window.destroy();
		}
	}
}

#[cfg(test)]
#[path = "../tests/unit/panel_windows.rs"]
mod tests;
