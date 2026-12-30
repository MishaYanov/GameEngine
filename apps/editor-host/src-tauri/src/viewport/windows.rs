use super::*;

mod draw;
mod edit_region_preview;
mod game_ui;
mod mailbox;
mod native_window;
mod play;
mod prop_preview;
mod world_regions;

use crate::viewport_interaction::{GameCameraCapture, ViewportInteraction};
use bridge::editor::{
	ViewportContextMenuDto, ViewportInputDto, ViewportModifiersDto, ViewportSceneLoadDto,
	ViewportSceneLoadStage,
};
use bridge::viewport::ViewportShading;
pub(super) use mailbox::Control;
use native_window::{GameCursorClip, NativeInputHook};
use raw_window_handle::{HasWindowHandle, RawWindowHandle, Win32WindowHandle};
use renderer::{vulkan::CameraUniform, DrawStatus, EditorShadingMode, WindowRenderer};
use runtime::camera_input::{
	normalize_mouse, normalize_wheel, CameraInputPreferences, CameraIntent, WheelSample,
};
use runtime::scene_load_timing::{Outcome as LoadOutcome, SceneLoadTiming, Scope as LoadScope};
use runtime::{
	assets::AssetManager, scene::Scene, scene_catalog::SceneId, scene_editor::PreparedScene,
	scene_io, Camera, GameContentRect,
};
use std::{
	collections::VecDeque,
	mem::ManuallyDrop,
	num::NonZeroIsize,
	path::PathBuf,
	sync::atomic::{AtomicBool, Ordering},
	thread::JoinHandle,
	time::{Duration, Instant},
};
use tauri::Emitter;
use windows_sys::Win32::{
	Foundation::{HWND, LPARAM, LRESULT, WPARAM},
	UI::{
		Input::KeyboardAndMouse::{GetFocus, SetFocus},
		Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
		WindowsAndMessaging::{
			GetForegroundWindow, SetWindowPos, HWND_TOP, SWP_NOACTIVATE, SWP_NOMOVE,
			SWP_NOOWNERZORDER, SWP_NOSIZE, WM_KILLFOCUS, WM_NCDESTROY,
		},
	},
};
use winit::{
	application::ApplicationHandler,
	dpi::{PhysicalPosition, PhysicalSize},
	event::{DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent},
	event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
	keyboard::{KeyCode, ModifiersState, PhysicalKey},
	platform::windows::EventLoopBuilderExtWindows,
	window::{CursorGrabMode, Window, WindowId},
};

const FRAME: Duration = Duration::from_nanos(16_666_667);
const EDITOR_STATE_INTERVAL: Duration = Duration::from_millis(50);
const SCENE_LOAD_INTERVAL: Duration = Duration::from_millis(75);
const STATUS_INTERVAL: Duration = Duration::from_millis(500);

fn scene_camera_frame_period(refresh_millihertz: Option<u32>) -> Duration {
	refresh_millihertz
		.filter(|&refresh| refresh > 60_000)
		.map_or(FRAME, |refresh| {
			Duration::from_secs_f64(1000.0 / f64::from(refresh))
		})
}

fn scene_camera_step(
	last_step: &mut Option<Instant>,
	now: Instant,
	moving: bool,
	frame_period: Duration,
) -> Option<Duration> {
	if !moving {
		*last_step = None;
		return None;
	}
	// A tap that starts and ends within one event batch still gets a camera step.
	let elapsed = last_step.map_or(frame_period, |last| now.duration_since(last));
	if elapsed < frame_period {
		return None;
	}
	*last_step = Some(now);
	Some(elapsed)
}

fn pending_editor_publication(
	current_revision: u64,
	published_revision: u64,
	last_emit: Instant,
) -> Option<Instant> {
	(current_revision != published_revision).then_some(last_emit + EDITOR_STATE_INTERVAL)
}
struct ActionRequest {
	action: ViewportActionDto,
	workspace_generation: u64,
	reply: mpsc::SyncSender<Result<ViewportEditorStateDto, String>>,
	deadline: Instant,
}
impl ActionRequest {
	fn validate_context(&self, workspace_generation: u64, now: Instant) -> Result<(), String> {
		if now > self.deadline {
			return Err("Viewport action expired before it could be applied".into());
		}
		if self.workspace_generation != workspace_generation {
			return Err("Viewport action belongs to a different open project; retry in the current workspace".into());
		}
		Ok(())
	}
}

/// Both checks run under the workspace lock, including after GPU preparation.
/// Obsolete automatic transitions are discarded; an explicit restart must fail visibly.
#[derive(Clone, Copy)]
enum PlayInstall<'a> {
	Transition {
		generation: u64,
		target: &'a SceneId,
		attempt_id: Option<u64>,
		run_id: &'a str,
		scene_generation: u64,
	},
	Restart(&'a ActionRequest),
}
impl PlayInstall<'_> {
	fn validate(&self, workspace: &EditorWorkspace, now: Instant) -> Result<bool, String> {
		match self {
			Self::Transition {
				generation,
				target,
				attempt_id,
				run_id,
				scene_generation,
			} => Ok(workspace.generation == *generation
				&& workspace.backend.pending_play_scene() == Some(*target)
				&& workspace
					.backend
					.pending_scene_transition()
					.map(|attempt| attempt.id())
					== *attempt_id
				&& workspace
					.backend
					.session()
					.owns_play_scene(run_id, *scene_generation)),
			Self::Restart(request) => {
				request.validate_context(workspace.generation, now)?;
				let ViewportActionDto::RestartRun {
					run_id,
					expected_revision,
				} = &request.action
				else {
					return Err("Expected a Restart Run request".into());
				};
				workspace
					.backend
					.validate_restart_play(run_id, *expected_revision)
					.map_err(|error| error.to_string())?;
				Ok(true)
			}
		}
	}
}
#[cfg(test)]
#[path = "../../tests/unit/viewport/windows/action_context_tests.rs"]
mod action_context_tests;

#[cfg(test)]
#[path = "../../tests/unit/viewport/windows/scene_camera_tests.rs"]
mod scene_camera_tests;

#[derive(Clone, Copy)]
struct Wake;

pub(super) struct Running {
	pub(super) control: Arc<Control>,
	pub(super) worker: JoinHandle<()>,
	pub(super) parent: tauri::WebviewWindow,
}
impl Running {
	pub(super) fn join(self) {
		let Self { worker, parent, .. } = self;
		let _ = worker.join();
		drop(parent);
	}
}

