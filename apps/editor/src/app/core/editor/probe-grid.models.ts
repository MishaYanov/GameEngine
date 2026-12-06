import type {SceneId, Vec3} from './editor.models';
import {validCatalogAssetId} from './asset-identity.models';

export interface ProbeGridLayout {
    readonly min: Vec3;
    readonly max: Vec3;
    readonly dimensions: Vec3;
}

export interface ProbeGridBakeScope {
    readonly scene_id: SceneId;
    readonly expected_generation: number;
    readonly expected_revision: number;
    readonly request_id: string;
}

export type ProbeGridBakeRequest = ProbeGridLayout & ProbeGridBakeScope;

export interface ProbeGridBakeResult {
    readonly asset_id: string;
    readonly samples: number;
}

export function probeSampleCount({dimensions: [x, y, z]}: ProbeGridLayout): number {
    return x * y * z;
}

export function readProbeGridBake(value: unknown, layout: ProbeGridLayout): ProbeGridBakeResult {
    if (typeof value !== 'object' || value === null || Array.isArray(value)) {
        throw new Error('The editor returned an invalid probe-grid bake result.');
    }
    const result = value as Record<string, unknown>;
    const samples = probeSampleCount(layout);
    if (Object.keys(result).length !== 2 || !validCatalogAssetId(result['asset_id']) || result['samples'] !== samples) {
        throw new Error('The editor returned an invalid probe-grid bake result.');
    }
    return {asset_id: result['asset_id'], samples};
}

export function readProbeGridCancel(value: unknown): boolean {
    if (typeof value !== 'boolean') throw new Error('The editor returned an invalid probe-grid cancellation.');
    return value;
}
