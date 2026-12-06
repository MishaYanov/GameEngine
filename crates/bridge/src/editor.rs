//! Public transport surface over the typed editor backend. Viewport-only DTOs stay here.
pub use engine_core::command::*;
pub use engine_core::events::{BackendEvent, BackendEventKind, ChangePage};
pub use engine_core::{BackendError, BackendErrorCode, CommandReceipt};
use serde::{Deserialize, Serialize};

/// A command receipt and its authoritative UI data captured under one host lock.
/// Structural changes use snapshots so entity order and scene identity stay exact.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[expect(
	clippy::large_enum_variant,
	reason = "Preserve the public field types without another allocation for each command update"
)]
pub enum EditorCommandUpdateDto {
	Snapshot {
		receipt: CommandReceipt,
		snapshot: EditorSnapshotDto,
	},
	Delta {
		receipt: CommandReceipt,
		state: EditorStateDto,
		entities: Vec<engine_core::scene_data::EntityData>,
		camera: Option<engine_core::scene_data::CameraData>,
		lights: Option<Vec<engine_core::scene_data::LightData>>,
		#[serde(default, skip_serializing_if = "Option::is_none")]
		organization: Option<engine_core::scene_data::SceneOrganization>,
	},
}

const MAX_VIEWPORT_POPOVER_RECTS: usize = 8;

/// Viewport-local CSS pixels occupied by a visible WebView popover.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewportPopoverRectDto {
	pub x: f64,
	pub y: f64,
	pub width: f64,
	pub height: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewportPopoverDto {
	/// Persistent tools need a hole in the native child but leave the rest of the scene interactive.
	#[serde(default)]
	pub tools_only: bool,
	/// Empty when the open popover is entirely outside the viewport.
	pub rectangles: Vec<ViewportPopoverRectDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewportBoundsDto {
	pub x: f64,
	pub y: f64,
	pub width: f64,
	pub height: f64,
	pub visible: bool,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub popover: Option<ViewportPopoverDto>,
}
impl ViewportBoundsDto {
	pub fn popover_blocks_input(&self) -> bool {
		self.popover.as_ref().is_some_and(|popover| !popover.tools_only)
	}

	pub fn validate(&self) -> Result<(), String> {
		if ![self.x, self.y, self.width, self.height]
			.iter()
			.all(|v| v.is_finite())
			|| self.x < 0.0
			|| self.y < 0.0
			|| self.width < 0.0
			|| self.height < 0.0
			|| self.width > 16384.0
			|| self.height > 16384.0
			|| self.x > 32768.0
			|| self.y > 32768.0
		{
			return Err(
				"Viewport bounds must be finite, nonnegative and within the supported client area"
					.into(),
			);
		}
		if let Some(popover) = &self.popover {
			if popover.rectangles.len() > MAX_VIEWPORT_POPOVER_RECTS {
				return Err("Too many viewport popover rectangles".into());
			}
			for rect in &popover.rectangles {
				if ![rect.x, rect.y, rect.width, rect.height]
					.into_iter()
					.all(f64::is_finite)
					|| rect.x < 0.0 || rect.y < 0.0
					|| rect.width <= 0.0
					|| rect.height <= 0.0
					|| rect.x + rect.width > self.width + 1.0e-6
					|| rect.y + rect.height > self.height + 1.0e-6
				{
					return Err("Viewport popover rectangle must be inside its surface".into());
				}
			}
		}
		Ok(())
	}
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ViewportStatusDto {
	pub attached: bool,
	pub visible: bool,
	pub width: u32,
	pub height: u32,
	pub draw_calls: usize,
	#[serde(default)]
	pub water_draw_calls: usize,
	#[serde(default)]
	pub atmosphere_dispatches: u64,
	#[serde(default)]
	pub atmosphere_resolution: [u32; 2],
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub atmosphere_diagnostic: Option<String>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub render_visibility: Option<engine_core::visibility::SceneRenderStats>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub visibility_diagnostic: Option<String>,
	pub instances: usize,
	pub triangles: usize,
	pub gpu_time_ms: Option<f64>,
	pub gpu_timestamps_supported: bool,
	pub error: Option<String>,
	pub scene_load: Option<ViewportSceneLoadDto>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewportSceneLoadStage {
	Preparing,
	Rendering,
	Presented,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewportSceneLoadDto {
	#[serde(default)]
	pub request_id: String,
	pub workspace_generation: u64,
	pub scene_id: engine_core::scene_catalog::SceneId,
	pub scene_revision: u64,
	pub stage: ViewportSceneLoadStage,
	/// Counts scene entities prepared by the GPU factory, including reused models.
	#[serde(skip_serializing_if = "Option::is_none")]
	pub completed: Option<usize>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub total: Option<usize>,
}
/// Scoped Scene context request in WebView client coordinates.
#[derive(Debug, Clone, Serialize)]
pub struct ViewportContextMenuDto {
	pub workspace_generation: u64,
	pub revision: u64,
	pub scene_id: engine_core::scene_catalog::SceneId,
	pub client_x: f64,
	pub client_y: f64,
	pub position: Option<[f32; 3]>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub play_position: Option<[f32; 3]>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub measurement_position: Option<[f32; 3]>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ViewportModifiersDto {
	pub shift: bool,
	pub control: bool,
	pub alt: bool,
	pub super_key: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ViewportInputDto {
	pub kind: String,
	pub position: Option<[f64; 2]>,
	pub extent: [u32; 2],
	pub button: Option<String>,
	pub code: Option<String>,
	pub repeat: bool,
	pub modifiers: ViewportModifiersDto,
	pub delta: Option<[f64; 2]>,
}
