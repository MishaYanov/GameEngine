//! Compile one explicit script draft without saving it or starting Play.

use super::{
	Arc, AssetId, EditorState, EditorWorkspace, Mutex, PathBuf, Serialize, State, WebviewWindow,
	check_asset_generation, project_assets, trusted_window,
};
use runtime::{
	asset_catalog::{AssetKind, PersistentAsset},
	components::MAX_RUST_SCRIPT_BYTES,
};
use std::{
	sync::atomic::{AtomicBool, Ordering},
	time::Instant,
};

static CHECK_RUNNING: AtomicBool = AtomicBool::new(false);

#[derive(Serialize)]
pub struct RustScriptCheckDto {
	elapsed_ms: u64,
	wasm_bytes: usize,
}

struct CheckPermit;

impl CheckPermit {
	fn acquire() -> Result<Self, String> {
		CHECK_RUNNING
			.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
			.map_err(|_| "A Rust script check is already running")?;
		Ok(Self)
	}
}

impl Drop for CheckPermit {
	fn drop(&mut self) {
		CHECK_RUNNING.store(false, Ordering::Release);
	}
}

#[tauri::command]
pub async fn editor_check_rust_script(
	window: WebviewWindow,
	state: State<'_, EditorState>,
	destination_path: String,
	source: String,
	expected_revision: u64,
	expected_generation: u64,
) -> Result<RustScriptCheckDto, String> {
	trusted_window(&window)?;
	if source.len() > MAX_RUST_SCRIPT_BYTES {
		return Err("Rust script drafts must fit within 64 KiB".into());
	}
	let permit = CheckPermit::acquire()?;
	let shared = Arc::clone(&state.editor);
	tauri::async_runtime::spawn_blocking(move || {
		let _permit = permit;
		trusted_window(&window)?;
		let root = scoped_asset_root(&shared, expected_revision, expected_generation)?;
		project_assets::asset_path(&root, &destination_path, false)?;
		let draft = PersistentAsset {
			id: AssetId::generate(),
			path: destination_path,
			kind: AssetKind::RustScript,
			aliases: Vec::new(),
			revision: 1,
			fingerprint: project_assets::fingerprint(source.as_bytes()),
			bytes: source.len() as u64,
			source_path: None,
			meshes: Vec::new(),
			dependencies: Vec::new(),
		};
		scoped_asset_root(&shared, expected_revision, expected_generation)?;
		let started = Instant::now();
		let validation = gameplay_catalog::project_scripts::check_draft(&draft, &source);
		let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
		trusted_window(&window)?;
		scoped_asset_root(&shared, expected_revision, expected_generation)?;
		Ok(RustScriptCheckDto {
			elapsed_ms,
			wasm_bytes: validation?,
		})
	})
	.await
	.map_err(|error| format!("Rust script check worker failed: {error}"))?
}

fn scoped_asset_root(
	shared: &Mutex<Option<EditorWorkspace>>,
	expected_revision: u64,
	expected_generation: u64,
) -> Result<PathBuf, String> {
	let slot = shared.lock().map_err(|_| "Editor state lock failed")?;
	let workspace = slot
		.as_ref()
		.ok_or("Open a project before checking a script")?;
	check_asset_generation(workspace, expected_generation)?;
	workspace.check_revision(expected_revision)?;
	let session = workspace.backend.session();
	if session.is_playing() || session.has_transaction() {
		return Err("Stop Play and finish the current edit before checking a script".into());
	}
	Ok(workspace.asset_root.clone())
}
