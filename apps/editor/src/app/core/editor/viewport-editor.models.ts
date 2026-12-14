import type {TerrainBrushStatus, TerrainStrokeRequest} from './terrain.models';
import type {RegionBudgetBlock, RegionResidencyBudget, RegionResidencyUsage} from './world-residency.models';

/** Editor-only wire contracts mirror bridge::viewport, never SceneDocument. */
export type ViewportTool = 'hand' | 'move' | 'rotate' | 'scale';
export type ViewportSpace = 'world' | 'local';
export type ViewportPivot = 'pivot' | 'center';
export type ViewportProjection = 'perspective' | 'orthographic';
export type ViewportPlane = 'xz' | 'xy' | 'yz';
export type ViewportView = 'scene' | 'game';
export type ViewportShading = 'lit' | 'unlit' | 'wireframe' | 'normals' | 'slope' | 'lighting' | 'complexity' | 'overdraw';
export type ViewportOrientation = 'free' | 'top' | 'bottom' | 'front' | 'back' | 'left' | 'right';
export type EditorWarmingMode = 'off' | 'references' | 'models';

export interface SceneWarmingResult {
    readonly scene_id: string;
    readonly scene_revision: number;
    readonly request_id: string;
    readonly mode: EditorWarmingMode;
    readonly mode_revision: number;
    readonly references_hit: boolean;
    readonly prepared_models: number;
    readonly adopted_models: number;
    readonly retained_bytes: number;
}

export interface ViewportSettings {
    readonly fly_speed?: number;
    readonly hide_overlays?: boolean;
    readonly tool: ViewportTool;
    readonly space: ViewportSpace;
    readonly pivot: ViewportPivot;
    readonly grid: boolean;
    readonly colliders: boolean;
    readonly navigation_debug?: boolean;
    readonly shading: ViewportShading;
    readonly slope_limit_degrees?: number;
    readonly show_vertices: boolean;
    readonly acoustics_bypass?: boolean;
    readonly grid_spacing: number;
    readonly snap: boolean;
    readonly surface_snap: boolean;
    readonly move_snap: number;
    readonly rotation_snap_degrees: number;
    readonly scale_snap: number;
    readonly projection: ViewportProjection;
    readonly plane: ViewportPlane;
    readonly view: ViewportView;
}

export interface WorldRegionEvent {
    readonly scene_id: string;
    readonly phase: 'queued' | 'loading' | 'loaded' | 'unloaded' | 'failed';
    readonly elapsed_ms: number;
    readonly error?: string | null;
}

export interface WorldStreamingStatus {
    readonly run_id: string;
    readonly waiting_at?: string | null;
    readonly events: readonly WorldRegionEvent[];
    readonly residency_usage?: RegionResidencyUsage | null;
    readonly budget_block?: RegionBudgetBlock | null;
    readonly baseline_budget?: RegionResidencyBudget | null;
}

export interface WorldRegionRetryRequest {
    readonly run_id: string;
    readonly scene_id: string;
}

export interface ViewBookmark {
    readonly scene_id: string;
    readonly projection: ViewportProjection;
    readonly plane: ViewportPlane;
    readonly pivot: readonly [number, number, number];
    readonly yaw: number;
    readonly pitch: number;
    readonly distance: number;
    readonly ortho_height: number;
    readonly vertical_fov: number;
    readonly near: number;
    readonly far: number;
}

export interface ViewportEditorState {
    readonly bookmark?: ViewBookmark;
    readonly hidden_meshes?: readonly string[];
    readonly isolated_roots?: readonly string[];
    readonly pick_locked_meshes?: readonly string[];
    readonly settings: ViewportSettings;
    readonly camera_position: readonly [number, number, number];
    readonly camera_target: readonly [number, number, number];
    readonly camera_distance: number;
    readonly revision: number;
    readonly workspace_generation: number | null;
    readonly gesture: string | null;
    readonly placement: {readonly path: string; readonly position: readonly [number, number, number] | null} | null;
    readonly focused: boolean;
    readonly error: string | null;
    readonly collider_error?: string | null;
    readonly transform_preview?: ViewportTransformPreview | null;
    readonly game_status?: PlayStatus | null;
    readonly world_gpu_asset_bytes?: number;
    readonly region_streaming?: WorldStreamingStatus | null;
    readonly scene_warming_result?: SceneWarmingResult | null;
    readonly terrain_brush?: TerrainBrushStatus | null;
    readonly focus_position?: readonly [number, number, number] | null;
    readonly neighbor_preview?: {
        readonly enabled: boolean;
        readonly loading: readonly string[];
        readonly loaded: readonly string[];
        readonly error?: string | null;
    };
    readonly additive_preview?: ViewportEditorState['neighbor_preview'];
    readonly orbit_status?: {
        readonly blocker: string | null;
        readonly recovering: boolean;
        readonly target_lost: boolean
    } | null;
}

