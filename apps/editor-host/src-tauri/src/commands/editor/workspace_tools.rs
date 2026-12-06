use super::{trusted_window, workspace, EditorState, State, WebviewWindow};
use serde::Serialize;

#[derive(Serialize)]
pub struct EditHistory {
	pub revision: u64,
	pub cursor: usize,
	pub entries: Vec<(String, String)>,
}

#[tauri::command]
pub async fn editor_edit_history(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	workspace_generation: u64,
) -> Result<EditHistory, String> {
	trusted_window(&window)?;
	workspace(state, false, None, move |w| {
		if w.generation != workspace_generation {
			return Err("The project changed. Reopen History.".into());
		}
		let session = w.backend.session();
		let (cursor, entries) = session.edit_history();
		Ok(EditHistory {
			revision: session.revision(),
			cursor,
			entries: entries
				.into_iter()
				.map(|(scene, label)| (scene.to_owned(), label.to_owned()))
				.collect(),
		})
	})
	.await
}

#[tauri::command]
pub fn editor_memory_bytes(window: WebviewWindow) -> Result<Option<u64>, String> {
	trusted_window(&window)?;
	Ok(working_set())
}

#[cfg(not(windows))]
fn working_set() -> Option<u64> {
	None
}

#[cfg(windows)]
fn working_set() -> Option<u64> {
	use windows_sys::Win32::System::{
		ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
		Threading::GetCurrentProcess,
	};
	let mut counters = std::mem::MaybeUninit::<PROCESS_MEMORY_COUNTERS>::uninit();
	let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
	// SAFETY: The pseudo-handle belongs to this process. Windows fills the full sized
	// output buffer on success and we only read it in that case.
	unsafe {
		(K32GetProcessMemoryInfo(GetCurrentProcess(), counters.as_mut_ptr(), size) != 0)
			.then(|| counters.assume_init().WorkingSetSize as u64)
	}
}
