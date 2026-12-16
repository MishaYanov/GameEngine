import {parseF32} from '../../../../core/editor/authoring-number';
import {
    NEUTRAL_POST_PROCESS, POST_PROCESS_LIMITS, type PostProcessSettings,
} from '../../../../core/editor/post-process.models';

export const POST_PROCESS_FIELDS = [
    {key: 'saturation', label: 'Saturation', max: POST_PROCESS_LIMITS.saturation},
    {key: 'contrast', label: 'Contrast', max: POST_PROCESS_LIMITS.contrast},
    {key: 'red', label: 'Red tint', max: POST_PROCESS_LIMITS.tint},
    {key: 'green', label: 'Green tint', max: POST_PROCESS_LIMITS.tint},
    {key: 'blue', label: 'Blue tint', max: POST_PROCESS_LIMITS.tint},
    {key: 'vignette', label: 'Vignette', max: POST_PROCESS_LIMITS.vignette},
    {key: 'bloomIntensity', label: 'Bloom intensity', max: POST_PROCESS_LIMITS.bloom_intensity},
    {key: 'bloomThreshold', label: 'Bloom threshold', max: POST_PROCESS_LIMITS.bloom_threshold},
] as const;

type Field = typeof POST_PROCESS_FIELDS[number]['key'];
type Draft = Record<Field, string> & {clear: boolean};

export function postProcessDraft(value: PostProcessSettings | null): Draft {
    const profile = value ?? NEUTRAL_POST_PROCESS;
    return {
        saturation: String(profile.saturation), contrast: String(profile.contrast),
        red: String(profile.tint[0]), green: String(profile.tint[1]), blue: String(profile.tint[2]),
        vignette: String(profile.vignette), bloomIntensity: String(profile.bloom_intensity),
        bloomThreshold: String(profile.bloom_threshold), clear: value === null,
    };
}

export function postProcessCandidate(draft: Draft) {
    const values = {} as Record<Field, number>;
    for (const {key, label, max} of POST_PROCESS_FIELDS) {
        const value = parseF32(draft[key]);
        if (value === null || value < 0 || value > max) {
            return {value: null, invalid: key, error: `${label} must be a number from 0 to ${max}.`};
        }
        values[key] = value;
    }
    const profile: PostProcessSettings = {
        saturation: values.saturation, contrast: values.contrast, tint: [values.red, values.green, values.blue],
        vignette: values.vignette, bloom_intensity: values.bloomIntensity, bloom_threshold: values.bloomThreshold,
    };
    const clear = draft.clear && equalPostProcess(profile, NEUTRAL_POST_PROCESS);
    return {value: clear ? null : profile, invalid: null, error: null};
}

export function equalPostProcess(left: PostProcessSettings | null, right: PostProcessSettings | null): boolean {
    if (left === null || right === null) return left === right;
    return left.saturation === right.saturation && left.contrast === right.contrast &&
        left.tint.every((channel, index) => channel === right.tint[index]) && left.vignette === right.vignette &&
        left.bloom_intensity === right.bloom_intensity && left.bloom_threshold === right.bloom_threshold;
}