pub(super) fn spawn(
	hwnd: isize,
	parent: tauri::WebviewWindow,
	shared: Workspace,
	control: Arc<Control>,
	status: Arc<Mutex<ViewportStatusDto>>,
	editor_state: Arc<Mutex<ViewportEditorStateDto>>,
) -> Result<JoinHandle<()>, String> {
	std::thread::Builder::new()
		.name("editor-vulkan-viewport".into())
		.spawn(move || {
			let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
				let mut builder = EventLoop::<Wake>::with_user_event();
				builder.with_any_thread(true);
				let event_loop = builder.build().map_err(|error| error.to_string())?;
				*control
					.proxy
					.lock()
					.map_err(|_| "Viewport proxy lock is poisoned")? =
					Some(event_loop.create_proxy());
				let mut app = Worker::new(
					hwnd,
					parent,
					shared,
					Arc::clone(&control),
					Arc::clone(&status),
					editor_state,
				);
				event_loop
					.run_app(&mut app)
					.map_err(|error| error.to_string())
			}));
			let result = match result {
				Ok(result) => {
					if result.is_err() {
						engine_logger::error!(target: "editor_viewport", "Viewport worker failed: operation=event_loop");
					}
					result
				}
				// The process panic hook already owns the ERROR record.
				Err(_) => Err("Embedded viewport worker panicked".into()),
			};
			if let Ok(mut current) = status.lock() {
				current.attached = false;
				current.visible = false;
				if let Err(error) = result {
					current.error = Some(error);
				}
			}
			if let Ok(mut proxy) = control.proxy.lock() {
				*proxy = None;
			}
			control.cancel_asset_changes();
		})
		.map_err(|error| {
			engine_logger::error!(target: "editor_viewport", "Viewport worker failed: operation=thread_start");
			format!("Failed to start embedded viewport worker: {error}")
		})
}

// Order matters: uploaded models/assets retire before the renderer/device.
struct GpuState {
	scene: Scene,
	world_detail: runtime::scene::WorldViewDetailState,
	project_visibility: runtime::visibility::VisibilitySettings,
	prop_preview: Option<prop_preview::PropGpuPreview>,
	edit_regions: Option<edit_region_preview::EditRegionPreview>,
	particle_draw: Option<runtime::particle_draw::ParticleDraw>,
	authored_ui: runtime::game_ui::GameUi,
	#[cfg(feature = "native-examples")]
	helmet_overlay: Option<native_game_examples::presentation::HelmetOverlay>,
	assets: ManuallyDrop<AssetManager>,
	renderer: WindowRenderer,
	asset_root: PathBuf,
	revision: u64,
	generation: u64,
	change_cursor: u64,
	assets_invalidated: bool,
	environment_profile_active: bool,
}

struct RenderPacket {
	surface_weather: runtime::editor::SurfaceWeather,
	exposure_key: u64,
	exposure_world_changed: bool,
	environment_profile: Option<runtime::environment_profile::RuntimeEnvironment>,
	warmed: crate::editor::scene_warming::WarmClaim,
	warm_requested: bool,
	warming: crate::editor::scene_warming::WarmingContext,
	animations: Option<runtime::animation::AnimationBank>,
	materials: Option<std::sync::Arc<runtime::material::MaterialSnapshot>>,
	animation_preview: Option<(runtime::EntityKey, Arc<runtime::animation::AnimationPose>)>,
	particle_preview: Option<Arc<()>>,
	document: Option<Arc<runtime::SceneData>>,
	game_camera: Option<Camera>,
	authored_ui: Option<game_ui::UiFrame>,
	#[cfg(feature = "native-examples")]
	visor_amount: Option<f32>,
	editor_shading: Option<EditorShadingMode>,
	selected_mesh: Option<runtime::EntityKey>,
	marked_entities: Vec<runtime::EntityKey>,
	protected_entities: Vec<runtime::EntityKey>,
	revision: u64,
	generation: u64,
	scene_id: Option<runtime::scene_catalog::SceneId>,
	switch_clock: Option<(u64, Instant, Instant)>,
	change_cursor: u64,
	asset_root: PathBuf,
	lights_changed: bool,
}

fn editor_shading_mode(shading: ViewportShading, slope_limit: u8) -> EditorShadingMode {
	match shading {
		ViewportShading::Lit => EditorShadingMode::Lit,
		ViewportShading::Unlit => EditorShadingMode::Unlit,
		ViewportShading::Wireframe => EditorShadingMode::Wireframe,
		ViewportShading::Normals => EditorShadingMode::Normals,
		ViewportShading::Slope => EditorShadingMode::Slope(slope_limit),
		ViewportShading::Lighting => EditorShadingMode::Lighting,
		ViewportShading::Complexity => EditorShadingMode::Complexity,
		ViewportShading::Overdraw => EditorShadingMode::Overdraw,
	}
}

fn publish_scene_load(
	parent: &tauri::WebviewWindow,
	control: &Control,
	shared: &Mutex<ViewportStatusDto>,
	progress: ViewportSceneLoadDto,
) {
	let event = shared.lock().ok().and_then(|mut status| {
		if !status.attached || status.scene_load.as_ref() == Some(&progress) {
			return None;
		}
		status.scene_load = Some(progress);
		Some(status.clone())
	});
	if let Some(event) = event {
		let _ = parent.emit("editor://viewport-status", control.requested_status(event));
	}
}

