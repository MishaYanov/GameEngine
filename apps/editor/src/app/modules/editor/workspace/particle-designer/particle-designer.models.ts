import type {ParticleEmitterSettings} from '../../../../core/editor/editor.models';
import {
    PARTICLE_NUMBER_FIELDS,
    particleMotionDraft,
    type ParticleCollisionDraft, particleCollisionDraft, particleCollisionSettings,
    type ParticleMotionDraft,
    type ParticleLifetimeKey,
    particleMotionSettings,
    type ParticleNumberKey,
    type ParticleSpawnDraft,
    particleSpawnDraft,
    particleSpawnRadius,
    validParticleEmitterSettings,
    validParticleLifetimeCurve,
} from '../../../../core/editor/particle-emitter.models';
import {parseF32} from '../../../../core/editor/authoring-number';

export type ParticleLifetimeKeyDraft = Record<'time' | 'size_scale' | 'red' | 'green' | 'blue' | 'opacity', string>;

export type ParticleDraft = Record<ParticleNumberKey | 'color' | 'sprite_asset_id', string> & {
    linger_on_despawn: boolean;
    spawn: ParticleSpawnDraft;
    motion: ParticleMotionDraft;
    physics: ParticleCollisionDraft;
    use_curve: boolean;
    lifetime_keys: readonly ParticleLifetimeKeyDraft[];
};
export const PARTICLE_FIELDS = PARTICLE_NUMBER_FIELDS;

export const PARTICLE_PRESETS = [
    {
        label: 'Embers', settings: {
            rate_per_second: 26, lifetime_seconds: 2.2, speed: 1.1, spread_degrees: 24,
            gravity: 1, size: .14, color: [1, .35, .08], seed: 851,
        }
    },
    {
        label: 'Fountain', settings: {
            rate_per_second: 60, lifetime_seconds: 1.8, speed: 7, spread_degrees: 32,
            gravity: -9.8, size: .17, color: [.18, .75, 1], seed: 502,
        }
    },
    {
        label: 'Sparks', settings: {
            rate_per_second: 96, lifetime_seconds: .65, speed: 5.5, spread_degrees: 75,
            gravity: -5, size: .1, color: [1, .78, .19], seed: 29,
        }
    },
] as const satisfies readonly { label: string; settings: ParticleEmitterSettings }[];

export function particlePresetLabel(settings: ParticleEmitterSettings): string {
    if (settings.lifetime_curve) return '';
    return PARTICLE_PRESETS.find(({settings: preset}) =>
        PARTICLE_FIELDS.every(({key}) => key === 'seed' ? settings[key] === preset[key]
            : Math.fround(settings[key]) === Math.fround(preset[key])) &&
        settings.color.every((channel, index) => Math.fround(channel) === Math.fround(preset.color[index])),
    )?.label ?? '';
}

function colorToHex(color: ParticleEmitterSettings['color']): string {
    return '#' + color.map(channel => Math.round(channel * 255).toString(16).padStart(2, '0')).join('');
}

export function lifetimeKeyDraft(key: ParticleLifetimeKey): ParticleLifetimeKeyDraft {
    return {time: String(key.time), size_scale: String(key.size_scale), opacity: String(key.opacity),
        red: String(key.color[0]), green: String(key.color[1]), blue: String(key.color[2])};
}

export function lifetimeCurveFromDraft(keys: readonly ParticleLifetimeKeyDraft[]): readonly ParticleLifetimeKey[] | null {
    const parsed = keys.map(key => ({time: parseF32(key.time), size_scale: parseF32(key.size_scale),
        opacity: parseF32(key.opacity), color: [parseF32(key.red), parseF32(key.green), parseF32(key.blue)]}));
    return validParticleLifetimeCurve(parsed) ? parsed : null;
}

export function draftFromSettings(settings: ParticleEmitterSettings): ParticleDraft {
    return {
        rate_per_second: String(settings.rate_per_second),
        lifetime_seconds: String(settings.lifetime_seconds),
        speed: String(settings.speed),
        spread_degrees: String(settings.spread_degrees),
        gravity: String(settings.gravity),
        size: String(settings.size),
        seed: String(settings.seed),
        color: colorToHex(settings.color),
        sprite_asset_id: settings.sprite_asset_id ?? '',
        linger_on_despawn: settings.linger_on_despawn ?? false,
        spawn: particleSpawnDraft(settings.spawn_radius),
        motion: particleMotionDraft(settings),
        physics: particleCollisionDraft(settings),
        use_curve: settings.lifetime_curve !== undefined,
        lifetime_keys: (settings.lifetime_curve ?? [
            {time: 0, size_scale: 1, color: settings.color, opacity: 1},
            {time: 1, size_scale: 0.25, color: settings.color, opacity: 1},
        ]).map(lifetimeKeyDraft),
    };
}

