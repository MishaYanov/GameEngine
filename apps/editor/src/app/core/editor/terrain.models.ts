import type {EntityKey, SceneId, Vec3} from './editor.models';

export type TerrainTileEdge = 'west' | 'east' | 'north' | 'south';

export type TerrainTileDraft = {readonly max_walkable_slope_degrees: number} & (
    | {
        readonly origin: Vec3;
        readonly columns: number;
        readonly rows: number;
        readonly cell_size: readonly [number, number];
        readonly layers: readonly string[];
        readonly neighbor?: never;
    }
    | {readonly neighbor: {readonly entity_key: EntityKey; readonly edge: TerrainTileEdge}}
);

export interface TerrainEditScope {
    readonly scene_id: SceneId;
    readonly expected_generation: number;
    readonly expected_revision: number;
}

export type TerrainBrushOperation =
    | {readonly kind: 'raise' | 'lower' | 'smooth'}
    | {readonly kind: 'flatten'; readonly height: number}
    | {readonly kind: 'paint'; readonly asset_id: string};

export interface TerrainBrush {
    readonly radius: number;
    readonly strength: number;
    readonly operation: TerrainBrushOperation;
}

export interface TerrainStrokeRequest extends TerrainEditScope {
    readonly terrain_key: EntityKey;
    readonly brush: TerrainBrush;
}

export interface TerrainCommitRequest extends TerrainEditScope {
    readonly draft_id: string;
}

export interface TerrainBrushStatus {
    readonly draft_id: string;
    readonly scene_id: SceneId;
    readonly revision: number;
    readonly phase: 'aiming' | 'drawing' | 'ready';
    readonly affected_tiles: number;
    readonly affected_samples: number;
    readonly error?: string | null;
}