/// Refresh readiness without announcing another load on ordinary authored edits.
fn advance_presented_revision(
	status: &mut ViewportStatusDto,
	generation: u64,
	scene_id: Option<&runtime::scene_catalog::SceneId>,
	revision: u64,
) -> bool {
	let Some(progress) = status.scene_load.as_mut() else {
		return false;
	};
	if progress.stage != ViewportSceneLoadStage::Presented
		|| progress.workspace_generation != generation
		|| scene_id != Some(&progress.scene_id)
		|| revision <= progress.scene_revision
	{
		return false;
	}
	progress.scene_revision = revision;
	true
}
impl Drop for GpuState {
	fn drop(&mut self) {
		// This is the only path that takes the asset owner. Automatic field
		// destruction cannot release it again after an uncertain GPU wait.
		let assets = unsafe { ManuallyDrop::take(&mut self.assets) };
		if self
			.renderer
			.retire_resources((
				std::mem::take(&mut self.scene),
				self.prop_preview.take(),
				self.edit_regions.take(),
				self.particle_draw.take(),
				std::mem::take(&mut self.authored_ui),
				#[cfg(feature = "native-examples")]
				self.helmet_overlay.take(),
				assets,
			))
			.is_err()
		{
			engine_logger::error!(target: "editor_viewport", "Viewport teardown failed: operation=gpu_wait_idle, generation={}", self.generation);
		}
		engine_logger::debug!(target: "editor_viewport", "Viewport GPU state retired: generation={}", self.generation);
	}
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct AuthoredLoadKey {
	generation: u64,
	revision: u64,
	scene_id: SceneId,
}

impl AuthoredLoadKey {
	fn matches(&self, workspace: &EditorWorkspace) -> bool {
		let session = workspace.backend.session();
		workspace.generation == self.generation
			&& session.scene_revision() == self.revision
			&& session.active_scene_id() == &self.scene_id
			&& !session.is_playing()
	}
}

struct AuthoredLoad {
	key: AuthoredLoadKey,
	timing: SceneLoadTiming,
	warming: Option<(
		crate::editor::scene_warming::WarmingContext,
		bridge::viewport::WarmingSessionRowDto,
	)>,
}

struct NativeGameCameraCapture {
	clip: GameCursorClip,
	camera: GameCameraCapture,
}

struct Worker {
	particle_samples: Vec<runtime::particle_draw::ParticleSample>,
	scene_audio: runtime::scene_audio::NativeSceneAudio,
	warm_measurement: bool,
	authored_load: Option<AuthoredLoad>,
	last_authored_present: Option<(u64, SceneId)>,
	play_load: Option<(u64, String, u64, SceneLoadTiming)>,
	world_streaming: Option<(u64, runtime::world_streaming::WorldStreaming)>,
	region_telemetry: Option<world_regions::RegionTelemetry>,
	gpu: Option<GpuState>,
	prop_navigation: Option<prop_preview::PropNavigation>,
	focus_hook: Option<NativeInputHook>,
	popover_clip_applied: bool,
	window: Option<Arc<Window>>,
	hwnd: isize,
	parent: tauri::WebviewWindow,
	shared: Workspace,
	control: Arc<Control>,
	status: Arc<Mutex<ViewportStatusDto>>,
	editor_state: Arc<Mutex<ViewportEditorStateDto>>,
	interaction: ViewportInteraction,
	last_editor_emit: Instant,
	last_editor_revision: u64,
	game_keyboard_active: bool,
	game_focus_pending: bool,
	game_camera_capture: Option<NativeGameCameraCapture>,
	bounds: ViewportBoundsDto,
	attached: bool,
	parent_visible: bool,
	dpi: f64,
	dirty: bool,
	occluded: bool,
	failed: bool,
	last_tick: Option<Instant>,
	profile_pending_update_us: Option<u64>,
	last_camera_tick: Option<Instant>,
	scene_camera_frame: Duration,
	next_frame: Instant,
	next_exposure_frame: Option<Instant>,
	redraw_retry: Option<Instant>,
	prepared_extent: Option<[u32; 2]>,
	cursor: [f64; 2],
	cursor_inside: bool,
	modifiers: ModifiersState,
	pending_motion: Option<[f64; 2]>,
	pending_fly_motion: [f64; 2],
	last_motion: Instant,
	last_status: Instant,
	status_pending: bool,
}

impl Worker {
	fn new(
		hwnd: isize,
		parent: tauri::WebviewWindow,
		shared: Workspace,
		control: Arc<Control>,
		status: Arc<Mutex<ViewportStatusDto>>,
		editor_state: Arc<Mutex<ViewportEditorStateDto>>,
	) -> Self {
		let now = Instant::now();
		Self {
			particle_samples: Vec::new(),
			scene_audio: Default::default(),
			warm_measurement: std::env::var_os("ENGINE_EDITOR_WARM_MEASURE").as_deref()
				== Some(std::ffi::OsStr::new("1")),
			authored_load: None,
			last_authored_present: None,
			play_load: None,
			world_streaming: None,
			region_telemetry: None,
			gpu: None,
			prop_navigation: None,
			focus_hook: None,
			popover_clip_applied: false,
			window: None,
			hwnd,
			parent,
			shared,
			control,
			status,
			editor_state,
			interaction: ViewportInteraction::default(),
			last_editor_emit: now - Duration::from_secs(1),
			last_editor_revision: u64::MAX,
			game_keyboard_active: false,
			game_focus_pending: false,
			game_camera_capture: None,
			bounds: ViewportBoundsDto::default(),
			attached: false,
			parent_visible: true,
			dpi: 1.0,
			dirty: true,
			occluded: false,
			failed: false,
			last_tick: None,
			profile_pending_update_us: None,
			last_camera_tick: None,
			scene_camera_frame: FRAME,
			next_frame: now,
			next_exposure_frame: None,
			redraw_retry: None,
			prepared_extent: None,
			cursor: [0.0; 2],
			cursor_inside: false,
			modifiers: ModifiersState::empty(),
			pending_motion: None,
			pending_fly_motion: [0.0; 2],
			last_motion: now - FRAME,
			last_status: now - Duration::from_secs(1),
			status_pending: false,
		}
	}
	fn fail(&mut self, operation: &'static str, error: impl Into<String>) {
		if !self.failed {
			engine_logger::error!(target: "editor_viewport", "Viewport entered failed state: operation={operation}");
		}
		self.failed = true;
		self.release_keyboard_focus();
		self.cancel_editor();
		if let Some(window) = self.window.as_ref() {
			let _ = window.set_cursor_grab(CursorGrabMode::None);
		}
		if let Some(window) = self.window.as_ref() {
			window.set_visible(false);
		}
		self.dirty = false;
		self.last_tick = None;
		self.prepared_extent = None;
		self.last_status = Instant::now() - Duration::from_secs(1);
		if let Ok(mut status) = self.status.lock() {
			status.error = Some(error.into());
			status.visible = false;
			status.width = 0;
			status.height = 0;
		}
	}
	fn active(&self) -> bool {
		self.attached
			&& self.parent_visible
			&& self.bounds.visible
			&& self.bounds.width > 0.0
			&& self.bounds.height > 0.0
			&& !self.occluded
	}
	fn advance_scene_camera(&mut self, now: Instant) -> bool {
		let moving = self.interaction.needs_camera_tick()
			&& self.active()
			&& !self.failed
			&& !self.bounds.popover_blocks_input()
			&& self.native_keyboard_focused();
		let Some(elapsed) = scene_camera_step(
			&mut self.last_camera_tick,
			now,
			moving,
			self.scene_camera_frame,
		) else {
			return false;
		};
		self.interaction.camera_tick(elapsed.as_secs_f32());
		self.dirty = true;
		true
	}
	fn request_dirty_redraw(&mut self, now: Instant) {
		if self.dirty
			&& self.active()
			&& !self.failed
			&& self.redraw_retry.is_none_or(|deadline| now >= deadline)
		{
			self.dirty = false;
			if let Some(window) = self.window.as_ref() {
				window.request_redraw();
			}
		}
	}
	fn flush_fly_motion(&mut self) {
		let delta = std::mem::take(&mut self.pending_fly_motion);
		if delta == [0.0; 2] {
			return;
		}
		self.sync_workspace_interaction(false);
		if self.interaction.is_flying() && self.native_keyboard_focused() {
			self.interaction.look_from_fly_motion(delta);
			self.dirty = true;
		}
	}
	fn publish_editor(&mut self, force: bool) {
		let world_gpu_asset_bytes = self.world_streaming.as_ref().and_then(|(generation, _)| {
			self.gpu
				.as_ref()
				.filter(|gpu| gpu.generation == *generation)
				.map(|gpu| gpu.assets.gpu_logical_bytes() as u64)
		});
		self.interaction
			.update_world_gpu_asset_bytes(world_gpu_asset_bytes);
		let current = self.interaction.state();
		if let Ok(mut state) = self.editor_state.lock() {
			*state = current.clone();
		}
		let now = Instant::now();
		if current.revision != self.last_editor_revision
			&& (force || now.duration_since(self.last_editor_emit) >= EDITOR_STATE_INTERVAL)
		{
			let _ = self.parent.emit("editor://viewport-editor-state", &current);
			self.last_editor_revision = current.revision;
			self.last_editor_emit = now;
		}
		if self.interaction.take_document_changed() {
			let payload = self.shared.lock().ok().and_then(|workspace| {
				workspace.as_ref().map(|workspace| serde_json::json!({
				"workspace_generation": workspace.generation, "revision": workspace.backend.session().revision()
			}))
			});
			if let Some(payload) = payload {
				let _ = self
					.parent
					.emit("editor://viewport-document-changed", payload);
			}
		}
	}
	fn update_capture(&self) {
		if self.game_camera_capture.is_some() {
			return;
		}
		if let Some(window) = self.window.as_ref() {
			let captured = self.prop_navigation.as_ref().map_or_else(
				|| self.interaction.captured(),
				prop_preview::PropNavigation::captured,
			);
			let _ = window.set_cursor_grab(if captured {
				CursorGrabMode::Confined
			} else {
				CursorGrabMode::None
			});
		}
	}
	fn release_ended_scene_capture(&mut self, was_captured: bool) {
		if was_captured && !self.interaction.captured() {
			self.pending_fly_motion = [0.0; 2];
			self.update_capture();
		}
	}
	fn sync_workspace_interaction(&mut self, drain_imports: bool) {
		let was_captured = self.interaction.captured();
		if let Ok(mut slot) = self.shared.lock() {
			if let Some(workspace) = slot.as_mut() {
				let before = workspace.backend.session().revision();
				if let Err(error) = self.interaction.sync(workspace) {
					self.interaction.report(error);
				}
				if drain_imports {
					self.interaction.drain_imports(workspace);
				}
				self.dirty |= before != workspace.backend.session().revision();
			}
		}
		self.release_ended_scene_capture(was_captured);
	}
	fn camera_surface_focused(&self) -> bool {
		self.active()
			&& !self.failed
			&& !self.control.keyboard_blurred.load(Ordering::Acquire)
			&& self.native_keyboard_focused()
			&& self.interaction.keyboard_focused()
			&& self.interaction.game_keyboard_active()
			&& self
				.control
				.latest
				.lock()
				.is_ok_and(|latest| !latest.clear_input && !latest.stop)
	}
	/// The first click in a first-person view acquires the cursor and consumes that press.
	fn acquire_game_camera(&mut self) -> bool {
		if self.game_camera_capture.is_some() || !self.camera_surface_focused() {
			return false;
		}
		let Some(window) = self.window.as_ref() else {
			return false;
		};
		let (result, first_person) = {
			let Ok(slot) = self.shared.lock() else { return false };
			let Some(workspace) = slot.as_ref() else {
				return false;
			};
			let result = GameCameraCapture::acquire(
				&self.interaction,
				workspace,
				self.camera_surface_focused(),
				|| {
					GameCursorClip::acquire(self.hwnd, window).map_err(|error| {
						format!("Could not capture the Game camera. Click the viewport to retry: {error}")
					})
				},
			);
			(result, workspace.backend.session().first_person_state().is_some())
		};
		match result {
			Ok(Some((camera, clip))) => {
				self.pending_motion = None;
				self.game_camera_capture = Some(NativeGameCameraCapture { clip, camera });
				self.interaction.clear_error();
				window.set_cursor_visible(false);
				return first_person;
			}
			Err(message) => self.interaction.report(message),
			Ok(None) => {}
		}
		false
	}
	fn release_game_camera(&mut self) {
		let Some(NativeGameCameraCapture { clip, camera }) = self.game_camera_capture.take() else {
			return;
		};
		drop(clip);
		if let Some(window) = &self.window {
			window.set_cursor_visible(true);
		}
		let mut slot = self.shared.lock().ok();
		camera.release(
			&mut self.interaction,
			slot.as_mut().and_then(|slot| slot.as_mut()),
		);
	}
	fn refresh_game_camera(&mut self) {
		let Some(capture) = self.game_camera_capture.as_ref() else {
			return;
		};
		if !self.camera_surface_focused()
			|| !capture.clip.is_current()
			|| !self.shared.lock().is_ok_and(|slot| {
				slot.as_ref()
					.is_some_and(|workspace| !workspace.playtest_replaying() && capture.camera.accepts_input(workspace))
			}) {
			self.release_game_camera();
		}
	}
	fn submit_game_camera(&mut self, normalized: Result<CameraIntent, String>) {
		let Some(capture) = self.game_camera_capture.as_ref() else {
			return;
		};
		let intent = match normalized {
			Ok(intent) => intent,
			Err(message) => {
				self.interaction.report(message);
				return;
			}
		};
		// Run/scene are checked inside the same workspace lock as submission.
		let accepted = self.shared.lock().is_ok_and(|mut slot| {
			self.camera_surface_focused()
				&& slot
					.as_mut()
					.is_some_and(|workspace| !workspace.playtest_replaying() && capture.camera.submit(workspace, intent).is_ok())
		});
		if !accepted {
			self.release_game_camera();
		}
	}
	fn cancel_editor(&mut self) {
		if let Some(navigation) = &mut self.prop_navigation {
			self.dirty |= navigation.captured();
			navigation.cancel();
		}
		if let Ok(mut workspace) = self.shared.lock() {
			if let Some(workspace) = workspace.as_mut() {
				if let Err(error) = self.interaction.cancel(workspace) {
					self.interaction.report(error);
				}
			}
		}
		self.update_capture();
		self.publish_editor(true);
	}
	fn process_actions(&mut self) {
		let requests: Vec<_> = self
			.control
			.actions
			.lock()
			.map(|mut actions| actions.drain(..).collect())
			.unwrap_or_default();
		for request in requests {
			if Instant::now() > request.deadline {
				let _ = request.reply.send(Err(
					"Viewport action expired before it could be applied".into(),
				));
				continue;
			}
			let reply = request.reply.clone();
			let extent = self.prepared_extent.unwrap_or_else(|| self.extent());
			let result = if matches!(&request.action, ViewportActionDto::RestartRun { .. }) {
				self.restart_run(&request)
			} else if let ViewportActionDto::RetryWorldRegion { run_id, scene_id } = &request.action
			{
				self.retry_world_region(&request, run_id, scene_id)
			} else {
				self.shared
					.lock()
					.map_err(|_| "Editor document lock is poisoned".to_string())
					.and_then(|mut workspace| {
						let workspace = workspace
							.as_mut()
							.ok_or("Open a project before using viewport tools")?;
						// Waiting for the workspace lock can cross both project and
						// timeout boundaries; reject before any action can mutate it.
						request.validate_context(workspace.generation, Instant::now())?;
						if workspace.prop_preview_active()
							&& !matches!(
								request.action,
								ViewportActionDto::Cancel | ViewportActionDto::CancelPlacement
							) {
							return Err("Close the Prop preview to use Scene tools".into());
						}
						self.interaction
							.action(request.action.clone(), workspace, extent)
					})
			};
			if let Err(error) = result.as_ref() {
				// A late failure must not paint an error onto another project or a newer run.
				let current = self.shared.lock().ok().is_some_and(|shared| {
					shared.as_ref().is_some_and(|workspace| {
						workspace.generation == request.workspace_generation
							&& match &request.action {
								ViewportActionDto::RestartRun { run_id, .. } => workspace
									.backend
									.play_status()
									.is_some_and(|status| status.run_id == *run_id),
								_ => true,
							}
					})
				});
				if current {
					self.interaction.report(error.clone());
				}
			}
			self.dirty = true;
			self.refresh_game_keyboard_focus();
			self.refresh_game_camera();
			self.update_capture();
			self.publish_editor(true);
			let _ = reply.send(result.map(|()| self.interaction.state()));
		}
	}
	fn process_asset_changes(&mut self) {
		let requests: Vec<_> = self
			.control
			.asset_changes
			.lock()
			.map(|mut requests| requests.drain(..).collect())
			.unwrap_or_default();
		for request in requests {
			let reply = request.reply.clone();
			let result = self.apply_asset_change(request);
			self.dirty = true;
			let _ = reply.send(result);
		}
	}
	fn apply_asset_change(
		&mut self,
		request: crate::asset_reimport_gpu::AssetChangeRequest,
	) -> crate::asset_reimport_gpu::AssetChangeResult {
		{
			let shared = self
				.shared
				.lock()
				.map_err(|_| "Editor document lock is poisoned")?;
			let workspace = shared
				.as_ref()
				.ok_or("Open a project before changing assets")?;
			request.validate(workspace)?;
			if self.gpu.as_ref().is_some_and(|gpu| {
				gpu.generation != workspace.generation || gpu.asset_root != workspace.asset_root
			}) {
				return Err(
					"Viewport is synchronizing the current project; retry asset publication".into(),
				);
			}
		}
		let prepared = if let Some(gpu) = self.gpu.as_mut() {
			let candidate = gpu
				.assets
				.prepare_gpu_asset_with_pbr(&gpu.renderer, &request.change, &request.pbr_variants)
				.map_err(|error| error.to_string())?;
			// Dropping cache owners must not race a submitted frame. This wait
			// and all uploads run outside the authored workspace lock.
			if let Err(error) = gpu.renderer.wait_idle() {
				gpu.assets.discard_gpu_asset(candidate);
				return Err(error.to_string());
			}
			Some(candidate)
		} else {
			None
		};
		let mut prepared = prepared;
		let result = (|| {
			let mut shared = self
				.shared
				.lock()
				.map_err(|_| "Editor document lock is poisoned")?;
			let workspace = shared
				.as_mut()
				.ok_or("Open a project before changing assets")?;
			request.validate(workspace)?;
			crate::asset_reimport_gpu::publish(request.change, workspace, || {
				if let (Some(gpu), Some(candidate)) = (self.gpu.as_mut(), prepared.take()) {
					gpu.assets.promote_gpu_asset(candidate);
					gpu.assets_invalidated = true;
				}
			})
		})();
		if let (Some(gpu), Some(candidate)) = (self.gpu.as_mut(), prepared) {
			gpu.assets.discard_gpu_asset(candidate);
		}
		result
	}
	/// Map a physical window position to the actual surface pixels.
	fn raw_input_surface(&self) -> (Option<[f64; 2]>, [u32; 2]) {
		let extent = self.prepared_extent.unwrap_or([0; 2]);
		let point = self.window.as_ref().and_then(|window| {
			let size = window.inner_size();
			(size.width > 0 && size.height > 0 && !extent.contains(&0)).then(|| {
				[
					self.cursor[0] * f64::from(extent[0]) / f64::from(size.width),
					self.cursor[1] * f64::from(extent[1]) / f64::from(size.height),
				]
			})
		});
		(point, extent)
	}
	/// Map surface pixels to the same Game content rectangle used by the camera.
	fn input_surface(&self) -> (Option<[f64; 2]>, [u32; 2]) {
		let (point, extent) = self.raw_input_surface();
		if self.interaction.settings.view == bridge::viewport::ViewportView::Game
			|| self.interaction.preview_active()
		{
			if let Some(rect) = GameContentRect::fit(extent[0], extent[1]) {
				return (point.and_then(|p| rect.local_pointer(p)), rect.extent());
			}
		}
		(point, extent)
	}

