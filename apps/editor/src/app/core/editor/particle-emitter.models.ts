import {validInputActionsId} from '../game-input/input-actions.models';
import {parseF32} from './authoring-number';

export type ParticleSimulationSpace = 'world' | 'object';
export type ParticleEmissionDirection = 'up' | 'down';
export type ParticleSpriteBlend = 'cutout' | 'alpha';
export type ParticleSpritePlayback = 'once' | 'loop';

export const MAX_PARTICLE_LIFETIME_KEYS = 8;
export const MAX_PARTICLE_SHEET_AXIS = 16;
export const MAX_PARTICLE_SHEET_FPS = 60;

export interface ParticleSpriteSheet {
    readonly columns: number;
    readonly rows: number;
    readonly frame_count: number;
    readonly frames_per_second: number;
    readonly playback: ParticleSpritePlayback;
}

export interface ParticleVariation {
    readonly speed: number;
    readonly lifetime: number;
    readonly size: number;
    readonly rotation_degrees: number;
}

export interface ParticleLifetimeKey {
    readonly time: number;
    readonly size_scale: number;
    readonly color: readonly [number, number, number];
    readonly opacity: number;
}

export interface ParticleEmitterSettings {
    readonly rate_per_second: number;
    readonly lifetime_seconds: number;
    readonly speed: number;
    readonly spread_degrees: number;
    readonly spawn_radius?: number;
    readonly simulation_space?: ParticleSimulationSpace;
    readonly emission_direction?: ParticleEmissionDirection;
    readonly gravity: number;
    readonly size: number;
    readonly color: readonly [number, number, number];
    readonly lifetime_curve?: readonly ParticleLifetimeKey[];
    readonly seed: number;
    readonly sprite_asset_id?: string;
    readonly sprite_blend?: ParticleSpriteBlend;
    readonly sprite_sheet?: ParticleSpriteSheet;
    readonly variation?: ParticleVariation;
    readonly linger_on_despawn?: boolean;
    readonly environment_time?: boolean;
    readonly pool_capacity?: number;
    readonly collision?: {readonly layers: number; readonly mask: number; readonly require_open_sky: boolean};
}

export interface ParticleCollisionDraft {
    pooled: boolean;
    capacity: string;
    collides: boolean;
    layers: string;
    mask: string;
    sky: boolean;
}

export function particleCollisionDraft(settings: ParticleEmitterSettings): ParticleCollisionDraft {
    return {
        pooled: settings.pool_capacity !== undefined, capacity: String(settings.pool_capacity ?? 128),
        collides: settings.collision !== undefined, layers: String(settings.collision?.layers ?? 1),
        mask: String(settings.collision?.mask ?? 0xffffffff), sky: settings.collision?.require_open_sky ?? false,
    };
}

function uint(value: unknown, min: number, max: number): boolean {
    return typeof value === 'number' && Number.isInteger(value) && value >= min && value <= max;
}

export function particleCollisionSettings(draft: ParticleCollisionDraft): Pick<ParticleEmitterSettings, 'pool_capacity' | 'collision'> | null {
    const capacity = Number(draft.capacity);
    const layers = Number(draft.layers);
    const mask = Number(draft.mask);
    if (draft.pooled && (!draft.capacity.trim() || !uint(capacity, 1, 192))) return null;
    if (draft.collides && (!draft.layers.trim() || !draft.mask.trim() || !uint(layers, 0, 0xffffffff) || !uint(mask, 0, 0xffffffff))) return null;
    return {
        ...(draft.pooled ? {pool_capacity: capacity} : {}),
        ...(draft.collides ? {collision: {layers, mask, require_open_sky: draft.sky}} : {}),
    };
}

export interface ParticleEmitterComponent {
    readonly id: string;
    readonly enabled: boolean;
    readonly settings: ParticleEmitterSettings;
}

export interface ParticleBurstSettings {
    readonly count: number;
    readonly settings: ParticleEmitterSettings;
}

export interface ParticleMotionDraft {
    simulation_space: ParticleSimulationSpace | '';
    emission_direction: ParticleEmissionDirection;
}

export function particleMotionDraft(settings: ParticleEmitterSettings): ParticleMotionDraft {
    return {
        simulation_space: settings.simulation_space ?? '',
        emission_direction: settings.emission_direction ?? 'up',
    };
}

export function particleMotionSettings(draft: ParticleMotionDraft) {
    return {
        ...(draft.simulation_space === '' ? {} : {simulation_space: draft.simulation_space}),
        ...(draft.emission_direction === 'up' ? {} : {emission_direction: draft.emission_direction}),
    };
}

