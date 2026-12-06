import type {EntityKey, SceneId, Vec3} from './editor.models';

export const MAX_ENVIRONMENT_PROFILES = 32;
export const MAX_ENVIRONMENT_KEYS = 64;
export const MAX_ENVIRONMENT_TICK = 0xffff_ffff;

export interface EnvironmentLibrary { readonly profiles?: readonly EnvironmentProfile[] }

export interface EnvironmentProfile {
    readonly id: EntityKey;
    readonly schema_version: 1;
    readonly duration_ticks: number;
    readonly start_phase_ticks: number;
    readonly members: readonly EnvironmentMember[];
    readonly keyframes: readonly EnvironmentKeyframe[];
}

export interface EnvironmentMember {
    readonly scene_id: SceneId;
    readonly sun?: EntityKey | null;
    readonly precipitation?: EntityKey | null;
    readonly cue_bindings?: Readonly<Record<string, EntityKey>>;
}

export interface EnvironmentKeyframe {
    readonly tick: number;
    readonly values: EnvironmentValues;
    readonly cue_slot?: EntityKey | null;
}

export interface EnvironmentValues {
    readonly sun_direction: Vec3;
    readonly sun_color: Vec3;
    readonly sun_intensity: number;
    readonly sky_zenith: Vec3;
    readonly sky_horizon: Vec3;
    readonly sky_exposure_ev: number;
    readonly ambient_linear: Vec3;
    readonly fog_density: number;
    readonly precipitation_scale: number;
    readonly wet_intensity: number;
}

export interface EnvironmentPreviewRequest {
    readonly scene_id: SceneId;
    readonly expected_generation: number;
    readonly expected_revision: number;
    readonly phase_ticks: number | null;
}

export interface EnvironmentPreview {
    readonly profile_id: EntityKey;
    readonly phase_ticks: number;
    readonly values: EnvironmentValues;
    readonly sun: EntityKey | null;
    readonly precipitation: EntityKey | null;
}

const utf8 = new TextEncoder();
export function validEnvironmentKey(value: unknown): value is string {
    return typeof value === 'string' && value.length > 0 && value.length <= 256 &&
        !/[\p{White_Space}\p{Cc}]/u.test(value) && utf8.encode(value).length <= 256;
}

export function validEnvironmentLibrary(value: unknown, scenes: ReadonlySet<SceneId>, instances: readonly unknown[]): boolean {
    if (!record(value) || Object.keys(value).some(key => key !== 'profiles')) return false;
    const profiles = value['profiles'];
    if (profiles === undefined) return true;
    if (!Array.isArray(profiles) || profiles.length > MAX_ENVIRONMENT_PROFILES) return false;
    const ids = new Set<string>();
    const members = new Set<SceneId>();
    return profiles.every((profile: unknown) => {
        if (!record(profile) || Object.keys(profile).length !== 6 || profile['schema_version'] !== 1 ||
            !validEnvironmentKey(profile['id']) || ids.has(profile['id'])) return false;
        ids.add(profile['id']);
        const duration = profile['duration_ticks'];
        const keys = profile['keyframes'];
        const bindings = profile['members'];
        if (!tick(duration) || duration === 0 || !tick(profile['start_phase_ticks']) || profile['start_phase_ticks'] >= duration ||
            !Array.isArray(keys) || keys.length === 0 || keys.length > MAX_ENVIRONMENT_KEYS ||
            !Array.isArray(bindings) || bindings.length === 0 || bindings.length > scenes.size) return false;
        let previous = -1;
        const slots = new Set<string>();
        for (const keyframe of keys) {
            if (!record(keyframe) || Object.keys(keyframe).some(key => !['tick', 'values', 'cue_slot'].includes(key)) ||
                !tick(keyframe['tick']) || keyframe['tick'] <= previous || keyframe['tick'] >= duration ||
                !validEnvironmentValues(keyframe['values'])) return false;
            previous = keyframe['tick'];
            const slot = keyframe['cue_slot'];
            if (slot != null) {
                if (!validEnvironmentKey(slot)) return false;
                slots.add(slot);
            }
        }
        return bindings.every((member: unknown) => validMember(member, scenes, members, slots, instances));
    });
}

function validMember(value: unknown, scenes: ReadonlySet<SceneId>, members: Set<SceneId>,
                     slots: ReadonlySet<string>, instances: readonly unknown[]): boolean {
    if (!record(value) || Object.keys(value).some(key => !['scene_id', 'sun', 'precipitation', 'cue_bindings'].includes(key))) return false;
    const scene = value['scene_id'];
    if (typeof scene !== 'string' || !scenes.has(scene) || members.has(scene) ||
        (value['sun'] != null && !validEnvironmentKey(value['sun'])) ||
        (value['precipitation'] != null && !validEnvironmentKey(value['precipitation']))) return false;
    members.add(scene);
    const cues = value['cue_bindings'];
    return cues === undefined || (record(cues) && Object.keys(cues).length <= slots.size && Object.entries(cues).every(([slot, id]) =>
        slots.has(slot) && validEnvironmentKey(id) && instances.some(instance =>
            record(instance) && instance['id'] === id && instance['scene_id'] === scene)));
}

export function readEnvironmentPreview(value: unknown, phase: number | null): EnvironmentPreview | null {
    if (phase === null && value === null) return null;
    if (phase !== null && record(value) && Object.keys(value).length === 5 && validEnvironmentKey(value['profile_id']) &&
        value['phase_ticks'] === phase && validEnvironmentValues(value['values']) &&
        (value['sun'] === null || validEnvironmentKey(value['sun'])) &&
        (value['precipitation'] === null || validEnvironmentKey(value['precipitation']))) {
        return {profile_id: value['profile_id'], phase_ticks: phase, values: value['values'], sun: value['sun'], precipitation: value['precipitation']};
    }
    throw new Error('The editor returned an invalid environment preview.');
}

export function validEnvironmentValues(value: unknown): value is EnvironmentValues {
    if (!record(value) || Object.keys(value).length !== 10) return false;
    const direction = value['sun_direction'];
    return Array.isArray(direction) && direction.length === 3 && [...direction].every(channel => range(channel)) &&
        direction.some(channel => Math.fround(channel) !== 0) &&
        ['sun_color', 'sky_zenith', 'sky_horizon', 'ambient_linear'].every(key => color(value[key])) &&
        range(value['sun_intensity'], 0, 1_000_000) && range(value['sky_exposure_ev'], -8, 8) &&
        ['fog_density', 'precipitation_scale', 'wet_intensity'].every(key => range(value[key], 0, 1));
}

function record(value: unknown): value is Record<string, unknown> {
    return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function range(value: unknown, min = -Infinity, max = Infinity): value is number {
    return typeof value === 'number' && Number.isFinite(Math.fround(value)) && value >= min && value <= max;
}

function color(value: unknown): boolean {
    return Array.isArray(value) && value.length === 3 && [...value].every(channel => range(channel, 0, 1));
}

function tick(value: unknown): value is number {
    return range(value, 0, MAX_ENVIRONMENT_TICK) && Number.isInteger(value);
}
