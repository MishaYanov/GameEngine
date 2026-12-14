//! Editor-only view/tool contracts. These are never serialized into a game scene.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PropPreviewTargetDto {
	Source {
		draft_id: String,
	},
	Instance {
		scene_id: engine_core::scene_catalog::SceneId,
		root_key: engine_core::EntityKey,
	},
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PropPreviewStateDto {
	pub token: String,
	pub workspace_generation: u64,
	pub revision: u64,
	pub request_id: u64,
	pub selection: Option<engine_core::EntityKey>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewportTool {
	Hand,
	#[default]
	Move,
	Rotate,
	Scale,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewportSpace {
	#[default]
	World,
	Local,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewportPivot {
	#[default]
	Pivot,
	Center,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewportProjection {
	#[default]
	Perspective,
	Orthographic,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewportPlane {
	#[default]
	Xz,
	Xy,
	Yz,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewportView {
	#[default]
	Scene,
	Game,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewportShading {
	#[default]
	Lit,
	Unlit,
	Wireframe,
	Normals,
	Slope,
	Lighting,
	Complexity,
	Overdraw,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewportOrientation {
	#[default]
	Free,
	Top,
	Bottom,
	Front,
	Back,
	Left,
	Right,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ViewportSettingsDto {
	#[serde(default = "default_fly_speed")]
	pub fly_speed: f32,
	#[serde(default)]
	pub hide_overlays: bool,
	pub tool: ViewportTool,
	pub space: ViewportSpace,
	pub pivot: ViewportPivot,
	pub grid: bool,
	#[serde(default)]
	pub colliders: bool,
	#[serde(default)]
	pub navigation_debug: bool,
	pub grid_spacing: f32,
	pub snap: bool,
	#[serde(default)]
	pub surface_snap: bool,
	pub move_snap: f32,
	pub rotation_snap_degrees: f32,
	pub scale_snap: f32,
	pub projection: ViewportProjection,
	pub plane: ViewportPlane,
	pub view: ViewportView,
	#[serde(default)]
	pub shading: ViewportShading,
	#[serde(default = "default_slope_limit")]
	pub slope_limit_degrees: u8,
	#[serde(default)]
	pub show_vertices: bool,
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	pub acoustics_bypass: bool,
}
fn default_slope_limit() -> u8 {
	45
}

fn default_fly_speed() -> f32 {
	1.0
}

impl Default for ViewportSettingsDto {
	fn default() -> Self {
		Self {
			tool: ViewportTool::Move,
			fly_speed: default_fly_speed(),
			hide_overlays: false,
			space: ViewportSpace::World,
			pivot: ViewportPivot::Pivot,
			grid: true,
			colliders: false,
			navigation_debug: false,
			grid_spacing: 1.0,
			snap: false,
			surface_snap: false,
			move_snap: 1.0,
			rotation_snap_degrees: 15.0,
			scale_snap: 0.1,
			projection: ViewportProjection::Perspective,
			plane: ViewportPlane::Xz,
			view: ViewportView::Scene,
			shading: ViewportShading::Lit,
			slope_limit_degrees: default_slope_limit(),
			show_vertices: false,
			acoustics_bypass: false,
		}
	}
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ViewportPlacementDto {
	pub path: String,
	pub position: Option<[f32; 3]>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ViewportTransformPreviewDto {
	pub key: String,
	pub transform: crate::editor::TransformDto,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SceneWarmingMode {
	#[default]
	Off,
	References,
	Models,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SceneWarmingResultDto {
	pub scene_id: engine_core::scene_catalog::SceneId,
	pub scene_revision: u64,
	pub request_id: String,
	pub mode: SceneWarmingMode,
	pub mode_revision: u64,
	pub references_hit: bool,
	pub prepared_models: usize,
	pub adopted_models: usize,
	pub retained_bytes: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WarmingCacheState {
	Fresh,
	Retained,
	Invalidated,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WarmingCacheDto {
	pub state: WarmingCacheState,
	pub asset_generation: u64,
	pub loaded_models: usize,
	pub gpu_resources: usize,
	pub gpu_bytes: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WarmingViewportDto {
	pub width: u32,
	pub height: u32,
	pub projection: ViewportProjection,
	pub grid: bool,
	pub colliders: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WarmingLoadIdentityDto {
	pub source_scene_id: Option<engine_core::scene_catalog::SceneId>,
	pub workspace_generation: u64,
	pub pre_switch_cache: WarmingCacheDto,
	pub viewport: WarmingViewportDto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WarmingSessionRowDto {
	#[serde(flatten)]
	pub identity: WarmingLoadIdentityDto,
	pub outcome: String,
	#[serde(flatten)]
	pub result: SceneWarmingResultDto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WarmingSessionReportDto {
	pub schema_version: u32,
	pub session_id: String,
	pub workspace_generation: u64,
	pub rows: Vec<WarmingSessionRowDto>,
}

/// Editor-only camera state. Saving a bookmark never authors a game Camera.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewBookmarkDto {
	pub scene_id: String,
	pub projection: ViewportProjection,
	pub plane: ViewportPlane,
	pub pivot: [f32; 3],
	pub yaw: f32,
	pub pitch: f32,
	pub distance: f32,
	pub ortho_height: f32,
	pub vertical_fov: f32,
	pub near: f32,
	pub far: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ViewportEditorStateDto {
	pub settings: ViewportSettingsDto,
	#[serde(default)]
	pub hidden_meshes: Vec<engine_core::EntityKey>,
	#[serde(default)]
	pub isolated_roots: Vec<engine_core::EntityKey>,
	#[serde(default)]
	pub pick_locked_meshes: Vec<engine_core::EntityKey>,
	pub camera_position: [f32; 3],
	pub camera_target: [f32; 3],
	pub camera_distance: f32,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub bookmark: Option<ViewBookmarkDto>,
	pub revision: u64,
	pub workspace_generation: Option<u64>,
	pub gesture: Option<String>,
	pub placement: Option<ViewportPlacementDto>,
	pub focused: bool,
	pub error: Option<String>,
	#[serde(default)]
	pub collider_error: Option<String>,
	pub transform_preview: Option<ViewportTransformPreviewDto>,
	#[serde(default)]
	pub game_status: Option<crate::editor::PlayStatusDto>,
	/// World-space position of the runtime player (or legacy streaming focus).
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub focus_position: Option<[f32; 3]>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub region_streaming: Option<RegionStreamingStateDto>,
	/// Aggregate logical GPU scene-asset bytes for the active streaming world.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub world_gpu_asset_bytes: Option<u64>,
	#[serde(default)]
	pub orbit_status: Option<OrbitStatusDto>,
	#[serde(default)]
	pub scene_warming_result: Option<SceneWarmingResultDto>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub neighbor_preview: Option<NeighborPreviewStateDto>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub additive_preview: Option<NeighborPreviewStateDto>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub terrain_brush: Option<TerrainBrushStateDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerrainBrushStateDto {
	pub draft_id: String,
	pub scene_id: engine_core::scene_catalog::SceneId,
	pub revision: u64,
	pub phase: TerrainBrushPhase,
	pub affected_tiles: usize,
	pub affected_samples: usize,
	pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerrainBrushPhase {
	Aiming,
	Drawing,
	Ready,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegionStreamingStateDto {
	pub run_id: String,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub waiting_at: Option<engine_core::scene_catalog::SceneId>,
	pub events: Vec<RegionStreamingEventDto>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub route_focus: Option<engine_core::play_route_replay::RouteFocus>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub residency_usage: Option<RegionResidencyUsageDto>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub budget_block: Option<RegionBudgetBlockDto>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub baseline_budget: Option<RegionResidencyBudgetDto>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegionResidencyUsageDto {
	pub resident_cells: usize,
	pub retained_cpu_bytes: usize,
	pub live_gpu_bytes: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegionBudgetBlockDto {
	pub scene_id: engine_core::scene_catalog::SceneId,
	pub budget: RegionResidencyBudgetDto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegionResidencyBudgetDto {
	pub kind: RegionResidencyBudgetKindDto,
	pub required: usize,
	pub limit: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegionResidencyBudgetKindDto {
	Cells,
	CpuBytes,
	GpuBytes,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegionStreamingEventDto {
	pub scene_id: engine_core::scene_catalog::SceneId,
	pub phase: RegionStreamingPhase,
	pub elapsed_ms: u64,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegionStreamingPhase {
	Queued,
	Loading,
	Loaded,
	Unloaded,
	Failed,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NeighborPreviewStateDto {
	pub enabled: bool,
	pub loading: Vec<String>,
	pub loaded: Vec<String>,
	pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrbitStatusDto {
	pub blocker: Option<String>,
	pub recovering: bool,
	pub target_lost: bool,
}
impl Default for ViewportEditorStateDto {
	fn default() -> Self {
		Self {
			settings: ViewportSettingsDto::default(),
			hidden_meshes: Vec::new(),
			isolated_roots: Vec::new(),
			pick_locked_meshes: Vec::new(),
			camera_position: [8.0, 6.0, 8.0],
			camera_target: [0.0; 3],
			camera_distance: 12.0,
			bookmark: None,
			revision: 0,
			workspace_generation: None,
			gesture: None,
			placement: None,
			focused: false,
			error: None,
			collider_error: None,
			transform_preview: None,
			game_status: None,
			focus_position: None,
			region_streaming: None,
			world_gpu_asset_bytes: None,
			orbit_status: None,
			scene_warming_result: None,
			neighbor_preview: None,
			additive_preview: None,
			terrain_brush: None,
		}
	}
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ViewportActionDto {
	AlignCameraToSceneView {
		key: engine_core::EntityKey,
		expected_revision: u64,
		expected_generation: u64,
		scene_id: engine_core::scene_catalog::SceneId,
	},
	RestartRun {
		run_id: String,
		expected_revision: u64,
	},
	RetryWorldRegion {
		run_id: String,
		scene_id: engine_core::scene_catalog::SceneId,
	},
	SetTool {
		tool: ViewportTool,
	},
	SetSpace {
		space: ViewportSpace,
	},
	SetPivot {
		pivot: ViewportPivot,
	},
	SetGrid {
		visible: bool,
	},
	SetFlySpeed {
		multiplier: f32,
	},
	SetOverlays {
		visible: bool,
	},
	SetSelectionIsolation {
		scene_id: engine_core::scene_catalog::SceneId,
		expected_generation: u64,
		expected_revision: u64,
		enabled: bool,
	},
	SetMeshRestriction {
		key: engine_core::EntityKey,
		scene_id: engine_core::scene_catalog::SceneId,
		expected_generation: u64,
		picking: bool,
		restricted: bool,
	},
	SetNeighborPreview {
		enabled: bool,
	},
	SetColliders {
		visible: bool,
	},
	SetNavigationDebug {
		visible: bool,
	},
	SetGridSpacing {
		spacing: f32,
	},
	SetSnap {
		enabled: bool,
	},
	SetSurfaceSnap {
		enabled: bool,
	},
	SetMoveSnap {
		translation: f32,
	},
	SetSnapIncrements {
		translation: f32,
		rotation_degrees: f32,
		scale: f32,
	},
	SetProjection {
		projection: ViewportProjection,
	},
	SetPlane {
		plane: ViewportPlane,
	},
	SetView {
		view: ViewportView,
	},
	SetSlopeLimit {
		degrees: u8,
	},
	SetShading {
		shading: ViewportShading,
	},
	SetShowVertices {
		visible: bool,
	},
	SetAcousticsBypass {
		enabled: bool,
		run_id: String,
	},
	RestoreBookmark {
		expected_generation: u64,
		bookmark: ViewBookmarkDto,
	},
	SetViewAngles {
		yaw: f32,
		pitch: f32,
		snap: bool,
	},
	Orient {
		orientation: ViewportOrientation,
	},
	Zoom {
		factor: f32,
	},
	FrameSelection,
	ResetView,
	Cancel,
	BeginPlacement {
		path: String,
	},
	BeginLinkedPlacement {
		path: String,
		draft_id: engine_core::asset_catalog::AssetId,
		bindings: BTreeMap<String, engine_core::EntityKey>,
		expected_generation: u64,
		expected_revision: u64,
	},
	UpdatePlacement {
		normalized: Option<[f64; 2]>,
	},
	CommitPlacement,
	CancelPlacement,
	BeginTerrainStroke {
		scene_id: engine_core::scene_catalog::SceneId,
		expected_generation: u64,
		expected_revision: u64,
		terrain_key: engine_core::EntityKey,
		brush: engine_core::terrain::TerrainBrush,
	},
	CancelTerrainStroke {
		expected_generation: u64,
		draft_id: Option<engine_core::asset_catalog::AssetId>,
	},
}
impl ViewportActionDto {
	pub fn validate(&self) -> Result<(), String> {
		let positive = |value: f32| value.is_finite() && (0.0001..=1_000_000.0).contains(&value);
		match self {
			Self::AlignCameraToSceneView {
				key,
				expected_revision,
				expected_generation,
				scene_id,
			} => {
				key.validate()?;
				engine_core::scene_catalog::SceneId::new(scene_id.as_str())?;
				if key.as_str().len() > 256
					|| key.as_str().chars().any(char::is_control)
					|| (*expected_revision).max(*expected_generation) > 9_007_199_254_740_991
				{
					return Err(
						"Align Camera requires valid scene, revision and object identities".into(),
					);
				}
				Ok(())
			}
			Self::RestartRun { run_id, .. }
				if run_id.is_empty() || run_id.len() > 64 || !run_id.is_ascii() =>
			{
				Err("Restart requires a valid run identity".into())
			}
			Self::RetryWorldRegion { run_id, scene_id } => {
				if run_id.is_empty() || run_id.len() > 64 || !run_id.is_ascii() {
					return Err("Retry requires a valid Play run identity".into());
				}
				engine_core::scene_catalog::SceneId::new(scene_id.as_str()).map(|_| ())
			}
			Self::SetAcousticsBypass { run_id, .. }
				if run_id.is_empty()
					|| run_id.len() > 64
					|| !run_id.is_ascii()
					|| run_id.chars().any(char::is_control) =>
			{
				Err("Acoustics comparison requires a valid Play run identity".into())
			}
			Self::SetSelectionIsolation { scene_id, .. } => {
				engine_core::scene_catalog::SceneId::new(scene_id.as_str()).map(|_| ())
			}
			Self::SetMeshRestriction { key, scene_id, .. } => {
				key.validate()?;
				engine_core::scene_catalog::SceneId::new(scene_id.as_str()).map(|_| ())
			}
			Self::SetSlopeLimit { degrees } if *degrees > 89 => {
				Err("Slope preview needs a limit from 0 to 89 degrees".into())
			}
			Self::SetFlySpeed { multiplier } if !(0.1..=16.0).contains(multiplier) => {
				Err("Fly speed must be between 0.1 and 16".into())
			}
			Self::SetGridSpacing { spacing } if !positive(*spacing) => {
				Err("Grid spacing must be finite and positive".into())
			}
			Self::SetMoveSnap { translation } if !positive(*translation) => {
				Err("Move step must be between 0.0001 and 1000000".into())
			}
			Self::SetSnapIncrements {
				translation,
				rotation_degrees,
				scale,
			} if !positive(*translation) || !positive(*rotation_degrees) || !positive(*scale) => {
				Err("Snap increments must be finite and positive".into())
			}
			Self::RestoreBookmark { bookmark, .. } => {
				engine_core::scene_catalog::SceneId::new(bookmark.scene_id.as_str())?;
				if !(-std::f32::consts::FRAC_PI_2..=std::f32::consts::FRAC_PI_2)
					.contains(&bookmark.pitch)
				{
					return Err("Invalid Scene bookmark pitch".into());
				}
				// The native camera validates the remaining lens and transform using the viewport extent.
				Ok(())
			}
			Self::SetViewAngles { yaw, pitch, .. }
				if !yaw.is_finite()
					|| !(-std::f32::consts::FRAC_PI_2..=std::f32::consts::FRAC_PI_2)
						.contains(pitch) =>
			{
				Err("Scene view needs finite yaw and pitch within ±90 degrees".into())
			}
			Self::Zoom { factor } if !factor.is_finite() || !(0.01..=100.0).contains(factor) => {
				Err("Zoom factor must be between 0.01 and 100".into())
			}
			Self::BeginPlacement { path } => engine_core::scene_data::validate_model_path(path),
			Self::BeginLinkedPlacement { path, bindings, .. } => {
				engine_core::scene_data::validate_model_path(path)?;
				if bindings.len() > 128 || bindings.keys().any(|name|
					name.is_empty() || name.len() > 64 ||
					!name.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
				) {
					return Err("Linked Prop placement has invalid reference bindings".into());
				}
				for target in bindings.values() {
					target.validate()?;
				}
				Ok(())
			}
			Self::BeginTerrainStroke { terrain_key, brush, .. } => {
				terrain_key.validate()?;
				brush.validate()
			}
			Self::UpdatePlacement {
				normalized: Some(point),
			} if !point
				.iter()
				.all(|value| value.is_finite() && (0.0..=1.0).contains(value)) =>
			{
				Err("Placement coordinates must be normalized inside the viewport".into())
			}
			_ => Ok(()),
		}
	}
}

#[cfg(test)]
mod tests {
	use super::ViewportEditorStateDto;

	#[test]
	fn streaming_world_gpu_bytes_are_optional_and_zero_is_preserved() {
		let without = serde_json::to_value(ViewportEditorStateDto::default()).unwrap();
		assert!(without.get("world_gpu_asset_bytes").is_none());
		let old: ViewportEditorStateDto = serde_json::from_value(without).unwrap();
		assert_eq!(old.world_gpu_asset_bytes, None);

		let reading = ViewportEditorStateDto {
			world_gpu_asset_bytes: Some(0),
			..ViewportEditorStateDto::default()
		};
		let wire = serde_json::to_value(reading).unwrap();
		assert_eq!(wire["world_gpu_asset_bytes"], 0);
		let restored: ViewportEditorStateDto = serde_json::from_value(wire).unwrap();
		assert_eq!(restored.world_gpu_asset_bytes, Some(0));
	}
}
