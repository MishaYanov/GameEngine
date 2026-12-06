import {parseF32} from '../../../../core/editor/authoring-number';
import type {SceneId, Vec3} from '../../../../core/editor/editor.models';
import {
    type EnvironmentKeyframe, type EnvironmentMember, type EnvironmentProfile, type EnvironmentValues,
    MAX_ENVIRONMENT_TICK, validEnvironmentKey,
} from '../../../../core/editor/environment-profiles.models';

export type EnvironmentVectorField = 'sun_direction' | 'sun_color' | 'sky_zenith' | 'sky_horizon' | 'ambient_linear';
export type EnvironmentScalarField = Exclude<keyof EnvironmentValues, EnvironmentVectorField>;
type TripleDraft = {x: string; y: string; z: string};

export interface KeyframeDraft {
    tick: string;
    cueSlot: string;
    vectors: Record<EnvironmentVectorField, TripleDraft>;
    scalars: Record<EnvironmentScalarField, string>;
}

export interface EnvironmentProfileDraft {
    id: string;
    duration: string;
    phase: string;
    members: readonly EnvironmentMember[];
    keyframes: readonly KeyframeDraft[];
}

export const environmentVectors = [
    {key: 'sun_direction', label: 'Sun direction', color: false},
    {key: 'sun_color', label: 'Sun color', color: true},
    {key: 'sky_zenith', label: 'Sky zenith', color: true},
    {key: 'sky_horizon', label: 'Sky horizon', color: true},
    {key: 'ambient_linear', label: 'Ambient fill', color: true},
] as const satisfies readonly {key: EnvironmentVectorField; label: string; color: boolean}[];

export const environmentScalars = [
    {key: 'sun_intensity', label: 'Sun intensity', min: 0, max: 1_000_000},
    {key: 'sky_exposure_ev', label: 'Sky exposure (EV)', min: -8, max: 8},
    {key: 'fog_density', label: 'Fog density', min: 0, max: 1},
    {key: 'precipitation_scale', label: 'Precipitation scale', min: 0, max: 1},
    {key: 'wet_intensity', label: 'Wet surface intensity', min: 0, max: 1},
] as const satisfies readonly {key: EnvironmentScalarField; label: string; min: number; max: number}[];

const defaultValues: EnvironmentValues = {
    sun_direction: [0, -1, -1], sun_color: [1, 0.9, 0.75], sun_intensity: 2,
    sky_zenith: [0.035, 0.075, 0.18], sky_horizon: [0.3, 0.46, 0.65], sky_exposure_ev: 0,
    ambient_linear: [0.25, 0.25, 0.25], fog_density: 0, precipitation_scale: 0, wet_intensity: 0,
};

export function environmentProfileDraft(profile: EnvironmentProfile): EnvironmentProfileDraft {
    return {id: profile.id, duration: String(profile.duration_ticks), phase: String(profile.start_phase_ticks),
        members: profile.members, keyframes: profile.keyframes.map(keyframeDraft)};
}

export function newEnvironmentDraft(id: string, scene: SceneId | null, fixedHz: number): EnvironmentProfileDraft {
    return {id, duration: String(Math.max(1, Math.min(MAX_ENVIRONMENT_TICK, Math.round(fixedHz * 60)))), phase: '0',
        members: scene === null ? [] : [{scene_id: scene}], keyframes: [keyframeDraft({tick: 0, values: defaultValues})]};
}

export function environmentTick(text: string, max = MAX_ENVIRONMENT_TICK): number | null {
    const value = text.trim();
    return /^\d{1,10}$/.test(value) && Number(value) <= max ? Number(value) : null;
}

export function environmentFromDraft(draft: EnvironmentProfileDraft): EnvironmentProfile {
    if (!validEnvironmentKey(draft.id)) throw new Error('Enter a profile ID of up to 256 bytes without spaces.');
    const duration = environmentTick(draft.duration);
    const phase = duration == null ? null : environmentTick(draft.phase, duration - 1);
    if (duration === null || duration === 0 || phase === null) {
        throw new Error('Use a positive cycle duration and a whole starting phase inside that cycle.');
    }
    if (!draft.members.length) throw new Error('Add at least one member scene.');
    let last = -1;
    const keyframes = draft.keyframes.map((key, index): EnvironmentKeyframe => {
        const tick = environmentTick(key.tick, duration - 1);
        if (tick == null || tick <= last) throw new Error('Use distinct, increasing keyframe ticks inside the cycle.');
        last = tick;
        try {
            const vectors = Object.fromEntries(environmentVectors.map(field =>
                [field.key, vector(key.vectors[field.key], field.label, field.color)])) as Record<EnvironmentVectorField, Vec3>;
            if (vectors.sun_direction.every(axis => Math.fround(axis) === 0)) throw new Error('Sun direction must be nonzero.');
            const scalars = Object.fromEntries(environmentScalars.map(field => [field.key, number(key.scalars[field.key], field.label,
                field.min, field.max)])) as Record<EnvironmentScalarField, number>;
            const slot = key.cueSlot.trim();
            if (slot && !validEnvironmentKey(slot)) throw new Error('Cue slot IDs cannot contain spaces or exceed 256 bytes.');
            return {tick, values: {...vectors, ...scalars}, ...(slot ? {cue_slot: slot} : {})};
        } catch (error) {
            throw new Error(`Keyframe ${index + 1}. ${error instanceof Error ? error.message : String(error)}`);
        }
    });
    const slots = new Set(keyframes.map(frame => frame.cue_slot));
    const members = draft.members.map(member => {
        const cues = Object.entries(member.cue_bindings ?? {}).filter(([slot]) => slots.has(slot));
        return {scene_id: member.scene_id, ...(member.sun ? {sun: member.sun} : {}),
            ...(member.precipitation ? {precipitation: member.precipitation} : {}),
            ...(cues.length ? {cue_bindings: Object.fromEntries(cues)} : {})};
    });
    return {id: draft.id, schema_version: 1, duration_ticks: duration, start_phase_ticks: phase, members, keyframes};
}

function keyframeDraft(keyframe: EnvironmentKeyframe): KeyframeDraft {
    const {values} = keyframe;
    return {tick: String(keyframe.tick), cueSlot: keyframe.cue_slot ?? '',
        vectors: Object.fromEntries(environmentVectors.map(({key}) => {
            const [x, y, z] = values[key];
            return [key, {x: String(x), y: String(y), z: String(z)}];
        })) as Record<EnvironmentVectorField, TripleDraft>,
        scalars: Object.fromEntries(environmentScalars.map(({key}) => [key, String(values[key])])) as Record<EnvironmentScalarField, string>,
    };
}

function vector(value: TripleDraft, label: string, color: boolean): Vec3 {
    const min = color ? 0 : -Infinity;
    const max = color ? 1 : Infinity;
    return [number(value.x, label, min, max), number(value.y, label, min, max), number(value.z, label, min, max)];
}

function number(raw: string, label: string, min: number, max: number): number {
    const value = parseF32(raw);
    if (value !== null && value >= min && value <= max) return value;
    throw new Error(Number.isFinite(min) ? `${label} must be from ${min} to ${max}.` : `${label} must be finite.`);
}
