import type {EntityKey, SceneId, Vec3} from './editor.models';

export interface WorldGridDraft {
    readonly world: SceneId;
    readonly origin_xz: readonly [number, number];
    readonly cell_size_metres: number;
    readonly columns: number;
    readonly rows: number;
    readonly min_y: number;
    readonly max_y: number;
    readonly preload_distance: number;
    readonly release_distance: number;
}

export interface WorldGridRequest extends WorldGridDraft {
    readonly expected_revision: number;
    readonly expected_generation: number;
}

export interface WorldGridPreview {
    readonly cells: readonly {
        readonly scene_id: SceneId;
        readonly asset_path: string;
        readonly bounds: { readonly min: Vec3; readonly max: Vec3 };
    }[];
    readonly scene_limit: number;
    readonly remaining_scenes: number;
    readonly worst_resident_cells: number;
}

export interface WorldGridReview {
    readonly request: WorldGridRequest;
    readonly preview: WorldGridPreview;
    readonly workspaceGeneration: number;
}

export interface ProjectObjectHit {
    readonly scene_id: SceneId;
    readonly object_key: EntityKey;
    readonly display_name: string;
    readonly hierarchy_path: string;
}

export interface ProjectObjectSearch {
    readonly workspace_generation: number;
    readonly revision: number;
    readonly hits: readonly ProjectObjectHit[];
}

export interface FoliagePaletteEntry {
    readonly asset_id: string;
    readonly mesh_index?: number;
    readonly weight: number;
}

export type FoliageOperation =
    | { readonly kind: 'erase' }
    | {
    readonly kind: 'paint';
    readonly seed: number;
    readonly count: number;
    readonly minimum_spacing_metres: number;
    readonly scale_range: readonly [number, number];
    readonly yaw_range_degrees: readonly [number, number];
    readonly palette: readonly FoliagePaletteEntry[];
    readonly trunk_collider: boolean;
};

export interface FoliageDraft {
    readonly scene_id: SceneId;
    readonly center_xz: readonly [number, number];
    readonly radius_metres: number;
    readonly operation: FoliageOperation;
}

export interface FoliageRequest extends FoliageDraft {
    readonly expected_revision: number;
    readonly expected_generation: number;
}

export interface FoliagePreview {
    readonly scene_id: SceneId;
    readonly placements: readonly { readonly position: Vec3; readonly asset_id: string }[];
    readonly removals: readonly {
        readonly position: Vec3;
        readonly object_key: EntityKey;
        readonly display_name: string
    }[];
    readonly rejected: number;
    readonly preview_hash: string;
}

export interface FoliageReview {
    readonly request: FoliageRequest;
    readonly preview: FoliagePreview;
    readonly workspaceGeneration: number;
}

export interface WorldTrailDraft {
    readonly world_id: SceneId;
    readonly object_key?: EntityKey;
    readonly name: string;
    readonly points: readonly Vec3[];
    readonly width_metres: number;
    readonly foliage_clearance_metres: number;
}

export type WorldTrail = Omit<WorldTrailDraft, 'world_id' | 'object_key'> & { readonly object_key: EntityKey };

export interface WorldTrailRequest extends WorldTrailDraft {
    readonly expected_revision: number;
    readonly expected_generation: number;
}

export interface WorldTrailPreview {
    readonly points: readonly Vec3[];
    readonly length_metres: number;
    readonly foliage_in_clearance: number;
    readonly preview_hash: string;
}

export interface WorldTrailReview {
    readonly request: WorldTrailRequest;
    readonly preview: WorldTrailPreview;
    readonly workspaceGeneration: number;
}

export interface WorldClearRequest {
    readonly world: SceneId;
    readonly points_xz: readonly (readonly [number, number])[];
    readonly width_metres: number;
    readonly expected_revision: number;
    readonly expected_generation: number;
}

export interface WorldClearPreview {
    readonly cells: readonly {
        readonly scene_id: SceneId;
        readonly removals: FoliagePreview['removals'];
    }[];
    readonly protected: number;
    readonly preview_hash: string;
}

export interface WorldClearReview {
    readonly request: WorldClearRequest;
    readonly preview: WorldClearPreview;
    readonly workspaceGeneration: number;
}

export interface WorldCanopyStatus {
    readonly scene_id: SceneId;
    readonly state: 'missing' | 'current' | 'stale';
    readonly placement_count: number;
}