export function draftFieldError(draft: ParticleDraft, field: typeof PARTICLE_FIELDS[number]): string | null {
    const value = Number(draft[field.key]);
    const whole = field.key === 'seed';
    const compared = whole ? value : Math.fround(value);
    const minimum = whole ? field.min : Math.fround(field.min);
    const maximum = whole ? field.max : Math.fround(field.max);
    if (!draft[field.key].trim() || !Number.isFinite(compared) || compared < minimum ||
        compared > maximum || (whole && !Number.isInteger(value))) {
        return `Enter ${whole ? 'a whole number' : 'a number'} from ${field.min} to ${field.max}.`;
    }
    return null;
}

export function settingsFromDraft(
    draft: ParticleDraft,
    exactColor: ParticleEmitterSettings['color'],
): ParticleEmitterSettings | null {
    const spawnRadius = particleSpawnRadius(draft.spawn);
    const physics = particleCollisionSettings(draft.physics);
    const lifetime_curve = draft.use_curve ? lifetimeCurveFromDraft(draft.lifetime_keys) : undefined;
    if (!physics || spawnRadius === null || lifetime_curve === null || PARTICLE_FIELDS.some(field => draftFieldError(draft, field)) ||
        !/^#[a-f0-9]{6}$/i.test(draft.color)) return null;
    const color = draft.color.toLowerCase();
    const channel = (index: number) => Number.parseInt(color.slice(index, index + 2), 16) / 255;
    const settings: ParticleEmitterSettings = {
        rate_per_second: Number(draft.rate_per_second),
        lifetime_seconds: Number(draft.lifetime_seconds),
        speed: Number(draft.speed),
        spread_degrees: Number(draft.spread_degrees),
        gravity: Number(draft.gravity),
        size: Number(draft.size),
        seed: Number(draft.seed),
        color: color === colorToHex(exactColor) ? exactColor : [channel(1), channel(3), channel(5)],
        ...(spawnRadius ? {spawn_radius: spawnRadius} : {}),
        ...particleMotionSettings(draft.motion),
        ...physics,
        ...(lifetime_curve ? {lifetime_curve} : {}),
        ...(draft.sprite_asset_id === '' ? {} : {sprite_asset_id: draft.sprite_asset_id}),
        ...(draft.linger_on_despawn ? {linger_on_despawn: true} : {}),
    };
    return validParticleEmitterSettings(settings) ? settings : null;
}

export function sameParticleSettings(first: ParticleEmitterSettings, second: ParticleEmitterSettings): boolean {
    return PARTICLE_FIELDS.every(({key}) => first[key] === second[key]) &&
        first.color.every((channel, index) => channel === second.color[index]) &&
        (first.spawn_radius ?? 0) === (second.spawn_radius ?? 0) &&
        first.simulation_space === second.simulation_space &&
        (first.emission_direction ?? 'up') === (second.emission_direction ?? 'up') &&
        first.sprite_asset_id === second.sprite_asset_id && first.pool_capacity === second.pool_capacity &&
        first.collision?.layers === second.collision?.layers && first.collision?.mask === second.collision?.mask &&
        first.collision?.require_open_sky === second.collision?.require_open_sky &&
        sameCurve(first.lifetime_curve, second.lifetime_curve) &&
        Boolean(first.linger_on_despawn) === Boolean(second.linger_on_despawn);
}

function sameCurve(a: ParticleEmitterSettings['lifetime_curve'], b: ParticleEmitterSettings['lifetime_curve']): boolean {
    if (a === undefined || b === undefined) return a === b;
    const same = (left: number, right: number) => Math.fround(left) === Math.fround(right);
    return a.length === b.length && a.every((key, index) => {
        const other = b[index];
        return same(key.time, other.time) && same(key.size_scale, other.size_scale) && same(key.opacity, other.opacity) &&
            key.color.every((channel, axis) => same(channel, other.color[axis]));
    });
}
