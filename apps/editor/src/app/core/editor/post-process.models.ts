import type {Vec3} from './editor.models';

export const POST_PROCESS_COMMAND = 'set_scene_post_process';

export interface PostProcessSettings {
    readonly saturation: number;
    readonly contrast: number;
    readonly tint: Vec3;
    readonly vignette: number;
    readonly bloom_intensity: number;
    readonly bloom_threshold: number;
}

export const NEUTRAL_POST_PROCESS: PostProcessSettings = {
    saturation: 1, contrast: 1, tint: [1, 1, 1], vignette: 0, bloom_intensity: 0, bloom_threshold: 1,
};

export const POST_PROCESS_LIMITS = {
    saturation: 2, contrast: 2, tint: 2, vignette: 1, bloom_intensity: 2, bloom_threshold: 16,
} as const satisfies Record<keyof PostProcessSettings, number>;

export function validPostProcess(value: unknown): value is PostProcessSettings {
    if (typeof value !== 'object' || value === null || Array.isArray(value) ||
        Object.keys(value).length !== Object.keys(POST_PROCESS_LIMITS).length) return false;
    const profile = value as Record<string, unknown>;
    return Object.entries(POST_PROCESS_LIMITS).every(([key, maximum]) => {
        const field = profile[key];
        const within = (entry: unknown) => typeof entry === 'number' && entry >= 0 && entry <= maximum;
        return key === 'tint' ? Array.isArray(field) && field.length === 3 && field.every(within) : within(field);
    });
}

/** Bloom threshold alone makes no visible change and does not require HDR exposure. */
export function postProcessActive(value: PostProcessSettings | null): boolean {
    return value !== null && (value.saturation !== 1 || value.contrast !== 1 ||
        value.tint.some(channel => channel !== 1) || value.vignette !== 0 || value.bloom_intensity !== 0);
}
