import type {EntityKey, Vec3} from './editor.models';
import {validInputActionsId} from '../game-input/input-actions.models';
import {type SceneLighting, validSceneLighting} from './lighting.models';
import {type PostProcessSettings, postProcessActive, validPostProcess} from './post-process.models';
import {type VolumetricFog, validVolumetricFog} from './volumetric-fog.models';
import {type SceneAcoustics, validSceneAcoustics} from './scene-acoustics.models';

export type SkyBackground = {readonly kind: 'gradient'} | {readonly kind: 'panorama'; readonly image: string};

export interface SkySettings {
    readonly zenith: Vec3;
    readonly horizon: Vec3;
    readonly yaw_degrees: number;
    readonly background?: SkyBackground;
}

export interface SkyAttachment {
    readonly id: string;
    readonly enabled: boolean;
    readonly settings: SkySettings;
}

export interface SceneFog {
    readonly color_linear: Vec3;
    readonly density: number;
    readonly base_height: number;
    readonly height_falloff: number;
    readonly start_distance?: number;
}

export interface SceneEnvironment {
    readonly active_sky?: EntityKey | null;
    readonly ambient_linear?: Vec3;
    readonly sky_exposure_ev?: number;
    readonly fog?: SceneFog | null;
    readonly lighting?: SceneLighting | null;
    readonly post_process?: PostProcessSettings | null;
    readonly volumetric_fog?: VolumetricFog | null;
    readonly acoustics?: SceneAcoustics | null;
}

export const DEFAULT_AMBIENT: Vec3 = [0.25, 0.25, 0.25];
export const SKY_EXPOSURE_LIMIT = 8;

export interface SkyPanoramaAsset {
    readonly id: string;
    readonly path: string;
    readonly width: number;
    readonly height: number;
}

export interface SkyPanoramaScope {
    readonly workspaceGeneration: number;
    readonly nativeGeneration: number;
    readonly revision: number;
}

export const SKY_YAW_LIMIT = 360;
export const SKY_DEFAULT_ZENITH: Vec3 = [0.035, 0.075, 0.18];
export const SKY_DEFAULT_HORIZON: Vec3 = [0.3, 0.46, 0.65];

export function validSkyColor(value: unknown): value is Vec3 {
    return Array.isArray(value) && value.length === 3 && value.every(channel =>
        typeof channel === 'number' && Number.isFinite(channel) && channel >= 0 && channel <= 1);
}

export function validSkySettings(value: unknown): value is SkySettings {
    return record(value) && Object.keys(value).every(key =>
        key === 'zenith' || key === 'horizon' || key === 'yaw_degrees' || key === 'background') &&
        validSkyColor(value['zenith']) && validSkyColor(value['horizon']) &&
        typeof value['yaw_degrees'] === 'number' && Math.abs(value['yaw_degrees']) <= SKY_YAW_LIMIT &&
        (value['background'] === undefined || validSkyBackground(value['background']));
}

function validSkyBackground(value: unknown): value is SkyBackground {
    if (!record(value)) return false;
    return value['kind'] === 'gradient' && Object.keys(value).length === 1 ||
        value['kind'] === 'panorama' && Object.keys(value).length === 2 && validInputActionsId(value['image']);
}

export function validSkyAttachment(value: unknown): value is SkyAttachment {
    return record(value) && typeof value['id'] === 'string' && /^[A-Za-z0-9_-]{1,128}$/.test(value['id']) &&
        typeof value['enabled'] === 'boolean' && validSkySettings(value['settings']);
}

export function validSceneEnvironment(value: unknown): value is SceneEnvironment {
    return record(value) && Object.keys(value).every(key =>
            ['active_sky', 'ambient_linear', 'sky_exposure_ev', 'fog', 'lighting', 'post_process', 'volumetric_fog', 'acoustics'].includes(key)) &&
        (value['active_sky'] == null ||
            typeof value['active_sky'] === 'string' && value['active_sky'].length > 0 && !/\s/.test(value['active_sky'])) &&
        (value['ambient_linear'] === undefined || validSkyColor(value['ambient_linear'])) &&
        (value['sky_exposure_ev'] === undefined ||
            typeof value['sky_exposure_ev'] === 'number' && Math.abs(value['sky_exposure_ev']) <= SKY_EXPOSURE_LIMIT) &&
        (value['fog'] == null || validSceneFog(value['fog'])) &&
        (value['lighting'] == null || validSceneLighting(value['lighting'])) &&
        (value['post_process'] == null || (validPostProcess(value['post_process']) &&
            (!postProcessActive(value['post_process']) || (value['lighting']?.exposure.mode ?? 'legacy') !== 'legacy'))) &&
        (value['volumetric_fog'] == null || validVolumetricFog(value['volumetric_fog'])) &&
        (value['acoustics'] == null || validSceneAcoustics(value['acoustics']));
}

function validSceneFog(value: unknown): value is SceneFog {
    return record(value) && Object.keys(value).every(key => key === 'color_linear' || key === 'density' ||
            key === 'base_height' || key === 'height_falloff' || key === 'start_distance') &&
        validSkyColor(value['color_linear']) && inFogRange(value['density'], 0, 1) &&
        inFogRange(value['height_falloff'], 0, 1) && inFogRange(value['base_height'], -Infinity, Infinity) &&
        (value['start_distance'] === undefined || inFogRange(value['start_distance'], 0, Infinity));
}

function inFogRange(value: unknown, min: number, max: number): value is number {
    return typeof value === 'number' && Number.isFinite(value) && value >= min && value <= max;
}

export function validPanoramaPath(path: string): boolean {
    return path.length > 0 && path.length <= 1024 && !/[:\\\p{Cc}]/u.test(path) &&
        path.split('/').every(part => part !== '' && part !== '..' && part !== '.') &&
        path.toLowerCase().endsWith('.png');
}

export function readSkyPanoramas(value: unknown): readonly SkyPanoramaAsset[] {
    const seen = new Set<string>();
    if (!Array.isArray(value) || value.length > 4096 ||
        !value.every((asset: unknown) => {
            if (!record(asset) || !validInputActionsId(asset['id']) || seen.has(asset['id']) ||
                typeof asset['path'] !== 'string' || !validPanoramaPath(asset['path']) ||
                typeof asset['height'] !== 'number' || !Number.isInteger(asset['height']) ||
                asset['height'] < 1 || asset['height'] > 1024 || asset['width'] !== asset['height'] * 2) return false;
            seen.add(asset['id']);
            return true;
        })) {
        throw new Error('The editor returned an invalid sky panorama catalog.');
    }
    return value as readonly SkyPanoramaAsset[];
}

function record(value: unknown): value is Record<string, unknown> {
    return value !== null && typeof value === 'object' && !Array.isArray(value);
}
