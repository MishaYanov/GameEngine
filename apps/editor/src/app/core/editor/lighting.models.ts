import {validCatalogAssetId} from './asset-identity.models';
import type {EntityKey, Light} from './editor.models';

export type LightKind = 'directional' | 'point' | 'spot';

export interface SpotCone {
    readonly inner_degrees: number;
    readonly outer_degrees: number;
}

export type SceneExposure = {readonly mode: 'legacy'} |
    {readonly mode: 'manual'; readonly compensation_ev: number} |
    {readonly mode: 'adaptive'; readonly compensation_ev: number; readonly min_ev: number; readonly max_ev: number;
        readonly brighten_seconds: number; readonly darken_seconds: number};

export interface SceneLighting {
    readonly local_shadow_light?: EntityKey | null;
    readonly probe_grid?: string | null;
    readonly exposure: SceneExposure;
}

export const SCENE_LIGHTING_COMMAND = 'set_scene_lighting';
export const LIGHT_KIND_LABELS: Readonly<Record<LightKind, string>> = {
    directional: 'Directional', point: 'Point', spot: 'Spot',
};

export function canCastLocalShadow(light: Pick<Light, 'kind' | 'range'>): boolean {
    return light.kind !== 'directional' && Math.fround(light.range) >= Math.fround(0.02) && light.range <= 10_000;
}

export function validLightCone(kind: unknown, value: unknown): boolean {
    if (kind === 'directional' || kind === 'point') return value == null;
    if (kind !== 'spot' || !record(value) || Object.keys(value).length !== 2) return false;
    const inner = value['inner_degrees'];
    const outer = value['outer_degrees'];
    return typeof inner === 'number' && typeof outer === 'number' && inner >= 0 &&
        Math.fround(outer) > 0 && Math.fround(outer) < 90 && Math.fround(inner) <= Math.fround(outer);
}

export function validSceneLighting(value: unknown): value is SceneLighting {
    if (!record(value) || Object.keys(value).some(key => !['local_shadow_light', 'probe_grid', 'exposure'].includes(key))) return false;
    const local = value['local_shadow_light'];
    return (local == null || (typeof local === 'string' && local.length > 0 && !/\s/.test(local))) &&
        (value['probe_grid'] == null || validCatalogAssetId(value['probe_grid'])) && validSceneExposure(value['exposure']);
}

function validSceneExposure(value: unknown): value is SceneExposure {
    if (!record(value)) return false;
    const count = Object.keys(value).length;
    if (value['mode'] === 'legacy') return count === 1;
    const compensation = value['compensation_ev'];
    if (!within(compensation, -8, 8)) return false;
    if (value['mode'] === 'manual') return count === 2;
    const min = value['min_ev'];
    const max = value['max_ev'];
    return value['mode'] === 'adaptive' && count === 6 && within(min, -8, 8) && within(max, min, 8) &&
        within(value['brighten_seconds'], 0.05, 10) && within(value['darken_seconds'], 0.05, 10);
}

function within(value: unknown, min: number, max: number): value is number {
    return typeof value === 'number' && value >= min && value <= max;
}

function record(value: unknown): value is Record<string, unknown> {
    return typeof value === 'object' && value !== null && !Array.isArray(value);
}