	fn process_input(
		&mut self,
		kind: &str,
		button: Option<String>,
		code: Option<String>,
		repeat: bool,
		delta: Option<[f64; 2]>,
	) {
		if self.process_prop_input(kind, button.as_deref(), code.as_deref(), repeat, delta) {
			return;
		}
		let (position, extent) = self.input_surface();
		if extent.contains(&0) && !matches!(kind, "focused" | "blurred") {
			return;
		}
		// The Game pane can lose native pointer ownership before the queued
		// blur reaches the interaction controller.
		if matches!(kind, "pointer_down" | "pointer_up")
			&& self.interaction.game_keyboard_active()
			&& !self.camera_surface_focused()
		{
			return;
		}
		let was_flying = self.interaction.is_flying();
		let primary_button = match (kind, button.as_deref()) {
			("pointer_down", Some("left")) => Some(true),
			("pointer_up", Some("left")) => Some(false),
			_ => None,
		};
		let game_capture = self
			.game_camera_capture
			.as_ref()
			.filter(|_| primary_button.is_some() && self.camera_surface_focused());
		let input = ViewportInputDto {
			kind: kind.into(),
			position,
			extent,
			button,
			code,
			repeat,
			delta,
			modifiers: ViewportModifiersDto {
				shift: self.modifiers.shift_key(),
				control: self.modifiers.control_key(),
				alt: self.modifiers.alt_key(),
				super_key: self.modifiers.super_key(),
			},
		};
		let before = self.interaction.revision();
		if let Ok(mut workspace) = self.shared.lock() {
			if let Some(workspace) = workspace.as_mut() {
				let result = self.interaction.input(&input, workspace, extent, self.dpi);
				let result =
					match (result, game_capture, primary_button) {
						(Ok(()), Some(capture), Some(pressed)) => capture
							.camera
							.set_primary_button(&mut self.interaction, workspace, pressed),
						(result, _, _) => result,
					};
				if let Err(error) = result {
					let _ = self.interaction.cancel(workspace);
					self.interaction.report(error);
				}
			}
		}
		if !was_flying && self.interaction.is_flying() {
			let refresh = self
				.window
				.as_ref()
				.and_then(|window| window.current_monitor())
				.and_then(|monitor| monitor.refresh_rate_millihertz());
			self.scene_camera_frame = scene_camera_frame_period(refresh);
			// Make the first relative mouse movement eligible as soon as it arrives.
			self.last_motion = Instant::now() - self.scene_camera_frame;
			self.seed_scene_fly_keys();
		}
		self.dirty |= before != self.interaction.revision()
			|| kind == "pointer_move" && self.interaction.captured()
			|| matches!(kind, "key_down" | "key_up" | "pointer_down" | "pointer_up")
				&& self.interaction.game_keyboard_active();
		self.update_capture();
		let now = Instant::now();
		if self.advance_scene_camera(now) {
			self.request_dirty_redraw(now);
		}
		self.publish_editor(kind != "pointer_move");
		if let Some(click) = self
			.interaction
			.take_context_click()
			.filter(|_| self.active() && !self.failed)
		{
			self.release_keyboard_focus();
			let [x, y] = click.normalized;
			let event = ViewportContextMenuDto {
				workspace_generation: click.workspace_generation,
				revision: click.revision,
				scene_id: click.scene_id,
				client_x: self.bounds.x + self.bounds.width * x,
				client_y: self.bounds.y + self.bounds.height * y,
				position: click.position,
				play_position: click.play_position,
				measurement_position: click.measurement_position,
			};
			let _ = self.parent.emit("editor://viewport-context-menu", event);
		}
	}
	fn extent(&self) -> [u32; 2] {
		[
			(self.bounds.width * self.dpi).round() as u32,
			(self.bounds.height * self.dpi).round() as u32,
		]
	}
	fn apply_control(&mut self, event_loop: &ActiveEventLoop) {
		self.drain_native_input_loss();
		let values = self
			.control
			.latest
			.lock()
			.map(|mut latest| {
				let values = (
					latest.bounds.clone(),
					latest.dpi,
					latest.invalidated,
					latest.attached,
					latest.parent_visible,
					latest.clear_input,
					latest.scene_keyboard_focus.take(),
					latest.stop,
					latest.sky_refresh_generation.take(),
				);
				latest.invalidated = false;
				latest.wake_queued = false;
				latest.clear_input = false;
				values
			})
			.map_err(|_| ());
		let Ok((
			bounds,
			dpi,
			invalidated,
			attached,
			parent_visible,
			clear_input,
			scene_keyboard_focus,
			stop,
			sky_refresh_generation,
		)) = values
		else {
			self.fail("control_state", "Viewport control lock is poisoned");
			event_loop.exit();
			return;
		};
		if stop {
			event_loop.exit();
			return;
		}
		let geometry_changed = self.bounds.x != bounds.x
			|| self.bounds.y != bounds.y
			|| self.bounds.width != bounds.width
			|| self.bounds.height != bounds.height
			|| self.dpi != dpi;
		let changed = geometry_changed
			|| self.attached != attached
			|| self.parent_visible != parent_visible
			|| self.bounds.visible != bounds.visible
			|| self.bounds.popover != bounds.popover;
		let retrying = self.failed && (invalidated || changed);
		if self.attached != attached || retrying {
			self.failed = false;
			if let Ok(mut status) = self.status.lock() {
				status.error = None;
			}
		}
		self.attached = attached;
		self.parent_visible = parent_visible;
		self.bounds = bounds;
		self.dpi = dpi;
		if clear_input || !self.active() {
			self.release_keyboard_focus();
			self.clear_play_input();
			self.cancel_editor();
		}
		if geometry_changed {
			let extent = self.extent();
			if let Ok(mut workspace) = self.shared.lock() {
				if let Some(workspace) = workspace.as_mut() {
					if let Err(error) = self.interaction.geometry_changed(workspace, extent, dpi) {
						self.interaction.report(error);
					}
				}
			}
			self.update_capture();
		}
		if geometry_changed {
			if let Some(window) = &self.window {
				let [width, height] = self.extent();
				window.set_outer_position(PhysicalPosition::new(
					(self.bounds.x * dpi).round() as i32,
					(self.bounds.y * dpi).round() as i32,
				));
				let _ = window.request_inner_size(PhysicalSize::new(width.max(1), height.max(1)));
				if let Some(gpu) = self.gpu.as_mut() {
					gpu.renderer.resize(width, height);
				}
			}
		}
		// A failed child was explicitly hidden. Retrying with identical
		// bounds must show it again even when no resize is required.
		if changed || retrying {
			self.update_window_visibility();
		}
		if invalidated || changed {
			self.dirty = true;
		}
		if self.active()
			&& !self.failed
			&& sky_refresh_generation.is_some_and(|generation| {
				self.shared.lock().is_ok_and(|workspace| {
					workspace
						.as_ref()
						.is_some_and(|workspace| workspace.generation == generation)
				})
			}) {
			self.dirty |= self
				.gpu
				.as_mut()
				.is_some_and(|gpu| gpu.assets.refresh_active_sky());
		}
		if !self.active() {
			self.last_tick = None;
			self.pending_motion = None;
		}
		if !self.attached {
			self.gpu = None;
			self.prepared_extent = None;
		}
		let extent = self.prepared_extent.unwrap_or([0; 2]);
		if let Ok(mut status) = self.status.lock() {
			status.attached = self.attached;
			status.visible = self.active() && !self.failed;
			status.width = extent[0];
			status.height = extent[1];
		}
		if changed {
			self.last_status = Instant::now() - Duration::from_secs(1);
		}
		self.process_actions();
		self.process_asset_changes();
		self.refresh_game_keyboard_focus();
		if !clear_input
			&& self.interaction.settings.view == bridge::viewport::ViewportView::Scene
			&& scene_keyboard_focus.is_some_and(|(generation, scene_id)| {
				self.shared.lock().is_ok_and(|slot| {
					slot.as_ref().is_some_and(|workspace| {
						let session = workspace.backend.session();
						workspace.generation == generation
							&& session.active_scene_id() == &scene_id
							&& !session.is_playing()
							&& workspace.active_camera_preview().is_none()
							&& !workspace.prop_preview_active()
					})
				})
			}) {
			self.focus_keyboard();
		}
	}