export function particleSpaceHint(space: ParticleMotionDraft['simulation_space']): string {
    switch (space) {
        case 'object':
            return 'Particles move and rotate with the emitter.';
        case 'world':
            return 'Particles launch along the world axes and move independently of the emitter.';
        case '':
            return 'The emitter’s rotation sets the launch angle. Particles then stay in world space.';
    }
}

export interface ParticleSpawnDraft {
    shape: 'point' | 'disc';
    radius: string;
}

const MAX_SPAWN_RADIUS = 1000;
export const PARTICLE_SPAWN_RADIUS_ERROR = 'Enter a radius greater than 0 and at most 1,000 meters.';

export function particleSpawnDraft(radius = 0): ParticleSpawnDraft {
    return radius > 0 ? {shape: 'disc', radius: String(radius)} : {shape: 'point', radius: '1'};
}

/** Zero represents Point. Null indicates invalid input for Disc. */
export function particleSpawnRadius(draft: ParticleSpawnDraft): number | null {
    if (draft.shape === 'point') return 0;
    const radius = parseF32(draft.radius);
    return radius !== null && radius > 0 && radius <= MAX_SPAWN_RADIUS ? radius : null;
}

export const DEFAULT_PARTICLE_EMITTER: ParticleEmitterSettings = {
    rate_per_second: 32,
    lifetime_seconds: 1.8,
    speed: 2,
    spread_degrees: 28,
    gravity: 0.5,
    size: 0.15,
    color: [1, 0.35, 0.08],
    seed: 1,
};

export const PARTICLE_NUMBER_FIELDS = [
    {key: 'rate_per_second', label: 'Emission rate (per second)', min: 0, max: 128},
    {key: 'lifetime_seconds', label: 'Lifetime (seconds)', min: 0.05, max: 10},
    {key: 'speed', label: 'Launch speed', min: 0, max: 40},
    {key: 'spread_degrees', label: 'Spread (degrees)', min: 0, max: 90},
    {key: 'gravity', label: 'Vertical acceleration', min: -30, max: 30},
    {key: 'size', label: 'Base size', min: 0.01, max: 2},
    {key: 'seed', label: 'Random seed', min: 0, max: 4_294_967_295},
] as const;

export type ParticleNumberKey = typeof PARTICLE_NUMBER_FIELDS[number]['key'];

export function validParticleSpriteSheet(value: unknown): value is ParticleSpriteSheet {
    return isRecord(value) && Object.keys(value).length === 5 &&
        typeof value['columns'] === 'number' && uint(value['columns'], 1, MAX_PARTICLE_SHEET_AXIS) &&
        typeof value['rows'] === 'number' && uint(value['rows'], 1, MAX_PARTICLE_SHEET_AXIS) &&
        uint(value['frame_count'], 1, value['columns'] * value['rows']) &&
        inRange(value['frames_per_second'], 1, MAX_PARTICLE_SHEET_FPS) &&
        (value['playback'] === 'once' || value['playback'] === 'loop');
}

export function validParticleVariation(value: unknown): value is ParticleVariation {
    return isRecord(value) && Object.keys(value).length === 4 &&
        inRange(value['speed'], 0, 1) && inRange(value['lifetime'], 0, 1) &&
        inRange(value['size'], 0, 1) && inRange(value['rotation_degrees'], 0, 180);
}