export interface PlayStatus {
    readonly play_session_id: string;
    readonly run_id: string;
    readonly scene_generation: number;
    readonly scene_id: string;
    readonly paused: boolean;
    readonly pending_scene_id: string | null;
    readonly failed_scene_id?: string;
    readonly failed_scene_attempt_id?: number;
    readonly resident_regions?: readonly string[];
    readonly sequence?: { readonly instance: string; readonly subtitle: string | null };
    readonly gameplay: {
        readonly objective: string;
        readonly detail: string | null;
        readonly score: number | null;
        readonly completed: boolean;
    } | null;
}

export type ViewportAction =
    | {readonly type: 'set_fly_speed'; readonly multiplier: number}
    | {readonly type: 'set_overlays'; readonly visible: boolean}
    | {readonly type: 'set_tool'; readonly tool: ViewportTool}
    | {readonly type: 'set_space'; readonly space: ViewportSpace}
    | {readonly type: 'set_pivot'; readonly pivot: ViewportPivot}
    | {readonly type: 'set_grid'; readonly visible: boolean}
    | {readonly type: 'set_selection_isolation'; readonly scene_id: string; readonly expected_generation: number;
        readonly expected_revision: number; readonly enabled: boolean}
    | {readonly type: 'set_mesh_restriction'; readonly key: string; readonly scene_id: string;
       readonly expected_generation: number; readonly picking: boolean; readonly restricted: boolean;}
    | { readonly type: 'set_neighbor_preview'; readonly enabled: boolean }
    | ({ readonly type: 'retry_world_region' } & WorldRegionRetryRequest)
    | {readonly type: 'set_colliders'; readonly visible: boolean}
    | {readonly type: 'set_navigation_debug'; readonly visible: boolean}
    | {readonly type: 'set_slope_limit'; readonly degrees: number}
    | { readonly type: 'set_shading'; readonly shading: ViewportShading }
    | { readonly type: 'set_show_vertices'; readonly visible: boolean }
    | { readonly type: 'set_acoustics_bypass'; readonly enabled: boolean; readonly run_id: string }
    | {readonly type: 'set_grid_spacing'; readonly spacing: number}
    | {readonly type: 'set_snap'; readonly enabled: boolean}
    | { readonly type: 'set_surface_snap'; readonly enabled: boolean }
    | { readonly type: 'set_move_snap'; readonly translation: number }
    | {readonly type: 'set_snap_increments'; readonly translation: number; readonly rotation_degrees: number; readonly scale: number}
    | {readonly type: 'restore_bookmark'; readonly expected_generation: number; readonly bookmark: ViewBookmark}
    | {readonly type: 'set_projection'; readonly projection: ViewportProjection}
    | {readonly type: 'set_plane'; readonly plane: ViewportPlane}
    | {readonly type: 'set_view'; readonly view: ViewportView}
    | {
        readonly type: 'align_camera_to_scene_view';
        readonly key: import('./editor.models').EntityKey;
        readonly expected_revision: number;
        readonly expected_generation: number;
        readonly scene_id: import('./editor.models').SceneId;
    }
    | { readonly type: 'restart_run'; readonly run_id: string; readonly expected_revision: number }
    | {readonly type: 'set_view_angles'; readonly yaw: number; readonly pitch: number; readonly snap: boolean}
    | {readonly type: 'orient'; readonly orientation: ViewportOrientation}
    | {readonly type: 'zoom'; readonly factor: number}
    | {readonly type: 'frame_selection'}
    | {readonly type: 'reset_view'}
    | {readonly type: 'cancel'}
    | ({readonly type: 'begin_terrain_stroke'} & TerrainStrokeRequest)
    | {readonly type: 'cancel_terrain_stroke'; readonly expected_generation: number; readonly draft_id?: string}
    | {readonly type: 'begin_placement'; readonly path: string}
    | {readonly type: 'begin_linked_placement'; readonly path: string; readonly draft_id: string;
        readonly bindings: Readonly<Record<string, string>>; readonly expected_generation: number;
        readonly expected_revision: number}
    | {readonly type: 'update_placement'; readonly normalized: readonly [number, number] | null}
    | {readonly type: 'commit_placement'}
    | {readonly type: 'cancel_placement'};

export interface ViewportDocumentChange {
    readonly workspace_generation: number;
    readonly revision: number;
}

export interface ViewportTransformPreview {
    readonly key: string;
    readonly transform: import('./editor.models').Transform;
}

export const DEFAULT_VIEWPORT_SETTINGS: ViewportSettings = {
    tool: 'move', space: 'world', pivot: 'pivot', grid: true, colliders: false, grid_spacing: 1,
    snap: false, surface_snap: false, move_snap: 1, rotation_snap_degrees: 15, scale_snap: 0.1,
    projection: 'perspective', plane: 'xz', view: 'scene', shading: 'lit', show_vertices: false,
};