	fn emit_input(
		&self,
		kind: &str,
		button: Option<String>,
		code: Option<String>,
		repeat: bool,
		delta: Option<[f64; 2]>,
	) {
		// Isolated Animation and Prop views keep input local to the viewport,
		// but the workspace still owns keyboard saves for their documents.
		let save_shortcut = kind == "key_down"
			&& code.as_deref() == Some("KeyS")
			&& !repeat
			&& !self.modifiers.alt_key()
			&& !self.modifiers.shift_key()
			&& (self.modifiers.control_key() != self.modifiers.super_key());
		if self.prop_navigation.is_some() && !save_shortcut {
			return;
		}
		if self.interaction.preview_active()
			&& !matches!(kind, "focused" | "blurred" | "dismiss_popover")
		{
			return;
		}
		let (position, extent) = self.input_surface();
		if self.interaction.settings.view == bridge::viewport::ViewportView::Game
			&& position.is_none()
			&& matches!(kind, "pointer_down" | "wheel_lines" | "wheel_pixels")
		{
			return;
		}
		let payload = ViewportInputDto {
			kind: kind.into(),
			position,
			extent,
			button,
			code,
			repeat,
			delta,
			modifiers: ViewportModifiersDto {
				shift: self.modifiers.shift_key(),
				control: self.modifiers.control_key(),
				alt: self.modifiers.alt_key(),
				super_key: self.modifiers.super_key(),
			},
		};
		let _ = self.parent.emit("editor://viewport-input", payload);
	}
}

impl ApplicationHandler<Wake> for Worker {
	fn resumed(&mut self, event_loop: &ActiveEventLoop) {
		if self.window.is_some() {
			return;
		}
		self.apply_control(event_loop);
		if self.control.stopping() {
			return;
		}
		let Some(hwnd) = NonZeroIsize::new(self.hwnd) else {
			self.fail("native_parent", "Invalid editor parent HWND");
			event_loop.exit();
			return;
		};
		let [width, height] = self.extent();
		// SAFETY: HWND originates from Tauri's backend; Running and Worker
		// retain parent clones until this event loop and its child exit.
		let attributes = unsafe {
			Window::default_attributes()
				.with_parent_window(Some(RawWindowHandle::Win32(Win32WindowHandle::new(hwnd))))
		}
		.with_title("Game Engine viewport")
		.with_decorations(false)
		.with_active(false)
		.with_visible(false)
		.with_inner_size(PhysicalSize::new(width.max(1), height.max(1)))
		.with_position(PhysicalPosition::new(
			(self.bounds.x * self.dpi).round() as i32,
			(self.bounds.y * self.dpi).round() as i32,
		));
		match event_loop.create_window(attributes) {
			Ok(window) => {
				self.window = Some(Arc::new(window));
				self.dirty = true;
				self.update_window_visibility();
				self.refresh_game_keyboard_focus();
			}
			Err(error) => {
				self.fail("window_create", error.to_string());
				event_loop.exit();
			}
		}
	}
	fn user_event(&mut self, event_loop: &ActiveEventLoop, _: Wake) {
		self.apply_control(event_loop);
	}
	fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
		if let DeviceEvent::MouseMotion { delta } = event {
			self.drain_native_input_loss();
			if self.game_camera_capture.is_some() {
				self.submit_game_camera(normalize_mouse(
					delta.0,
					delta.1,
					CameraInputPreferences::default(),
				));
			} else if self.interaction.is_flying()
				&& self.interaction.keyboard_focused()
				&& self.native_keyboard_focused()
			{
				self.pending_fly_motion[0] += delta.0;
				self.pending_fly_motion[1] += delta.1;
			}
		}
	}
	fn window_event(
		&mut self,
		event_loop: &ActiveEventLoop,
		window_id: WindowId,
		event: WindowEvent,
	) {
		if self
			.window
			.as_ref()
			.is_none_or(|window| window.id() != window_id)
		{
			return;
		}
		self.drain_native_input_loss();
		match event {
			WindowEvent::CloseRequested | WindowEvent::Destroyed => {
				self.cancel_editor();
				event_loop.exit();
			}
			WindowEvent::Resized(size) => {
				if let Some(gpu) = self.gpu.as_mut() {
					gpu.renderer.resize(size.width, size.height);
				}
				self.dirty = true;
			}
			WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
				if let Err(error) = Control::validate_bounds(&self.bounds, scale_factor) {
					self.fail("display_scale", error);
					if let Some(window) = self.window.as_ref() {
						window.set_visible(false);
					}
					return;
				}
				if let Ok(mut latest) = self.control.latest.lock() {
					latest.dpi = scale_factor;
					latest.invalidated = true;
				}
				self.apply_control(event_loop);
			}
			WindowEvent::Occluded(occluded) => {
				self.occluded = occluded;
				self.last_tick = None;
				self.dirty = !occluded;
				if occluded {
					self.release_keyboard_focus();
					self.clear_play_input();
					self.cancel_editor();
				}
			}
			WindowEvent::RedrawRequested => {
				if !self.failed {
					if self
						.redraw_retry
						.is_some_and(|deadline| Instant::now() < deadline)
					{
						self.dirty = true;
					} else if let Err(error) = self.draw() {
						self.fail("gpu_update", error);
					}
				}
			}
			WindowEvent::CursorMoved { position, .. } => {
				self.cursor_inside = true;
				self.cursor = [position.x, position.y];
				if (!self.interaction.is_flying() || self.interaction.tracking_context_press())
					&& self.game_camera_capture.is_none()
				{
					self.pending_motion = Some(self.cursor);
				}
			}
			WindowEvent::CursorLeft { .. } => {
				self.cursor_inside = false;
				self.pending_motion = None;
				self.process_input("pointer_leave", None, None, false, None);
				self.emit_input("pointer_leave", None, None, false, None);
			}
			WindowEvent::MouseInput { state, .. } if self.bounds.popover_blocks_input() => {
				// Outside clicks land on the native child, beyond the clipped hole. Close the
				// menu without passing this click through to Game or Scene tools.
				if state == ElementState::Pressed {
					self.emit_input("dismiss_popover", None, None, false, None);
				}
			}
			WindowEvent::MouseInput { state, button, .. } => {
				// An editor IPC command can open preview between two native events.
				// Resolve its ownership before transferring OS focus or flushing fly input.
				self.sync_workspace_interaction(false);
				if self.authored_ui_pointer(button, state) {
					return;
				}
				let button = match button {
					MouseButton::Left => "left".into(),
					MouseButton::Right => "right".into(),
					MouseButton::Middle => "middle".into(),
					MouseButton::Back => "back".into(),
					MouseButton::Forward => "forward".into(),
					MouseButton::Other(value) => format!("other:{value}"),
				};
				// Release is an ordered boundary; flush the newest pointer value first.
				if self.pending_motion.take().is_some() {
					self.process_input("pointer_move", None, None, false, None);
				}
				self.flush_fly_motion();
				if state == ElementState::Pressed
					&& (matches!(button.as_str(), "left" | "middle" | "right")
						|| self.interaction.game_keyboard_active()
							&& matches!(button.as_str(), "back" | "forward"))
					&& !self.interaction.preview_active()
					&& (if self.prop_navigation.is_some() {
						self.raw_input_surface().0.is_some()
					} else {
						self.input_surface().0.is_some()
					}) {
					self.focus_keyboard();
					if button == "left" {
						self.refresh_game_camera();
						if self.acquire_game_camera() {
							return;
						}
					}
				}
				self.process_input(
					if state == ElementState::Pressed {
						"pointer_down"
					} else {
						"pointer_up"
					},
					Some(button.clone()),
					None,
					false,
					None,
				);
				self.emit_input(
					if state == ElementState::Pressed {
						"pointer_down"
					} else {
						"pointer_up"
					},
					Some(button),
					None,
					false,
					None,
				);
			}
			WindowEvent::MouseWheel { delta, .. } if !self.bounds.popover_blocks_input() => {
				if self.game_camera_capture.is_some() {
					let sample = match delta {
						MouseScrollDelta::LineDelta(_, y) => WheelSample::Lines(y as f64),
						MouseScrollDelta::PixelDelta(position) => WheelSample::Pixels(position.y),
					};
					self.submit_game_camera(normalize_wheel(sample));
					return;
				}
				let (kind, delta) = match delta {
					MouseScrollDelta::LineDelta(x, y) => ("wheel_lines", [x as f64, y as f64]),
					MouseScrollDelta::PixelDelta(position) => {
						("wheel_pixels", [position.x, position.y])
					}
				};
				self.process_input(kind, None, None, false, Some(delta));
				self.emit_input(kind, None, None, false, Some(delta));
			}
			WindowEvent::ModifiersChanged(modifiers) => {
				let shift_changed = self.modifiers.shift_key() != modifiers.state().shift_key();
				self.modifiers = modifiers.state();
				if shift_changed && self.interaction.is_flying() && self.native_keyboard_focused() {
					self.interaction
						.reconcile_fly_shift(self.modifiers.shift_key());
				}
			}
			WindowEvent::KeyboardInput {
				event,
				is_synthetic: false,
				..
			} if self.native_keyboard_focused() => {
				if self.prop_navigation.is_none() && !self.interaction.keyboard_focused() {
					if self.interaction.settings.view != bridge::viewport::ViewportView::Scene {
						return;
					}
					// The embedded child can regain focus without a Winit focus-gain event.
					self.focus_keyboard();
					if !self.interaction.keyboard_focused() {
						return;
					}
				}
				self.flush_fly_motion();
				if self.authored_ui_key(event.physical_key, event.state, event.repeat) {
					return;
				}
				let release = event.state == ElementState::Pressed
					&& !event.repeat
					&& event.physical_key == PhysicalKey::Code(KeyCode::Escape);
				let code = match event.physical_key {
					PhysicalKey::Code(code) => format!("{code:?}"),
					PhysicalKey::Unidentified(code) => format!("{code:?}"),
				};
				let kind = if event.state == ElementState::Pressed {
					"key_down"
				} else {
					"key_up"
				};
				let editor_key = (self.interaction.settings.view
					== bridge::viewport::ViewportView::Scene)
					.then(|| code.clone());
				self.process_input(kind, None, Some(code), event.repeat, None);
				if let Some(code) = editor_key {
					self.emit_input(kind, None, Some(code), event.repeat, None);
				}
				if release {
					self.release_keyboard_focus();
				}
			}
			WindowEvent::Focused(false) if !self.native_keyboard_focused() => {
				self.note_keyboard_focus(false);
			}
			_ => {}
		}
	}
	fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
		if self.control.stopping() {
			event_loop.exit();
			return;
		}
		self.drain_native_input_loss();
		if self.interaction.keyboard_focused() && !self.native_keyboard_focused() {
			self.note_keyboard_focus(false);
		}
		let now = Instant::now();
		self.sync_workspace_interaction(true);
		self.refresh_game_keyboard_focus();
		self.refresh_game_camera();
		let edit_regions_loading = self.poll_edit_region_preview();
		let gamepad_deadline = self.poll_gamepad(now);
		let motion_frame = if self.interaction.is_flying() {
			self.scene_camera_frame
		} else {
			FRAME
		};
		if (self.pending_motion.is_some() || self.pending_fly_motion != [0.0; 2])
			&& now.duration_since(self.last_motion) >= motion_frame
		{
			self.last_motion = now;
			if self.pending_motion.take().is_some() {
				self.process_input("pointer_move", None, None, false, None);
				self.emit_input("pointer_move", None, None, false, None);
			}
			self.flush_fly_motion();
		}
		self.advance_scene_camera(Instant::now());
		let ticking = self
			.shared
			.lock()
			.ok()
			.and_then(|workspace| {
				workspace.as_ref().map(|workspace| {
					self.gpu_matches(workspace)
						&& (workspace.playtest_replaying() || workspace.backend.session().needs_tick()
							|| (workspace.backend.session().is_playing()
								&& !workspace.backend.session().is_paused()
								&& self.gpu.as_ref().is_some_and(|gpu| gpu.scene.needs_surface_clock()))
							|| workspace
								.backend
								.pending_scene_transition()
								.is_some_and(|attempt| attempt.route_id().is_some())
							|| self.needs_world_streaming_poll(workspace))
				})
			})
			.unwrap_or(false);
		let ticking = ticking && self.active() && !self.failed;
		let (particles_ticking, particles_changed) = self.shared.lock().ok()
			.and_then(|mut slot| {
				slot.as_mut().map(|workspace| workspace.tick_particle_preview(
					self.active() && !self.failed && self.interaction.settings.view == bridge::viewport::ViewportView::Scene,
					(now >= self.next_frame).then_some(now),
				))
			})
			.unwrap_or_default();
		self.dirty |= particles_changed;
		if ticking && now >= self.next_frame {
			let elapsed = self
				.last_tick
				.replace(now)
				.map_or(0.0, |last| now.duration_since(last).as_secs_f64());
			let profile_tick = renderer::frame_profile_enabled().then(Instant::now);
			if let Err(error) = self.sample_game_pointer().and_then(|()| self.tick_play(elapsed)) {
				self.fail("simulation_tick", error);
			}
			if let Some(started) = profile_tick {
				let elapsed = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
				let sum = self
					.profile_pending_update_us
					.unwrap_or(0)
					.saturating_add(elapsed);
				self.profile_pending_update_us = Some(sum);
			}
			self.next_frame = now + FRAME;
		} else if !ticking {
			self.last_tick = None;
			if particles_ticking && now >= self.next_frame {
				self.next_frame = now + FRAME;
			} else if !particles_ticking {
				self.next_frame = now;
			}
		}
		self.sync_scene_audio();
		self.publish_editor(false);
		let sky_deadline = self
			.gpu
			.as_ref()
			.and_then(|gpu| gpu.assets.sky_update_deadline())
			.filter(|_| self.active() && !self.failed);
		let adapting = self.active() && !self.failed && self.gpu.as_ref().is_some_and(|gpu| gpu.renderer.exposure_needs_frames());
		if adapting && self.next_exposure_frame.is_none_or(|deadline| now >= deadline) {
			self.dirty = true;
			self.next_exposure_frame = Some(now + FRAME);
		} else if !adapting {
			self.next_exposure_frame = None;
		}
		if sky_deadline.is_some_and(|deadline| now >= deadline) {
			self.dirty = true;
		}
		self.request_dirty_redraw(now);
		if now.duration_since(self.last_status) >= STATUS_INTERVAL {
			let status = self.status.lock().ok().map(|status| status.clone());
			if let Some(status) = status {
				let _ = self.parent.emit(
					"editor://viewport-status",
					self.control.requested_status(status),
				);
			}
			self.last_status = now;
			self.status_pending = false;
		}
		let mut deadline = (ticking || particles_ticking).then_some(self.next_frame);
		if let Some(camera) = self
			.last_camera_tick
			.map(|last| last + self.scene_camera_frame)
		{
			deadline = Some(deadline.map_or(camera, |deadline| deadline.min(camera)));
		}
		if let Some(audio) = self.scene_audio.refill_deadline() {
			deadline = Some(deadline.map_or(audio, |deadline| deadline.min(audio)));
		}
		if let Some(exposure) = self.next_exposure_frame {
			deadline = Some(deadline.map_or(exposure, |deadline| deadline.min(exposure)));
		}
		if let Some(sky) = sky_deadline.filter(|deadline| *deadline > now) {
			deadline = Some(deadline.map_or(sky, |deadline| deadline.min(sky)));
		}
		if edit_regions_loading {
			let poll = now + Duration::from_millis(20);
			deadline = Some(deadline.map_or(poll, |deadline| deadline.min(poll)));
		}
		if let Some(gamepad) = gamepad_deadline {
			deadline = Some(deadline.map_or(gamepad, |deadline| deadline.min(gamepad)));
		}
		if self.pending_motion.is_some() || self.pending_fly_motion != [0.0; 2] {
			let motion = self.last_motion + motion_frame;
			deadline = Some(deadline.map_or(motion, |deadline| deadline.min(motion)));
		}
		if self.status_pending {
			let status = self.last_status + STATUS_INTERVAL;
			deadline = Some(deadline.map_or(status, |deadline| deadline.min(status)));
		}
		if let Some(publication) = pending_editor_publication(
			self.interaction.revision(),
			self.last_editor_revision,
			self.last_editor_emit,
		) {
			deadline = Some(deadline.map_or(publication, |deadline| deadline.min(publication)));
		}
		if self.dirty && self.active() && !self.failed {
			if let Some(retry) = self.redraw_retry {
				deadline = Some(deadline.map_or(retry, |deadline| deadline.min(retry)));
			}
		}
		event_loop.set_control_flow(deadline.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
	}
	fn exiting(&mut self, _: &ActiveEventLoop) {
		self.note_keyboard_focus(false);
		self.cancel_editor();
		if let Ok(mut actions) = self.control.actions.lock() {
			for request in actions.drain(..) {
				let _ = request
					.reply
					.send(Err("Viewport stopped before the action was applied".into()));
			}
		}
		self.gpu = None;
		self.focus_hook = None;
		self.window = None;
		engine_logger::debug!(target: "editor_viewport", "Viewport worker teardown completed");
	}
}