export function validParticleEmitterSettings(value: unknown): value is ParticleEmitterSettings {
    if (!isRecord(value) || Object.keys(value).some(key => key !== 'color' &&
        key !== 'sprite_asset_id' && key !== 'linger_on_despawn' && key !== 'environment_time' && key !== 'spawn_radius' &&
        key !== 'simulation_space' && key !== 'emission_direction' && key !== 'pool_capacity' && key !== 'collision' && key !== 'lifetime_curve' &&
        key !== 'sprite_blend' && key !== 'sprite_sheet' && key !== 'variation' &&
        !PARTICLE_NUMBER_FIELDS.some(field => field.key === key))) return false;
    const color = value['color'];
    const collision = value['collision'];
    if (value['pool_capacity'] !== undefined && !uint(value['pool_capacity'], 1, 192)) return false;
    if (collision !== undefined && (!isRecord(collision) || Object.keys(collision).length !== 3 ||
        !uint(collision['layers'], 0, 0xffffffff) || !uint(collision['mask'], 0, 0xffffffff) ||
        typeof collision['require_open_sky'] !== 'boolean')) return false;
    return PARTICLE_NUMBER_FIELDS.every(({key, min, max}) => {
        const field = value[key];
        return key === 'seed'
            ? typeof field === 'number' && Number.isInteger(field) && field >= min && field <= max
            : inRange(field, min, max);
        }) && Array.isArray(color) && color.length === 3 && color.every(channel => inRange(channel, 0, 1)) &&
        (value['spawn_radius'] === undefined || inRange(value['spawn_radius'], 0, MAX_SPAWN_RADIUS)) &&
        (value['simulation_space'] === undefined || value['simulation_space'] === 'world' ||
            value['simulation_space'] === 'object') &&
        (value['emission_direction'] === undefined || value['emission_direction'] === 'up' ||
            value['emission_direction'] === 'down') &&
        (value['sprite_asset_id'] === undefined || validInputActionsId(value['sprite_asset_id'])) &&
        (value['sprite_blend'] === undefined || value['sprite_blend'] === 'cutout' || value['sprite_blend'] === 'alpha') &&
        (value['sprite_sheet'] === undefined || (value['sprite_asset_id'] !== undefined &&
            validParticleSpriteSheet(value['sprite_sheet']))) &&
        (value['variation'] === undefined || validParticleVariation(value['variation'])) &&
        (value['lifetime_curve'] === undefined || validParticleLifetimeCurve(value['lifetime_curve'])) &&
        (value['environment_time'] === undefined || typeof value['environment_time'] === 'boolean') &&
        (value['linger_on_despawn'] === undefined || typeof value['linger_on_despawn'] === 'boolean');
}

export function validParticleLifetimeCurve(value: unknown): value is readonly ParticleLifetimeKey[] {
    if (!Array.isArray(value) || value.length < 2 || value.length > MAX_PARTICLE_LIFETIME_KEYS) return false;
    let previous = -1;
    for (const key of value) {
        if (!isRecord(key) || Object.keys(key).length !== 4 || typeof key['time'] !== 'number' ||
            !inRange(key['size_scale'], 0, 4) || !inRange(key['opacity'], 0, 1) ||
            !Array.isArray(key['color']) || key['color'].length !== 3 || !key['color'].every(channel => inRange(channel, 0, 1))) return false;
        const time = Math.fround(key['time']);
        if (!(time >= 0 && time <= 1 && time > previous) || (previous === -1 && time !== 0)) return false;
        previous = time;
    }
    return previous === 1;
}

export function particleAppearanceAt(settings: ParticleEmitterSettings, age: number): ParticleLifetimeKey {
    const time = Math.min(1, Math.max(0, age));
    const keys = settings.lifetime_curve;
    if (!keys) return {time, size_scale: 1 - 0.75 * time, color: settings.color, opacity: 1};
    const index = keys.findIndex(key => key.time >= time);
    const right = index < 0 ? keys.length - 1 : Math.max(1, index);
    const from = keys[right - 1], to = keys[right];
    const fraction = Math.min(1, Math.max(0, (time - from.time) / (to.time - from.time)));
    const mix = (start: number, end: number) => start + (end - start) * fraction;
    return {
        time, size_scale: mix(from.size_scale, to.size_scale), opacity: mix(from.opacity, to.opacity),
        color: [mix(from.color[0], to.color[0]), mix(from.color[1], to.color[1]), mix(from.color[2], to.color[2])],
    };
}

export function validParticleEmitterComponent(value: unknown): value is ParticleEmitterComponent {
    return isRecord(value) && Object.keys(value).length === 3 &&
        typeof value['id'] === 'string' && /^[A-Za-z0-9_-]{1,128}$/.test(value['id']) &&
        typeof value['enabled'] === 'boolean' && validParticleEmitterSettings(value['settings']);
}

export function validParticleBurstSettings(value: unknown): value is ParticleBurstSettings {
    return isRecord(value) && Object.keys(value).length === 2 && typeof value['count'] === 'number' &&
        Number.isInteger(value['count']) && value['count'] >= 1 && value['count'] <= 192 &&
        validParticleEmitterSettings(value['settings']);
}

function inRange(value: unknown, minimum: number, maximum: number): boolean {
    if (typeof value !== 'number') return false;
    const float = Math.fround(value);
    return float >= Math.fround(minimum) && float <= Math.fround(maximum);
}

function isRecord(value: unknown): value is Record<string, unknown> {
    return typeof value === 'object' && value !== null && !Array.isArray(value);
}
