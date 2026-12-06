import type {EntityKey, Vec3} from './editor.models';
import {validCatalogAssetId} from './editor-components';
import type {TerrainEditScope} from './terrain.models';

export const MAX_WATER_POINTS = 256;
export const WATER_POSITION_LIMIT = 100_000;

export interface RiverPoint {
    readonly position: Vec3;
    readonly width: number;
    readonly speed: number;
}

export interface WaterRecipe {
    readonly schema_version: 1;
    readonly shape: {readonly kind: 'river'; readonly points: readonly RiverPoint[]} |
        {readonly kind: 'body'; readonly boundary: readonly (readonly [number, number])[]; readonly elevation: number};
    readonly color_linear: Vec3;
    readonly opacity: number;
    readonly surface_pattern: string | null;
}

export interface WaterSurfaceDraft {
    readonly key?: EntityKey;
    readonly name: string;
    readonly position: Vec3;
    readonly recipe: WaterRecipe;
}

export interface WaterSurfaceRequest extends TerrainEditScope, WaterSurfaceDraft {}

export interface WaterPreview {
    readonly draft_id: string;
    readonly vertices: number;
    readonly triangles: number;
    readonly bounds: {readonly min: Vec3; readonly max: Vec3};
}

export interface WatershedDraft {
    readonly terrain_key: EntityKey;
    readonly erosion: {readonly talus_degrees: number; readonly strength: number; readonly iterations: number} | null;
    readonly outlets: readonly (readonly [number, number])[];
}

export interface WatershedRequest extends TerrainEditScope, WatershedDraft {}

export interface WatershedPreview {
    readonly draft_id: string;
    readonly columns: number;
    readonly rows: number;
    readonly changed_tiles: number;
    readonly sinks: number;
    readonly max_accumulation: number;
    readonly discharged: number;
}

export interface WaterPreviewControl extends TerrainEditScope {
    readonly draft_id: string;
}

export interface CancelWatershedRequest extends TerrainEditScope {
    readonly draft_id?: string;
}

function record(value: unknown): value is Record<string, unknown> {
    return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function inRange(value: unknown, min: number, max: number): value is number {
    return typeof value === 'number' && Number.isFinite(Math.fround(value)) && value >= min && value <= max;
}

function position(value: unknown, dimensions: number): boolean {
    return Array.isArray(value) && value.length === dimensions &&
        value.every(axis => inRange(axis, -WATER_POSITION_LIMIT, WATER_POSITION_LIMIT));
}

function count(value: unknown, min: number): value is number {
    return typeof value === 'number' && Number.isSafeInteger(value) && value >= min;
}

function recipeShape(value: unknown): boolean {
    if (!record(value)) return false;
    if (value['kind'] === 'river') {
        const points = value['points'];
        return Array.isArray(points) && points.length >= 2 && points.length <= MAX_WATER_POINTS &&
            points.every(point => record(point) && position(point['position'], 3) &&
                inRange(point['width'], 0.05, 1024) && inRange(point['speed'], 0, 30));
    }
    const boundary = value['boundary'];
    return value['kind'] === 'body' && inRange(value['elevation'], -WATER_POSITION_LIMIT, WATER_POSITION_LIMIT) &&
        Array.isArray(boundary) && boundary.length >= 3 && boundary.length <= MAX_WATER_POINTS &&
        boundary.every(point => position(point, 2));
}

export function readWaterRecipe(value: unknown): WaterRecipe {
    if (!record(value) || value['schema_version'] !== 1 || !recipeShape(value['shape']) ||
        !Array.isArray(value['color_linear']) || value['color_linear'].length !== 3 ||
        !value['color_linear'].every(channel => inRange(channel, 0, 1)) || !inRange(value['opacity'], 0, 1) ||
        !(value['surface_pattern'] === null || validCatalogAssetId(value['surface_pattern']))) {
        throw new Error('The editor returned an invalid water recipe.');
    }
    return value as unknown as WaterRecipe;
}

export function readWaterPreview(value: unknown): WaterPreview {
    if (!record(value) || !validCatalogAssetId(value['draft_id']) || !count(value['vertices'], 3) ||
        !count(value['triangles'], 1) || !record(value['bounds']) ||
        !['min', 'max'].every(axis => {
            const bound = (value['bounds'] as Record<string, unknown>)[axis];
            return Array.isArray(bound) && bound.length === 3 &&
                bound.every(coordinate => typeof coordinate === 'number' && Number.isFinite(Math.fround(coordinate)));
        })) {
        throw new Error('The editor returned an invalid water preview.');
    }
    return value as unknown as WaterPreview;
}

export function readWatershedPreview(value: unknown): WatershedPreview {
    if (!record(value) || !validCatalogAssetId(value['draft_id']) || !count(value['columns'], 2) ||
        !count(value['rows'], 2) || !['changed_tiles', 'sinks', 'max_accumulation', 'discharged'].every(key => count(value[key], 0))) {
        throw new Error('The editor returned an invalid watershed preview.');
    }
    return value as unknown as WatershedPreview;
}
