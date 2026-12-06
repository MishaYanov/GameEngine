import {validCatalogAssetId} from './editor-components';
import type {EntityKey, SceneId, Vec2, Vec3} from './editor.models';
import type {TerrainEditScope} from './terrain.models';

export const MAX_BIOME_PALETTE = 8;
export const MAX_BIOME_CELLS = 16;
export const MAX_BIOME_EXCLUSION_AREAS = 32;

export interface BiomePaletteItem {
    readonly model: string;
    readonly mesh: string;
    readonly weight: number;
}

export interface BiomeRule {
    readonly schema_version: 1;
    readonly rule_id: string;
    readonly seed: number;
    readonly density_per_square_metre: number;
    readonly minimum_spacing_metres: number;
    readonly palette: readonly BiomePaletteItem[];
    readonly scale_range: Vec2;
    readonly yaw_range_degrees: Vec2;
    readonly surface_layers: number;
    readonly elevation: Vec2;
    readonly slope_degrees: Vec2;
    readonly moisture: Vec2 | null;
}

export interface BiomeProvenance {
    readonly rule_id: string;
    readonly candidate: number;
}

export interface BiomeExclusionArea {
    readonly min_xz: Vec2;
    readonly max_xz: Vec2;
}

export interface BiomeRegenerationDraft {
    readonly world: SceneId;
    readonly cell_ids: readonly SceneId[];
    readonly bounds: {readonly min: Vec3; readonly max: Vec3} | null;
    readonly rule_revision: string;
    readonly drainage: string | null;
    readonly exclusion_areas?: readonly BiomeExclusionArea[] | null;
}

export interface BiomePreviewRequest {
    readonly expected_generation: number;
    readonly expected_revision: number;
    readonly draft: BiomeRegenerationDraft;
}

export interface BiomeRuleRevision {
    readonly rule_id: string;
    readonly asset_id: string;
}

export interface BiomePreview {
    readonly draft_id: string;
    readonly placements: number;
    readonly removals: number;
    readonly rejected: number;
    readonly cells: readonly SceneId[];
}

export interface BiomePreviewControl extends TerrainEditScope {
    readonly draft_id: string;
}

export interface KeepBiomeFoliageRequest extends TerrainEditScope {
    readonly key: EntityKey;
}

function record(value: unknown): value is Record<string, unknown> {
    return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function numberIn(value: unknown, min: number, max: number): value is number {
    return typeof value === 'number' && Number.isFinite(Math.fround(value)) && value >= min && value <= max;
}

function integerIn(value: unknown, min: number, max: number): boolean {
    return numberIn(value, min, max) && Number.isSafeInteger(value);
}

function range(value: unknown, min: number, max: number): boolean {
    return Array.isArray(value) && value.length === 2 && numberIn(value[0], min, max) &&
        numberIn(value[1], value[0], max);
}

function validPalette(value: unknown): boolean {
    if (!Array.isArray(value) || value.length < 1 || value.length > MAX_BIOME_PALETTE) return false;
    const seen = new Set<string>();
    for (const item of value) {
        if (!record(item) || Object.keys(item).length !== 3 || !validCatalogAssetId(item['model']) ||
            !validCatalogAssetId(item['mesh']) || !numberIn(item['weight'], 0.001, 1000)) return false;
        const key = `${item['model']}/${item['mesh']}`;
        if (seen.has(key)) return false;
        seen.add(key);
    }
    return true;
}

export function validBiomeProvenance(value: unknown): value is BiomeProvenance {
    return record(value) && Object.keys(value).length === 2 && validCatalogAssetId(value['rule_id']) &&
        integerIn(value['candidate'], 0, 7999);
}

export function readBiomeRule(value: unknown): BiomeRule {
    if (!record(value) || Object.keys(value).length !== 12 || value['schema_version'] !== 1 ||
        !validCatalogAssetId(value['rule_id']) || !integerIn(value['seed'], 0, 0xffff_ffff) ||
        !numberIn(value['density_per_square_metre'], 0.000001, 100) ||
        !numberIn(value['minimum_spacing_metres'], 0.01, 1000) || !validPalette(value['palette']) ||
        !range(value['scale_range'], 0.01, 100) || !range(value['yaw_range_degrees'], -360, 360) ||
        !integerIn(value['surface_layers'], 1, 0xffff_ffff) || !range(value['elevation'], -1_000_000, 1_000_000) ||
        !range(value['slope_degrees'], 0, 90) || !(value['moisture'] === null || range(value['moisture'], 0, 1))) {
        throw new Error('The editor returned an invalid biome rule.');
    }
    return value as unknown as BiomeRule;
}

export function readBiomeRuleRevision(value: unknown): BiomeRuleRevision {
    if (!record(value) || !validCatalogAssetId(value['rule_id']) || !validCatalogAssetId(value['asset_id'])) {
        throw new Error('The editor returned an invalid biome rule revision.');
    }
    return {rule_id: value['rule_id'], asset_id: value['asset_id']};
}

export function readBiomePreview(value: unknown): BiomePreview {
    if (!record(value) || !validCatalogAssetId(value['draft_id']) || !integerIn(value['placements'], 0, 2000) ||
        !integerIn(value['removals'], 0, 8000) || !integerIn(value['rejected'], 0, 128_000) ||
        !Array.isArray(value['cells']) || value['cells'].length < 1 || value['cells'].length > MAX_BIOME_CELLS ||
        !value['cells'].every(cell => typeof cell === 'string' && cell.length > 0) ||
        new Set(value['cells']).size !== value['cells'].length) {
        throw new Error('The editor returned an invalid biome preview.');
    }
    return value as unknown as BiomePreview;
}
