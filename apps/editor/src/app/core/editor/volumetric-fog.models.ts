import type {Vec3} from './editor.models';

export type VolumetricQuality = 'low' | 'high';

export interface VolumetricFog {
    readonly tint_linear: Vec3;
    readonly density: number;
    readonly height_falloff: number;
    readonly base_height: number;
    readonly start_distance: number;
    readonly end_distance: number;
    readonly scattering_intensity: number;
    readonly phase_anisotropy: number;
    readonly quality: VolumetricQuality;
}

export const VOLUMETRIC_FOG_COMMAND = 'set_scene_volumetric_fog';

export function validVolumetricFog(value: unknown): value is VolumetricFog {
    if (typeof value !== 'object' || value === null || Array.isArray(value) || Object.keys(value).length !== 9) return false;
    const fog = value as Record<string, unknown>;
    const tint = fog['tint_linear'];
    const start = fog['start_distance'];
    const end = fog['end_distance'];
    return Array.isArray(tint) && tint.length === 3 && [...tint].every(channel => inRange(channel, 0, 1)) &&
        inRange(fog['density'], 0, 1) && inRange(fog['height_falloff'], 0, 1) && inRange(fog['scattering_intensity'], 0, 1) &&
        inRange(fog['base_height']) && inRange(start, 0) && inRange(end) && Math.fround(start) < Math.fround(end) &&
        inRange(fog['phase_anisotropy'], -0.8, 0.8) && (fog['quality'] === 'low' || fog['quality'] === 'high');
}

function inRange(value: unknown, min = -Infinity, max = Infinity): value is number {
    if (typeof value !== 'number') return false;
    const rounded = Math.fround(value);
    return Number.isFinite(rounded) && rounded >= Math.fround(min) && rounded <= Math.fround(max);
}
